//! Stores a campaign and its recipients, ready to start (the PHP `PrepareCampaignAction`).

use std::sync::Arc;

use super::ChangeCampaignStatus;
use crate::campaign::{Campaign, CampaignProgress};
use crate::error::{CampaignsError, Result};
use crate::recipient::CampaignRecipient;
use crate::status::CampaignStatus;
use crate::store::CampaignStore;

/// Stores a new campaign (progress, timestamps and batch reset) with its recipients and moves it
/// to Pending. A uuid already taken is refused, never overwritten: of two prepares racing on one
/// uuid, one wins.
pub struct PrepareCampaign {
    store: Arc<dyn CampaignStore>,
}

impl PrepareCampaign {
    /// The action on `store`.
    pub fn new(store: Arc<dyn CampaignStore>) -> Self {
        Self { store }
    }

    /// Prepares `campaign` for `recipients`. A recipient of another campaign is copied in under
    /// a fresh uuid, never moved.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::CampaignAlreadyExists`]; store and listener failures.
    pub async fn execute(&self, campaign: &Campaign, recipients: Vec<CampaignRecipient>) -> Result<Campaign> {
        let mut campaign = campaign.clone();
        campaign.progress = CampaignProgress::default();
        campaign.started_at = None;
        campaign.ended_at = None;
        campaign.batch = None;
        let recipients = CampaignRecipient::scope_all(recipients, &campaign.uuid);
        if !self.store.insert(&campaign).await? {
            return Err(CampaignsError::CampaignAlreadyExists { uuid: campaign.uuid });
        }
        if !recipients.is_empty() {
            self.store.save_recipients(&campaign.uuid, &recipients).await?;
        }
        ChangeCampaignStatus::new(Arc::clone(&self.store))
            .execute(&campaign, CampaignStatus::Pending, None)
            .await
    }
}
