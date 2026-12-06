//! Starts sending a prepared campaign (the PHP `StartCampaignAction`).

use std::sync::Arc;

use laravel::queue::{self, BatchId};

use super::{ChangeCampaignStatus, FinishCampaign, announce};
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
///
/// A start that fails before its batch is out (a failing `CampaignStarted` listener, the
/// recipients read, the batch dispatch) moves the campaign back to Pending, so it can start
/// again. A cancel that lands while the start runs wins: nothing is queued once the campaign
/// reads Canceled, and a batch already out is cancelled.
pub struct StartCampaign {
    store: Arc<dyn CampaignStore>,
}

/// Where a start failed: before its batch was out (the campaign goes back to Pending) or after.
enum Failure {
    Unqueued(CampaignsError),
    Queued(CampaignsError),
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
    /// queue and listener failures;
    /// [`NoApplication`](package_toolkit_for_rust_laravel::app::NoApplication) outside an
    /// application.
    pub async fn execute(&self, uuid: &str) -> Result<Campaign> {
        package_toolkit_for_rust_laravel::app::ensure_running("StartCampaign::execute()")?;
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

        let (campaign, _) = ChangeCampaignStatus::new(Arc::clone(&self.store))
            .transition(&campaign, CampaignStatus::Processing, Some(CampaignStatus::Pending))
            .await?;
        match self.send(&campaign, queue_name, &registry).await {
            Ok(campaign) => Ok(campaign),
            Err(Failure::Queued(error)) => Err(error),
            Err(Failure::Unqueued(error)) => {
                self.unstart(&campaign.uuid).await;
                Err(error)
            }
        }
    }

    async fn send(
        &self,
        campaign: &Campaign,
        queue_name: String,
        registry: &CampaignsRegistry,
    ) -> Result<Campaign, Failure> {
        let uuid = campaign.uuid.as_str();
        announce(campaign, CampaignStatus::Processing)
            .await
            .map_err(Failure::Unqueued)?;
        let recipients = self.store.recipients(uuid, 0, None).await.map_err(Failure::Unqueued)?;
        // Nobody to send to (none added, or every owner filtered out): no batch would ever
        // finish, so the campaign completes here instead of staying Processing forever.
        if recipients.is_empty() {
            return FinishCampaign::new(Arc::clone(&self.store))
                .execute(campaign)
                .await
                .map_err(Failure::Unqueued);
        }
        // A cancel that landed since the compare-and-set (a listener, another request) wins.
        if let Some(stored) = self.store.find(uuid).await.map_err(Failure::Unqueued)?
            && stored.progress.status == CampaignStatus::Canceled
        {
            return Ok(stored);
        }
        let jobs: Vec<_> = recipients
            .into_iter()
            .map(|recipient| registry.job(campaign.clone(), recipient))
            .collect();
        // On a sync queue every job, and the batch's `finally`, runs inside this await. A batch
        // that fails to dispatch is cancelled by the framework, so jobs it pushed skip.
        let batch = queue::batch(jobs)
            .on_queue(queue_name)
            .allow_failures()
            .finally(FinishCampaignBatch {
                campaign: campaign.clone(),
            })
            .await
            .map_err(|error| Failure::Unqueued(error.into()))?;
        self.record_batch(uuid, batch).await.map_err(Failure::Queued)?;
        let current = self
            .store
            .find(uuid)
            .await
            .map_err(Failure::Queued)?
            .unwrap_or_else(|| campaign.clone());
        batches::sync_progress(current, self.store.as_ref())
            .await
            .map_err(Failure::Queued)
    }

    /// Moves a campaign whose start failed before its batch was out back to Pending. A cancel
    /// (or a finish) that got there first stands.
    async fn unstart(&self, uuid: &str) {
        let Ok(Some(mut current)) = self.store.find(uuid).await else {
            return;
        };
        if current.progress.status != CampaignStatus::Processing || current.batch.is_some() {
            return;
        }
        current.progress.status = CampaignStatus::Pending;
        current.started_at = None;
        // Best effort: the failure that got us here is the one to report.
        let _ = self.store.save_if_status(&current, CampaignStatus::Processing).await;
    }

    /// Stores the batch's id on the campaign without overwriting a status another process (the
    /// batch's own `finally`, on a sync queue, or a cancel) wrote meanwhile. A campaign that reads
    /// Canceled afterwards gets its batch cancelled: the cancel may have run before the id was
    /// stored, and found no batch to cancel.
    async fn record_batch(&self, uuid: &str, batch: BatchId) -> Result<()> {
        let id = batch.to_string();
        for _ in 0..5 {
            let Some(mut current) = self.store.find(uuid).await? else {
                return Ok(());
            };
            let status = current.progress.status;
            let written = current.batch.as_deref() == Some(id.as_str()) || {
                current.batch = Some(id.clone());
                self.store.save_if_status(&current, status).await?
            };
            if written {
                if status == CampaignStatus::Canceled && queue::find_batch(batch).await?.is_some() {
                    queue::cancel_batch(batch).await?;
                }
                return Ok(());
            }
        }
        Err(CampaignsError::BatchNotRecorded {
            uuid: uuid.to_owned(),
            batch: id,
        })
    }
}
