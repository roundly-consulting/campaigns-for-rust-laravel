//! Cancels a campaign (the PHP `CancelCampaignAction`).

use std::sync::Arc;

use laravel::queue::{self, BatchId};

use super::{ChangeCampaignStatus, announce};
use crate::campaign::Campaign;
use crate::error::{CampaignsError, Result};
use crate::status::CampaignStatus;
use crate::store::CampaignStore;

/// How often a cancel retries a compare-and-set it lost (to a start, say) before it gives up.
const ATTEMPTS: usize = 5;

/// Cancels a campaign and its batch: workers skip the deliveries not yet run. A finished
/// campaign is returned as it is.
///
/// The status moves first and the batch is cancelled after, so the batch's own `finally` can't
/// end the campaign Completed in between; a batch a concurrent start stored meanwhile is
/// cancelled too. A cancel that loses its compare-and-set to a start tries again on the
/// campaign the start left.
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
    /// [`CampaignsError::CampaignNotFound`]; [`CampaignsError::CannotMove`] when other processes
    /// kept moving it; store, queue and listener failures;
    /// [`NoApplication`](package_toolkit_for_rust_laravel::app::NoApplication) outside an
    /// application.
    pub async fn execute(&self, uuid: &str) -> Result<Campaign> {
        package_toolkit_for_rust_laravel::app::ensure_running("CancelCampaign::execute()")?;
        let change = ChangeCampaignStatus::new(Arc::clone(&self.store));
        let mut last = None;
        for _ in 0..ATTEMPTS {
            let campaign = self
                .store
                .find(uuid)
                .await?
                .ok_or_else(|| CampaignsError::CampaignNotFound { uuid: uuid.to_owned() })?;
            if campaign.progress.status.is_terminal() {
                return Ok(campaign);
            }
            let (cancelled, moved) = change.transition(&campaign, CampaignStatus::Canceled, None).await?;
            if moved {
                let stored = self.store.find(uuid).await?.unwrap_or_else(|| cancelled.clone());
                cancel_batch(&stored).await?;
                announce(&cancelled, CampaignStatus::Canceled).await?;
                return Ok(cancelled);
            }
            last = Some(cancelled);
        }
        let status = last.map_or(CampaignStatus::Processing, |campaign| campaign.progress.status);
        Err(CampaignsError::CannotMove {
            uuid: uuid.to_owned(),
            status,
            from: status,
            to: CampaignStatus::Canceled,
        })
    }
}

async fn cancel_batch(campaign: &Campaign) -> Result<()> {
    if let Some(id) = campaign.batch.as_deref().and_then(|id| id.parse::<BatchId>().ok())
        && queue::find_batch(id).await?.is_some()
    {
        queue::cancel_batch(id).await?;
    }
    Ok(())
}
