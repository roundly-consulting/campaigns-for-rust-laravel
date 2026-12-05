//! Starts sending a prepared campaign (the PHP `StartCampaignAction`).

use std::sync::Arc;

use laravel::queue::{self, BatchId};

use super::{ChangeCampaignStatus, FinishCampaign};
use crate::batches;
use crate::campaign::Campaign;
use crate::error::{CampaignsError, Result};
use crate::jobs::FinishCampaignBatch;
use crate::registry::CampaignsRegistry;
use crate::settings::CampaignSettings;
use crate::status::CampaignStatus;
use crate::store::CampaignStore;

/// Starts a Pending campaign: moves it to Processing (a compare-and-set, so of two starts racing
/// only one queues anything) and dispatches one job batch with a delivery job per recipient on
/// the sending queue. The batch allows failures and, once every job ran, ends the campaign
/// Completed (or Failed when nothing got through). A campaign with nobody to send to completes
/// at once.
pub struct StartCampaign {
    store: Arc<dyn CampaignStore>,
}

impl StartCampaign {
    /// The action on `store`.
    pub fn new(store: Arc<dyn CampaignStore>) -> Self {
        Self { store }
    }

    /// Starts the campaign `uuid`.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::CampaignNotFound`], [`CampaignsError::CannotStart`] for anything but a
    /// Pending campaign, [`CampaignsError::CannotMove`] when another start won the race; store,
    /// queue and listener failures.
    pub async fn execute(&self, uuid: &str) -> Result<Campaign> {
        let campaign = self
            .store
            .find(uuid)
            .await?
            .ok_or_else(|| CampaignsError::CampaignNotFound { uuid: uuid.to_owned() })?;
        if campaign.progress.status != CampaignStatus::Pending {
            return Err(CampaignsError::CannotStart {
                uuid: campaign.uuid,
                status: campaign.progress.status,
            });
        }
        // Read before the status moves, so a broken option throws while the campaign is still
        // Pending instead of stranding it in Processing.
        let queue_name = CampaignSettings.sending_queue().await?;
        let registry = CampaignsRegistry::current().await;

        let campaign = ChangeCampaignStatus::new(Arc::clone(&self.store))
            .execute(&campaign, CampaignStatus::Processing, Some(CampaignStatus::Pending))
            .await?;
        let recipients = self.store.recipients(uuid, 0, None).await?;
        // Nobody to send to (none added, or every owner filtered out): no batch would ever
        // finish, so the campaign completes here instead of staying Processing forever.
        if recipients.is_empty() {
            return FinishCampaign::new(Arc::clone(&self.store)).execute(&campaign).await;
        }
        let jobs: Vec<_> = recipients
            .into_iter()
            .map(|recipient| registry.job(campaign.clone(), recipient))
            .collect();
        // On a sync queue every job, and the batch's `finally`, runs inside this await.
        let batch = queue::batch(jobs)
            .on_queue(queue_name)
            .allow_failures()
            .finally(FinishCampaignBatch {
                campaign: campaign.clone(),
            })
            .await?;
        self.record_batch(uuid, batch).await?;
        let current = self.store.find(uuid).await?.unwrap_or(campaign);
        batches::sync_progress(current, self.store.as_ref()).await
    }

    /// Stores the batch's id on the campaign without overwriting a status another process (the
    /// batch's own `finally`, on a sync queue) wrote meanwhile.
    async fn record_batch(&self, uuid: &str, batch: BatchId) -> Result<()> {
        let id = batch.to_string();
        for _ in 0..5 {
            let Some(mut current) = self.store.find(uuid).await? else {
                return Ok(());
            };
            if current.batch.as_deref() == Some(id.as_str()) {
                return Ok(());
            }
            let status = current.progress.status;
            current.batch = Some(id.clone());
            if self.store.save_if_status(&current, status).await? {
                return Ok(());
            }
        }
        Ok(())
    }
}
