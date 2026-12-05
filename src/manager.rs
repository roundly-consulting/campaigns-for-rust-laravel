//! The real API: every method resolves the configured store and runs one action.

use laravel::queue::Batch;
use package_toolkit_for_rust_laravel::async_trait;

use crate::actions::{CancelCampaign, MarkRecipientFailed, MarkRecipientProcessed, PrepareCampaign, StartCampaign};
use crate::batches;
use crate::campaign::Campaign;
use crate::contract::CampaignsApi;
use crate::error::{CampaignsError, Result};
use crate::recipient::CampaignRecipient;
use crate::store;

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
        let store = store::resolve().await?;
        match store.find(uuid).await? {
            Some(campaign) => Ok(Some(batches::live(campaign, store.as_ref()).await?)),
            None => Ok(None),
        }
    }

    async fn all(&self, offset: usize, limit: usize) -> Result<Vec<Campaign>> {
        let store = store::resolve().await?;
        let mut campaigns = Vec::new();
        for campaign in store.all(offset, limit).await? {
            campaigns.push(batches::live(campaign, store.as_ref()).await?);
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
