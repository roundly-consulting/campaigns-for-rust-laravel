//! The delivery jobs and the batch's end. A job carries the campaign and the recipient as values;
//! the locale travels in the hidden context, and nothing request-scoped does.

use laravel::mail::{self, Address, Message};
use laravel::queue::{Attempt, Batch, Job, Queueable, callback, job};

use crate::actions::FinishCampaign;
use crate::campaign::Campaign;
use crate::error::{CampaignsError, Result};
use crate::notification::CampaignRoute;
use crate::recipient::CampaignRecipient;
use crate::registry::CampaignsRegistry;
use crate::settings::CampaignSettings;

/// A job that delivers one campaign to one recipient (the PHP `ProcessesCampaignRecipient`).
/// Register your own with `CampaignsServiceProvider::new().recipient_job::<J>()`; it records the
/// outcome with `campaigns().of(&campaign).mark_processed(..)` / `.mark_failed(..)`.
pub trait ProcessesCampaignRecipient: Job + Sized {
    /// The job for `recipient` of `campaign`.
    fn new(campaign: Campaign, recipient: CampaignRecipient) -> Self;
}

/// Mails the campaign's HTML content to the recipient's address, from the campaign's sender (a
/// blank sender keeps the mailer's `MAIL_FROM_*`). The default delivery job.
#[derive(Debug, Clone, Queueable)]
pub struct SendCampaignEmail {
    /// The campaign.
    pub campaign: Campaign,
    /// The recipient.
    pub recipient: CampaignRecipient,
}

impl ProcessesCampaignRecipient for SendCampaignEmail {
    fn new(campaign: Campaign, recipient: CampaignRecipient) -> Self {
        Self { campaign, recipient }
    }
}

#[job(name = "campaigns.send-email")]
impl SendCampaignEmail {
    async fn handle(self, attempt: &Attempt) -> laravel::Result<()> {
        if cancelled(attempt).await? {
            return Ok(());
        }
        let outcome = send_email(&self.campaign, &self.recipient).await;
        record(self.campaign, self.recipient, outcome).await
    }
}

async fn send_email(campaign: &Campaign, recipient: &CampaignRecipient) -> Result<()> {
    let address = recipient
        .reachable_at
        .clone()
        .ok_or_else(|| CampaignsError::RecipientHasNoAddress {
            recipient: recipient.uuid.clone(),
        })?;
    let mut to = Address::new(address);
    if !recipient.name.is_empty() {
        to = to.with_name(&recipient.name);
    }
    let mut message = Message::new().subject(&campaign.subject).html(campaign.content.clone());
    if !campaign.from_address.is_empty() {
        let mut from = Address::new(&campaign.from_address);
        if !campaign.from_name.is_empty() {
            from = from.with_name(&campaign.from_name);
        }
        message = message.from(from);
    }
    mail::to(to).send(message).await?;
    Ok(())
}

/// Sends the registered [`CampaignNotification`](crate::CampaignNotification) to the
/// recipient's address on the channel the `campaigns.channel` option names.
#[derive(Debug, Clone, Queueable)]
pub struct SendCampaignNotification {
    /// The campaign.
    pub campaign: Campaign,
    /// The recipient.
    pub recipient: CampaignRecipient,
}

impl ProcessesCampaignRecipient for SendCampaignNotification {
    fn new(campaign: Campaign, recipient: CampaignRecipient) -> Self {
        Self { campaign, recipient }
    }
}

#[job(name = "campaigns.send-notification")]
impl SendCampaignNotification {
    async fn handle(self, attempt: &Attempt) -> laravel::Result<()> {
        if cancelled(attempt).await? {
            return Ok(());
        }
        let outcome = send_notification(&self.campaign, &self.recipient).await;
        record(self.campaign, self.recipient, outcome).await
    }
}

async fn send_notification(campaign: &Campaign, recipient: &CampaignRecipient) -> Result<()> {
    let channel = CampaignSettings.notification_channel().await?;
    let address = recipient
        .reachable_at
        .clone()
        .ok_or_else(|| CampaignsError::RecipientHasNoAddress {
            recipient: recipient.uuid.clone(),
        })?;
    let route = CampaignRoute::new(channel, address, recipient.name.clone());
    let registry = CampaignsRegistry::current().await;
    let send = registry
        .notify(campaign.clone(), recipient.clone(), route)
        .ok_or(CampaignsError::NotificationNotConfigured)?;
    send.await?;
    Ok(())
}

/// Records the delivery's outcome; any failure is the recipient's, with its message.
async fn record(campaign: Campaign, recipient: CampaignRecipient, outcome: Result<()>) -> laravel::Result<()> {
    let campaigns = crate::campaigns().await;
    let handle = campaigns.of(&campaign);
    match outcome {
        Ok(()) => handle.mark_processed(recipient).await?,
        Err(error) => handle.mark_failed(recipient, &error.to_string()).await?,
    };
    Ok(())
}

/// Whether the job's batch was cancelled (the campaign was).
async fn cancelled(attempt: &Attempt) -> laravel::Result<bool> {
    let Some(id) = attempt.batch_id() else {
        return Ok(false);
    };
    Ok(laravel::queue::find_batch(id)
        .await?
        .is_some_and(|batch| batch.is_cancelled()))
}

/// The batch's `finally`: once every delivery ran (failed ones included), the campaign ends.
/// It carries a snapshot of the campaign, never a connection or a closure.
#[derive(Debug, Clone, Queueable)]
pub(crate) struct FinishCampaignBatch {
    pub(crate) campaign: Campaign,
}

#[callback(name = "campaigns.finish")]
impl FinishCampaignBatch {
    async fn finally(self, batch: &Batch) -> laravel::Result<()> {
        let mut campaign = self.campaign;
        campaign.batch = Some(batch.id().to_string());
        let store = crate::store::resolve().await?;
        FinishCampaign::new(store).execute(&campaign).await?;
        Ok(())
    }
}
