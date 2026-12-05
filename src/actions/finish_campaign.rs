//! Ends a campaign once its batch finished (the PHP `FinishCampaignAction`).

use std::sync::Arc;

use super::ChangeCampaignStatus;
use crate::batches;
use crate::campaign::Campaign;
use crate::error::Result;
use crate::status::CampaignStatus;
use crate::store::CampaignStore;

/// Ends a campaign: Failed when nothing got through and something failed, Completed otherwise
/// (nobody to send to included).
pub(crate) struct FinishCampaign {
    store: Arc<dyn CampaignStore>,
}

impl FinishCampaign {
    pub(crate) fn new(store: Arc<dyn CampaignStore>) -> Self {
        Self { store }
    }

    pub(crate) async fn execute(&self, campaign: &Campaign) -> Result<Campaign> {
        let mut current = self
            .store
            .find(&campaign.uuid)
            .await?
            .unwrap_or_else(|| campaign.clone());
        if current.batch.is_none() {
            current.batch.clone_from(&campaign.batch);
        }
        let progress = batches::sync_progress(current, self.store.as_ref()).await?.progress;
        let status = if progress.sent == 0 && progress.failed > 0 {
            CampaignStatus::Failed
        } else {
            CampaignStatus::Completed
        };
        ChangeCampaignStatus::new(Arc::clone(&self.store))
            .execute(campaign, status, None)
            .await
    }
}
