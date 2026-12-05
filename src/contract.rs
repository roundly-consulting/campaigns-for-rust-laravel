//! The package's API (the PHP `Campaigns` facade surface): [`CampaignsApi`], implemented by
//! [`CampaignsManager`](crate::CampaignsManager) and [`CampaignsFake`](crate::CampaignsFake).

use laravel::queue::Batch;
use package_toolkit_for_rust_laravel::async_trait;

use crate::campaign::Campaign;
use crate::error::{CampaignsError, Result};
use crate::recipient::CampaignRecipient;
use crate::settings::CampaignSettings;

/// Everything the package does. Reach it with [`campaigns()`](crate::campaigns), which adds the
/// builder (`create`) and per-campaign handles (`campaign`, `of`).
#[async_trait]
pub trait CampaignsApi: Send + Sync {
    /// Stores `campaign` with `recipients` and moves it to Pending.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::CampaignAlreadyExists`] when its uuid is taken.
    async fn prepare(&self, campaign: &Campaign, recipients: Vec<CampaignRecipient>) -> Result<Campaign>;

    /// Starts sending a Pending campaign.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::CampaignNotFound`], [`CampaignsError::CannotStart`].
    async fn start(&self, uuid: &str) -> Result<Campaign>;

    /// Cancels a campaign (a finished one is returned as it is).
    ///
    /// # Errors
    ///
    /// [`CampaignsError::CampaignNotFound`].
    async fn cancel(&self, uuid: &str) -> Result<Campaign>;

    /// The campaign with its live progress, or `None`.
    async fn find(&self, uuid: &str) -> Result<Option<Campaign>>;

    /// The campaign with its live progress.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::CampaignNotFound`].
    async fn find_or_fail(&self, uuid: &str) -> Result<Campaign> {
        self.find(uuid)
            .await?
            .ok_or_else(|| CampaignsError::CampaignNotFound { uuid: uuid.to_owned() })
    }

    /// A page of campaigns in creation order, each with its live progress.
    async fn all(&self, offset: usize, limit: usize) -> Result<Vec<Campaign>>;

    /// The campaign's recipients in the order they were added; `None` returns them all.
    async fn recipients(&self, uuid: &str, offset: usize, limit: Option<usize>) -> Result<Vec<CampaignRecipient>>;

    /// One recipient of the campaign.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::RecipientNotFound`], for a recipient of another campaign too.
    async fn recipient(&self, uuid: &str, recipient_uuid: &str) -> Result<CampaignRecipient>;

    /// The campaign's job batch (the stored campaign's, else `campaign`'s own); `None` before it
    /// started sending.
    async fn batch(&self, campaign: &Campaign) -> Result<Option<Batch>>;

    /// Marks `recipient` processed.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::RecipientNotFound`] for a recipient of another campaign.
    async fn mark_recipient_processed(
        &self,
        campaign: &Campaign,
        recipient: CampaignRecipient,
    ) -> Result<CampaignRecipient>;

    /// Marks `recipient` failed with `error`.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::RecipientNotFound`] for a recipient of another campaign.
    async fn mark_recipient_failed(
        &self,
        campaign: &Campaign,
        recipient: CampaignRecipient,
        error: &str,
    ) -> Result<CampaignRecipient>;

    /// The effective send defaults.
    fn settings(&self) -> CampaignSettings {
        CampaignSettings
    }
}
