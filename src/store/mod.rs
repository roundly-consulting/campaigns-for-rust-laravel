//! Where campaigns and their recipients are kept: the [`CampaignStore`] contract and the two
//! shipped stores. Persistence only: the lifecycle (batches, transitions, events) lives in the
//! actions, so a store only reads and writes. Reads return copies.

mod database;
mod memory;

use std::sync::Arc;

use package_toolkit_for_rust_laravel::async_trait;

pub use database::DatabaseCampaignStore;
pub(crate) use database::uuid_of;
pub use memory::InMemoryCampaignStore;

use crate::campaign::Campaign;
use crate::config::{CampaignsConfig, StoreKind};
use crate::error::Result;
use crate::recipient::CampaignRecipient;
use crate::registry::CampaignsRegistry;
use crate::status::CampaignStatus;

/// A campaign's recipients by delivery outcome: `processed` were delivered, `failed` were
/// recorded as failed, the rest have no outcome yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RecipientCounts {
    /// Every recipient.
    pub total: u64,
    /// Recipients marked processed.
    pub processed: u64,
    /// Recipients marked failed.
    pub failed: u64,
}

/// Where campaigns and recipients are kept (the PHP `CampaignStore`). Implement it for your own
/// storage and register it with `CampaignsServiceProvider::new().store(..)`.
#[async_trait]
pub trait CampaignStore: Send + Sync {
    /// The campaign, or `None`.
    async fn find(&self, campaign_uuid: &str) -> Result<Option<Campaign>>;

    /// A page of campaigns in creation order.
    async fn all(&self, offset: usize, limit: usize) -> Result<Vec<Campaign>>;

    /// Inserts a new campaign. `false`, writing nothing, when its uuid is taken (by a live or a
    /// trashed campaign). The check and the write are one atomic step: of two inserts racing on
    /// one uuid, one wins.
    async fn insert(&self, campaign: &Campaign) -> Result<bool>;

    /// Inserts or updates the campaign by its uuid.
    async fn save(&self, campaign: &Campaign) -> Result<()>;

    /// Saves the campaign only while its stored status is still `expected`: the atomic
    /// compare-and-set every status transition goes through. `false` when it wasn't written
    /// (another status, or a campaign the store doesn't hold). A campaign whose `batch` is `None`
    /// keeps the stored batch id: a caller that read before the start recorded the batch must
    /// never erase it.
    async fn save_if_status(&self, campaign: &Campaign, expected: CampaignStatus) -> Result<bool>;

    /// Inserts or updates each recipient under the campaign, keyed by (campaign, uuid): one
    /// recipient saved under two campaigns is kept in both, never moved.
    async fn save_recipients(&self, campaign_uuid: &str, recipients: &[CampaignRecipient]) -> Result<()>;

    /// The campaign's recipients in the order they were added; `None` returns them all.
    async fn recipients(
        &self,
        campaign_uuid: &str,
        offset: usize,
        limit: Option<usize>,
    ) -> Result<Vec<CampaignRecipient>>;

    /// A recipient of THIS campaign; a recipient of any other campaign reads as `None`.
    async fn find_recipient(&self, campaign_uuid: &str, recipient_uuid: &str) -> Result<Option<CampaignRecipient>>;

    /// The campaign's recipients counted by outcome.
    async fn count_recipients(&self, campaign_uuid: &str) -> Result<RecipientCounts>;

    /// Removes the campaign and its recipients after a prepare that inserted it failed later (a
    /// recipient the store refused, a failing `CampaignPrepared` listener), so the uuid is free
    /// again. The default removes nothing; both shipped stores remove both.
    async fn discard(&self, campaign_uuid: &str) -> Result<()> {
        let _ = campaign_uuid;
        Ok(())
    }
}

/// The context's in-memory store: one per request, command, queued job or test, like PHP's
/// `scoped` binding, so it never grows (or leaks campaigns) for a worker's lifetime.
#[laravel::once]
async fn memory_store() -> laravel::Result<Arc<InMemoryCampaignStore>> {
    Ok(Arc::new(InMemoryCampaignStore::default()))
}

/// The configured store: a registered custom one, else the one `CAMPAIGNS_STORE` names (the
/// in-memory one is the current context's).
///
/// # Errors
///
/// An unknown `CAMPAIGNS_STORE`;
/// [`NoApplication`](package_toolkit_for_rust_laravel::app::NoApplication) outside an application.
pub async fn configured() -> Result<Arc<dyn CampaignStore>> {
    resolve().await
}

pub(crate) async fn resolve() -> Result<Arc<dyn CampaignStore>> {
    Ok(resolve_shared().await?.0)
}

/// The configured store, and whether every context sees the same data (the database store or a
/// registered one), unlike the context's own in-memory store.
pub(crate) async fn resolve_shared() -> Result<(Arc<dyn CampaignStore>, bool)> {
    package_toolkit_for_rust_laravel::app::ensure_running("campaigns()")?;
    if let Some(store) = CampaignsRegistry::current().await.store() {
        return Ok((store, true));
    }
    match CampaignsConfig::current().store_kind()? {
        StoreKind::Memory => Ok((memory_store().await?, false)),
        StoreKind::Database => Ok((Arc::new(DatabaseCampaignStore), true)),
    }
}
