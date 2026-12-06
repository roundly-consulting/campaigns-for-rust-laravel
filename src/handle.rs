//! The helper (`campaigns()`) and one campaign's handle (the PHP `CampaignHandle`).

use std::ops::Deref;
use std::sync::Arc;

use laravel::queue::Batch;

use crate::campaign::{Campaign, CampaignProgress};
use crate::contract::CampaignsApi;
use crate::error::{CampaignsError, Result};
use crate::pending::PendingCampaign;
use crate::recipient::CampaignRecipient;

/// The application's API (the manager, or a fake swapped in) with the builder and handles on
/// top. Get it with [`campaigns()`], or wrap an API yourself with [`Campaigns::new`] (the
/// [`CampaignsManager`](crate::CampaignsManager), or a fake).
#[derive(Clone)]
pub struct Campaigns {
    api: Arc<dyn CampaignsApi>,
}

impl std::fmt::Debug for Campaigns {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Campaigns").finish_non_exhaustive()
    }
}

/// The application's campaigns API: the bound `CampaignsApi` (a fake when a test swapped one
/// in), with the builder and handles on top.
///
/// # Errors
///
/// [`NoApplication`](package_toolkit_for_rust_laravel::app::NoApplication) outside a running
/// application, or when `CampaignsServiceProvider` wasn't registered.
pub async fn campaigns() -> Result<Campaigns> {
    let api = package_toolkit_for_rust_laravel::app::resolve::<dyn CampaignsApi>().await?;
    Ok(Campaigns { api: api.into() })
}

impl Deref for Campaigns {
    type Target = dyn CampaignsApi;

    fn deref(&self) -> &Self::Target {
        self.api.as_ref()
    }
}

impl Campaigns {
    /// Wraps an API (a manager or a fake).
    pub fn new(api: Arc<dyn CampaignsApi>) -> Self {
        Self { api }
    }

    /// Starts building a campaign (the PHP `Campaigns::create()`).
    pub fn create(&self, subject: impl Into<String>, content: impl Into<String>) -> PendingCampaign {
        PendingCampaign::new(Arc::clone(&self.api), subject.into(), content.into())
    }

    /// The handle of the stored campaign `uuid`.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::CampaignNotFound`].
    pub async fn campaign(&self, uuid: &str) -> Result<CampaignHandle> {
        let campaign = self.api.find_or_fail(uuid).await?;
        Ok(self.of(&campaign))
    }

    /// The handle of `campaign`, as you hold it (no lookup).
    pub fn of(&self, campaign: &Campaign) -> CampaignHandle {
        CampaignHandle {
            api: Arc::clone(&self.api),
            campaign: campaign.clone(),
        }
    }
}

/// One campaign's operations (the PHP `CampaignHandle`).
#[derive(Clone)]
pub struct CampaignHandle {
    api: Arc<dyn CampaignsApi>,
    campaign: Campaign,
}

impl std::fmt::Debug for CampaignHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CampaignHandle")
            .field("uuid", &self.campaign.uuid)
            .finish_non_exhaustive()
    }
}

impl CampaignHandle {
    /// The campaign's uuid.
    pub fn uuid(&self) -> &str {
        &self.campaign.uuid
    }

    /// The campaign as stored now, with its live progress.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::CampaignNotFound`].
    pub async fn get(&self) -> Result<Campaign> {
        self.api.find_or_fail(&self.campaign.uuid).await
    }

    /// Its live progress.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::CampaignNotFound`].
    pub async fn progress(&self) -> Result<CampaignProgress> {
        Ok(self.get().await?.progress)
    }

    /// Its recipients in the order they were added; `None` returns them all.
    ///
    /// # Errors
    ///
    /// Store failures.
    pub async fn recipients(&self, offset: usize, limit: Option<usize>) -> Result<Vec<CampaignRecipient>> {
        self.api.recipients(&self.campaign.uuid, offset, limit).await
    }

    /// One of its recipients.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::RecipientNotFound`].
    pub async fn recipient(&self, recipient_uuid: &str) -> Result<CampaignRecipient> {
        self.api.recipient(&self.campaign.uuid, recipient_uuid).await
    }

    /// Its job batch; `None` before it started sending.
    ///
    /// # Errors
    ///
    /// Store and queue failures.
    pub async fn batch(&self) -> Result<Option<Batch>> {
        self.api.batch(&self.campaign).await
    }

    /// Starts it.
    ///
    /// # Errors
    ///
    /// See [`CampaignsApi::start`].
    pub async fn start(&self) -> Result<Campaign> {
        self.api.start(&self.campaign.uuid).await
    }

    /// Cancels it.
    ///
    /// # Errors
    ///
    /// See [`CampaignsApi::cancel`].
    pub async fn cancel(&self) -> Result<Campaign> {
        self.api.cancel(&self.campaign.uuid).await
    }

    /// Marks one of its recipients processed.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::RecipientNotFound`] for a recipient of another campaign.
    pub async fn mark_processed(&self, recipient: CampaignRecipient) -> Result<CampaignRecipient> {
        self.guard(&recipient)?;
        self.api.mark_recipient_processed(&self.campaign, recipient).await
    }

    /// Marks one of its recipients failed with `error`.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::RecipientNotFound`] for a recipient of another campaign.
    pub async fn mark_failed(&self, recipient: CampaignRecipient, error: &str) -> Result<CampaignRecipient> {
        self.guard(&recipient)?;
        self.api.mark_recipient_failed(&self.campaign, recipient, error).await
    }

    fn guard(&self, recipient: &CampaignRecipient) -> Result<()> {
        if recipient.belongs_to(&self.campaign.uuid) {
            Ok(())
        } else {
            Err(CampaignsError::RecipientNotFound {
                campaign: self.campaign.uuid.clone(),
                recipient: recipient.uuid.clone(),
            })
        }
    }
}
