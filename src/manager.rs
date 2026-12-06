//! The real API: every method resolves the configured store and runs one action.

use std::sync::Arc;

use laravel::queue::Batch;
use package_toolkit_for_rust_laravel::async_trait;

use crate::actions::{
    CancelCampaign, FinishCampaign, MarkRecipientFailed, MarkRecipientProcessed, PrepareCampaign, StartCampaign,
};
use crate::batches;
use crate::campaign::Campaign;
use crate::contract::CampaignsApi;
use crate::error::{CampaignsError, Result};
use crate::recipient::CampaignRecipient;
use crate::status::CampaignStatus;
use crate::store::{self, CampaignStore};

/// A campaign as it reads now. A Processing campaign whose batch already finished is finished
/// here: its batch's `finally` failed (a database blip), and nothing else would ever end it. Only
/// a store every context shares heals: the context's own in-memory store never sees another
/// context's deliveries (D-i), so it would end the campaign (and fire its event) a second time.
async fn read(campaign: Campaign, store: &Arc<dyn CampaignStore>, shared: bool) -> Result<Campaign> {
    if shared
        && campaign.progress.status == CampaignStatus::Processing
        && batches::find(&campaign).await?.is_some_and(|batch| batch.is_finished())
    {
        return FinishCampaign::new(Arc::clone(store)).execute(&campaign).await;
    }
    batches::live(campaign, store.as_ref()).await
}

/// The package's API over the configured store (the PHP `CampaignManager`).
#[derive(Debug, Clone, Copy, Default)]
pub struct CampaignsManager;

#[async_trait]
impl CampaignsApi for CampaignsManager {
    async fn prepare(&self, campaign: &Campaign, recipients: Vec<CampaignRecipient>) -> Result<Campaign> {
        PrepareCampaign::new(store::resolve().await?)
            .execute(campaign, recipients)
            .await
    }

    async fn start(&self, uuid: &str) -> Result<Campaign> {
        StartCampaign::new(store::resolve().await?).execute(uuid).await
    }

    async fn cancel(&self, uuid: &str) -> Result<Campaign> {
        CancelCampaign::new(store::resolve().await?).execute(uuid).await
    }

    async fn find(&self, uuid: &str) -> Result<Option<Campaign>> {
        let (store, shared) = store::resolve_shared().await?;
        match store.find(uuid).await? {
            Some(campaign) => Ok(Some(read(campaign, &store, shared).await?)),
            None => Ok(None),
        }
    }

    async fn all(&self, offset: usize, limit: usize) -> Result<Vec<Campaign>> {
        let (store, shared) = store::resolve_shared().await?;
        let mut campaigns = Vec::new();
        for campaign in store.all(offset, limit).await? {
            campaigns.push(read(campaign, &store, shared).await?);
        }
        Ok(campaigns)
    }

    async fn recipients(&self, uuid: &str, offset: usize, limit: Option<usize>) -> Result<Vec<CampaignRecipient>> {
        store::resolve().await?.recipients(uuid, offset, limit).await
    }

    async fn recipient(&self, uuid: &str, recipient_uuid: &str) -> Result<CampaignRecipient> {
        store::resolve()
            .await?
            .find_recipient(uuid, recipient_uuid)
            .await?
            .ok_or_else(|| CampaignsError::RecipientNotFound {
                campaign: uuid.to_owned(),
                recipient: recipient_uuid.to_owned(),
            })
    }

    async fn batch(&self, campaign: &Campaign) -> Result<Option<Batch>> {
        let stored = store::resolve().await?.find(&campaign.uuid).await?;
        batches::find(stored.as_ref().unwrap_or(campaign)).await
    }

    async fn mark_recipient_processed(
        &self,
        campaign: &Campaign,
        recipient: CampaignRecipient,
    ) -> Result<CampaignRecipient> {
        MarkRecipientProcessed::new(store::resolve().await?)
            .execute(campaign, recipient)
            .await
    }

    async fn mark_recipient_failed(
        &self,
        campaign: &Campaign,
        recipient: CampaignRecipient,
        error: &str,
    ) -> Result<CampaignRecipient> {
        MarkRecipientFailed::new(store::resolve().await?)
            .execute(campaign, recipient, error)
            .await
    }
}
