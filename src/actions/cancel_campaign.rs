//! Cancels a campaign (the PHP `CancelCampaignAction`).

use std::sync::Arc;

use laravel::queue::{self, BatchId};

use super::ChangeCampaignStatus;
use crate::campaign::Campaign;
use crate::error::{CampaignsError, Result};
use crate::status::CampaignStatus;
use crate::store::CampaignStore;

/// Cancels a campaign and its batch: workers skip the deliveries not yet run. A finished
/// campaign is returned as it is.
pub struct CancelCampaign {
    store: Arc<dyn CampaignStore>,
}

impl CancelCampaign {
    /// The action on `store`.
    pub fn new(store: Arc<dyn CampaignStore>) -> Self {
        Self { store }
    }

    /// Cancels the campaign `uuid`.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::CampaignNotFound`]; store, queue and listener failures.
    pub async fn execute(&self, uuid: &str) -> Result<Campaign> {
        let campaign = self
            .store
            .find(uuid)
            .await?
            .ok_or_else(|| CampaignsError::CampaignNotFound { uuid: uuid.to_owned() })?;
        if campaign.progress.status.is_terminal() {
            return Ok(campaign);
        }
        if let Some(id) = campaign.batch.as_deref().and_then(|id| id.parse::<BatchId>().ok())
            && queue::find_batch(id).await?.is_some()
        {
            queue::cancel_batch(id).await?;
        }
        ChangeCampaignStatus::new(Arc::clone(&self.store))
            .execute(&campaign, CampaignStatus::Canceled, None)
            .await
    }
}
