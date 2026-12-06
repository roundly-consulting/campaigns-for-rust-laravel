//! Moves a campaign to a status (the PHP `ChangeCampaignStatusAction`).

use std::sync::Arc;

use crate::batches;
use crate::campaign::Campaign;
use crate::error::{CampaignsError, Result};
use crate::events::{CampaignCancelled, CampaignCompleted, CampaignFailed, CampaignPrepared, CampaignStarted};
use crate::status::CampaignStatus;
use crate::store::CampaignStore;

/// Moves a campaign to a status, stamping `started_at` / `ended_at`, syncing its progress and
/// firing the status's event. A terminal campaign never moves. The write is a compare-and-set
/// on the status read first: when another process moved the campaign in between, its transition
/// (and its event) stands and this one is dropped.
pub(crate) struct ChangeCampaignStatus {
    store: Arc<dyn CampaignStore>,
}

impl ChangeCampaignStatus {
    pub(crate) fn new(store: Arc<dyn CampaignStore>) -> Self {
        Self { store }
    }

    /// Moves `campaign` to `status`; with `from`, only from that status.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::CannotMove`] when `from` is given and the campaign is (or another
    /// process moved it) elsewhere; store, batch and listener failures.
    pub(crate) async fn execute(
        &self,
        campaign: &Campaign,
        status: CampaignStatus,
        from: Option<CampaignStatus>,
    ) -> Result<Campaign> {
        let (target, moved) = self.transition(campaign, status, from).await?;
        if moved {
            announce(&target, status).await?;
        }
        Ok(target)
    }

    /// The write alone: the campaign as it stands afterwards, and whether THIS call moved it
    /// (`false` when it already was in `status`, had ended, or another process moved it first
    /// and `from` is `None`). The event is [`announce`]'s.
    ///
    /// # Errors
    ///
    /// As [`execute`](Self::execute), without the listener failures.
    pub(crate) async fn transition(
        &self,
        campaign: &Campaign,
        status: CampaignStatus,
        from: Option<CampaignStatus>,
    ) -> Result<(Campaign, bool)> {
        let stored = self.store.find(&campaign.uuid).await?;
        let is_stored = stored.is_some();
        let mut target = stored.unwrap_or_else(|| campaign.clone());
        if target.batch.is_none() {
            target.batch.clone_from(&campaign.batch);
        }
        let current = target.progress.status;
        if let Some(from) = from
            && current != from
        {
            return Err(cannot_move(&target, status, from));
        }
        if current == status || current.is_terminal() {
            return Ok((target, false));
        }
        target.progress.status = status;
        let now = crate::campaign::now();
        if status == CampaignStatus::Processing && target.started_at.is_none() {
            target.started_at = Some(now);
        }
        if status.is_terminal() && target.ended_at.is_none() {
            target.ended_at = Some(now);
        }
        let target = batches::sync_progress(target, self.store.as_ref()).await?;
        if is_stored && !self.store.save_if_status(&target, current).await? {
            let winner = self.store.find(&campaign.uuid).await?.unwrap_or(target);
            if let Some(from) = from {
                return Err(cannot_move(&winner, status, from));
            }
            return Ok((winner, false));
        }
        Ok((target, true))
    }
}

/// Fires the event of the status `campaign` just moved to.
pub(crate) async fn announce(campaign: &Campaign, status: CampaignStatus) -> Result<()> {
    let campaign = campaign.clone();
    match status {
        CampaignStatus::Pending => CampaignPrepared { campaign }.dispatch().await?,
        CampaignStatus::Processing => CampaignStarted { campaign }.dispatch().await?,
        CampaignStatus::Completed => CampaignCompleted { campaign }.dispatch().await?,
        CampaignStatus::Failed => CampaignFailed { campaign }.dispatch().await?,
        CampaignStatus::Canceled => CampaignCancelled { campaign }.dispatch().await?,
        CampaignStatus::Created => {}
    }
    Ok(())
}

fn cannot_move(campaign: &Campaign, to: CampaignStatus, from: CampaignStatus) -> CampaignsError {
    CampaignsError::CannotMove {
        uuid: campaign.uuid.clone(),
        status: campaign.progress.status,
        from,
        to,
    }
}
