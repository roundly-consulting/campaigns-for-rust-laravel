//! Stores a campaign and its recipients, ready to start (the PHP `PrepareCampaignAction`).

use std::sync::Arc;

use super::ChangeCampaignStatus;
use crate::campaign::{Campaign, CampaignProgress, normalise_uuid};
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
    /// a fresh uuid, never moved. A prepare that fails after the campaign was inserted (a
    /// recipient the store refuses, a failing `CampaignPrepared` listener) removes what it wrote,
    /// so the uuid can be prepared again.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::CampaignAlreadyExists`]; store and listener failures;
    /// [`NoApplication`](package_toolkit_for_rust_laravel::app::NoApplication) outside an
    /// application.
    pub async fn execute(&self, campaign: &Campaign, recipients: Vec<CampaignRecipient>) -> Result<Campaign> {
        package_toolkit_for_rust_laravel::app::ensure_running("PrepareCampaign::execute()")?;
        let mut campaign = campaign.clone();
        campaign.uuid = normalise_uuid(campaign.uuid);
        campaign.progress = CampaignProgress::default();
        campaign.started_at = None;
        campaign.ended_at = None;
        campaign.batch = None;
        let recipients = CampaignRecipient::scope_all(recipients, &campaign.uuid);
        if !self.store.insert(&campaign).await? {
            return Err(CampaignsError::CampaignAlreadyExists { uuid: campaign.uuid });
        }
        match self.fill(&campaign, &recipients).await {
            Ok(prepared) => Ok(prepared),
            Err(error) => {
                // Best effort: the failure that got us here is the one to report.
                let _ = self.store.discard(&campaign.uuid).await;
                Err(error)
            }
        }
    }

    async fn fill(&self, campaign: &Campaign, recipients: &[CampaignRecipient]) -> Result<Campaign> {
        if !recipients.is_empty() {
            self.store.save_recipients(&campaign.uuid, recipients).await?;
        }
        ChangeCampaignStatus::new(Arc::clone(&self.store))
            .execute(campaign, CampaignStatus::Pending, None)
            .await
    }
}
