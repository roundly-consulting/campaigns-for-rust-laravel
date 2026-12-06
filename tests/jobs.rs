//! The delivery jobs: mail, notification, a host's own job, and the batch on the sending queue.

mod common;

use campaigns_for_rust_laravel::{
    Campaign, CampaignNotification, CampaignRecipient, CampaignRoute, CampaignStatus, CampaignsError,
    CampaignsServiceProvider, ProcessesCampaignRecipient, SendCampaignNotification, campaigns,
};
use laravel::mail::{self, Address, Message};
use laravel::notification::{self, ReceivesMail, ReceivesSlack, ReceivesSms};
use laravel::queue::{self, Queueable, job};
use laravel::testing::prelude::*;

/// The host's notification.
pub struct Newsletter {
    campaign: Campaign,
    recipient: CampaignRecipient,
}

impl CampaignNotification for Newsletter {
    fn new(campaign: Campaign, recipient: CampaignRecipient) -> Self {
        Self { campaign, recipient }
    }
}

#[laravel::notification]
impl Newsletter {
    fn sms(&self, _route: &CampaignRoute) -> String {
        format!("{}: {}", self.campaign.subject, self.recipient.name)
    }
}

/// The host's own delivery job.
#[derive(Debug, Clone, Queueable)]
pub struct Deliver {
    campaign: Campaign,
    recipient: CampaignRecipient,
}

impl ProcessesCampaignRecipient for Deliver {
    fn new(campaign: Campaign, recipient: CampaignRecipient) -> Self {
        Self { campaign, recipient }
    }
}

#[job(name = "tests.deliver")]
impl Deliver {
    async fn handle(self) -> laravel::Result<()> {
        let handle = campaigns().await?.of(&self.campaign);
        if self.recipient.reachable_at.as_deref() == Some("bounce@example.com") {
            handle.mark_failed(self.recipient, "Bounced").await?;
        } else {
            handle.mark_processed(self.recipient).await?;
        }
        Ok(())
    }
}

fn with_notification() -> Application {
    common::configure_with(
        CampaignsServiceProvider::new()
            .recipient_job::<SendCampaignNotification>()
            .notification::<Newsletter>(),
    )
    .with_env("CAMPAIGNS_STORE", "database")
    .with_env("CAMPAIGNS_NOTIFICATION_CHANNEL", "sms")
    .create()
}

fn without_notification() -> Application {
    common::configure_with(CampaignsServiceProvider::new().recipient_job::<SendCampaignNotification>())
        .with_env("CAMPAIGNS_STORE", "database")
        .create()
}

fn with_own_job() -> Application {
    common::configure_with(CampaignsServiceProvider::new().recipient_job::<Deliver>())
        .with_env("CAMPAIGNS_STORE", "database")
        .with_env("CAMPAIGNS_SENDING_QUEUE", "campaigns")
        .create()
}

#[laravel::test(app = with_notification)]
async fn the_notification_job_routes_the_registered_notification(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let notifications = notification::fake();
    let campaign = campaigns()
        .await?
        .create("Sale", "Body")
        .to_recipient(CampaignRecipient::address("Ann", "+421900000001"))
        .dispatch()
        .await?;
    assert_eq!(campaign.progress.status, CampaignStatus::Completed);
    let route = CampaignRoute::new("sms", "+421900000001", "Ann");
    notifications.assert_sent_to_where::<Newsletter>(&route, |sent| {
        sent.notification().recipient.name == "Ann" && sent.notification().campaign.subject == "Sale"
    });
    Ok(())
}

#[laravel::test(app = without_notification)]
async fn the_notification_job_fails_each_recipient_without_a_notification(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let campaign = campaigns()
        .await?
        .create("Sale", "Body")
        .to("ann@example.com")
        .dispatch()
        .await?;
    assert_eq!(campaign.progress.status, CampaignStatus::Failed);
    let recipient = campaigns().await?.recipients(&campaign.uuid, 0, None).await?.remove(0);
    assert_eq!(
        recipient.error_message,
        Some(CampaignsError::NotificationNotConfigured.to_string())
    );
    Ok(())
}

#[laravel::test(app = with_own_job)]
async fn a_host_job_delivers_on_the_sending_queue(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let campaign = campaigns()
        .await?
        .create("Sale", "Body")
        .to("ann@example.com")
        .to("bounce@example.com")
        .dispatch()
        .await?;
    assert_eq!(campaign.progress.status, CampaignStatus::Completed);
    assert_eq!((campaign.progress.sent, campaign.progress.failed), (1, 1));
    Ok(())
}

#[laravel::test(app = with_own_job)]
async fn the_batch_goes_to_the_sending_queue_and_finishes_later(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let queue = queue::fake();
    let campaign = campaigns()
        .await?
        .create("Sale", "Body")
        .to_all(["a@example.com", "b@example.com"])
        .dispatch()
        .await?;
    assert_eq!(campaign.progress.status, CampaignStatus::Processing);
    assert!(campaign.batch.is_some(), "the batch id is stored");
    queue.assert_batched(|batch| {
        batch.jobs().len() == 2 && batch.allows_failures() && batch.jobs().get::<Deliver>(0).is_some()
    });
    Ok(())
}

#[laravel::test(app = common::create_database)]
async fn the_mail_job_keeps_the_mailer_sender_when_the_campaign_has_none(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mail = mail::fake();
    campaigns()
        .await?
        .create("Sale", "<b>Body</b>")
        .to_recipient(CampaignRecipient::address("", "ann@example.com"))
        .dispatch()
        .await?;
    mail.assert_sent_where::<Message>(|sent| {
        sent.has_to("ann@example.com") && sent.html().is_some_and(|html| html.contains("<b>Body</b>"))
    });
    Ok(())
}

#[test]
fn a_route_answers_only_on_its_channel() {
    let mail_route = CampaignRoute::new("mail", "ann@example.com", "Ann");
    assert_eq!(
        mail_route.mail_address(),
        Some(Address::new("ann@example.com").with_name("Ann"))
    );
    assert!(mail_route.sms_number().is_none());
    assert!(mail_route.slack_route().is_none());
    assert_eq!(
        CampaignRoute::new("mail", "ann@example.com", "").mail_address(),
        Some(Address::new("ann@example.com"))
    );
    assert!(
        CampaignRoute::new("vonage", "+421900000001", "Ann")
            .sms_number()
            .is_some()
    );
    assert!(CampaignRoute::new("slack", "#general", "Ann").slack_route().is_some());
    assert!(
        CampaignRoute::new("slack", "https://hooks.slack.com/services/T/B/x", "Ann")
            .slack_route()
            .is_some()
    );
    // Any other URL gets no route (Q26).
    assert!(
        CampaignRoute::new("slack", "https://hooks.slack.test/x", "Ann")
            .slack_route()
            .is_none()
    );
    assert!(CampaignRoute::new("slack", "#general", "Ann").mail_address().is_none());
}
