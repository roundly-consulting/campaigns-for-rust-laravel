//! Races, partial writes and failures around the lifecycle: cancel during start, atomic prepare,
//! a failing listener, a lost compare-and-set, a failed batch callback, and the delivery jobs'
//! guards.

mod common;

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use campaigns_for_rust_laravel::events::{CampaignPrepared, CampaignStarted, RecipientFailed};
use campaigns_for_rust_laravel::store::{CampaignStore, DatabaseCampaignStore, InMemoryCampaignStore, RecipientCounts};
use campaigns_for_rust_laravel::{
    Campaign, CampaignNotification, CampaignRecipient, CampaignRoute, CampaignStatus, CampaignsConfig, CampaignsError,
    CampaignsServiceProvider, SendCampaignEmail, SendCampaignNotification, campaigns,
};
use laravel::event::{self, Event};
use laravel::mail::{self, Message};
use laravel::notification::ReceivesSlack;
use laravel::queue::{self, BatchId};
use laravel::testing::prelude::*;
use package_toolkit_for_rust_laravel::async_trait;

const UUID: &str = "3b0f8a52-6c1e-4f7a-9d2b-8e5c4a1f0d73";

async fn cancel_on_start(event: Event<CampaignStarted>) -> laravel::Result<()> {
    campaigns().await?.cancel(&event.campaign.uuid).await?;
    Ok(())
}

fn cancelling_memory() -> Application {
    common::configure()
        .with_events(|events, _| {
            events.listen(cancel_on_start);
        })
        .create()
}

fn cancelling_database() -> Application {
    common::configure()
        .with_env("CAMPAIGNS_STORE", "database")
        .with_events(|events, _| {
            events.listen(cancel_on_start);
        })
        .create()
}

async fn a_cancel_during_start_sends_nothing() -> laravel::Result<()> {
    let mail = mail::fake();
    let campaign = campaigns()
        .await?
        .create("Sale", "Body")
        .to_all(["a@example.com", "b@example.com"])
        .prepare()
        .await?;
    let started = campaigns().await?.start(&campaign.uuid).await?;
    assert_eq!(started.progress.status, CampaignStatus::Canceled);
    mail.assert_nothing_sent();
    Ok(())
}

#[laravel::test(app = cancelling_memory)]
async fn a_cancel_while_start_queues_sends_nothing_in_memory(app: Application) -> laravel::Result<()> {
    let _ = &app;
    a_cancel_during_start_sends_nothing().await
}

#[laravel::test(app = cancelling_database)]
async fn a_cancel_while_start_queues_sends_nothing_in_the_database(app: Application) -> laravel::Result<()> {
    let _ = &app;
    a_cancel_during_start_sends_nothing().await
}

async fn started_listener_fails(_event: Event<CampaignStarted>) -> laravel::Result<()> {
    Err(laravel::Error::msg("host listener failed"))
}

fn failing_start_listener() -> Application {
    common::configure()
        .with_env("CAMPAIGNS_STORE", "database")
        .with_events(|events, _| {
            events.listen(started_listener_fails);
        })
        .create()
}

#[laravel::test(app = failing_start_listener)]
async fn a_failed_start_moves_the_campaign_back_to_pending(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mail = mail::fake();
    let campaign = campaigns()
        .await?
        .create("Sale", "Body")
        .to("a@example.com")
        .prepare()
        .await?;
    let error = campaigns().await?.start(&campaign.uuid).await.err();
    assert!(error.is_some_and(|error| error.to_string().contains("host listener failed")));
    let stored = campaigns().await?.find_or_fail(&campaign.uuid).await?;
    assert_eq!(stored.progress.status, CampaignStatus::Pending);
    assert!(stored.started_at.is_none() && stored.batch.is_none());
    mail.assert_nothing_sent();
    // Still startable: the second try fails on the listener again, not on the status.
    let again = campaigns().await?.start(&campaign.uuid).await.err();
    assert!(
        again
            .as_ref()
            .is_some_and(|error| !matches!(error, CampaignsError::CannotStart { .. })),
        "{again:?}"
    );
    Ok(())
}

async fn prepared_listener_fails(_event: Event<CampaignPrepared>) -> laravel::Result<()> {
    Err(laravel::Error::msg("host listener failed"))
}

fn failing_prepare_listener(store: &str) -> Application {
    common::configure()
        .with_env("CAMPAIGNS_STORE", store)
        .with_events(|events, _| {
            events.listen(prepared_listener_fails);
        })
        .create()
}

fn failing_prepare_in_memory() -> Application {
    failing_prepare_listener("memory")
}

fn failing_prepare_in_the_database() -> Application {
    failing_prepare_listener("database")
}

async fn a_failed_prepare_leaves_nothing() -> laravel::Result<()> {
    let prepared = campaigns()
        .await?
        .create("Sale", "Body")
        .uuid(UUID)
        .to_all(["a@example.com", "b@example.com"])
        .prepare()
        .await;
    assert!(prepared.is_err());
    assert!(campaigns().await?.find(UUID).await?.is_none());
    assert_eq!(campaigns().await?.recipients(UUID, 0, None).await?.len(), 0);
    // The uuid is free: the retry fails on the listener again, never on a taken uuid.
    let again = campaigns()
        .await?
        .create("Sale", "Body")
        .uuid(UUID)
        .prepare()
        .await
        .err();
    assert!(
        again
            .as_ref()
            .is_some_and(|error| !matches!(error, CampaignsError::CampaignAlreadyExists { .. })),
        "{again:?}"
    );
    Ok(())
}

#[laravel::test(app = failing_prepare_in_memory)]
async fn a_failed_prepare_leaves_nothing_in_memory(app: Application) -> laravel::Result<()> {
    let _ = &app;
    a_failed_prepare_leaves_nothing().await
}

#[laravel::test(app = failing_prepare_in_the_database)]
async fn a_failed_prepare_leaves_nothing_in_the_database(app: Application) -> laravel::Result<()> {
    let _ = &app;
    a_failed_prepare_leaves_nothing().await
}

#[laravel::test(app = common::create_database)]
async fn a_refused_recipient_leaves_no_half_prepared_campaign(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let refused = CampaignRecipient::new("r-1", "Zed", Some("zed@example.com".to_owned()), None)?;
    let prepared = campaigns()
        .await?
        .create("Sale", "Body")
        .uuid(UUID)
        .to("ann@example.com")
        .to_recipient(refused)
        .prepare()
        .await;
    assert!(matches!(prepared, Err(CampaignsError::NotAUuid { .. })), "{prepared:?}");
    assert!(campaigns().await?.find(UUID).await?.is_none());
    assert_eq!(
        campaigns_for_rust_laravel::models::CampaignRecipientRecord::query()
            .count()
            .await?,
        0
    );
    let campaign = campaigns()
        .await?
        .create("Sale", "Body")
        .uuid(UUID)
        .to("ann@example.com")
        .prepare()
        .await?;
    assert_eq!(
        (campaign.progress.status, campaign.progress.total),
        (CampaignStatus::Pending, 1)
    );
    Ok(())
}

#[laravel::test(app = common::create_database)]
async fn a_hard_deleted_campaign_never_frees_its_uuid_for_a_resend(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mail = mail::fake();
    campaigns()
        .await?
        .create("Sale", "Body")
        .uuid(UUID)
        .to_all(["a@example.com", "b@example.com"])
        .prepare()
        .await?;
    let uuid = laravel::str::Uuid::try_parse(UUID).unwrap_or_else(|error| panic!("{error}"));
    campaigns_for_rust_laravel::models::CampaignRecord::query()
        .filter(campaigns_for_rust_laravel::models::CampaignRecord::uuid.eq(uuid))
        .delete()
        .await?;
    let again = campaigns()
        .await?
        .create("Sale", "Body")
        .uuid(UUID)
        .to("c@example.com")
        .prepare()
        .await;
    assert!(
        matches!(again, Err(CampaignsError::CampaignAlreadyExists { .. })),
        "{again:?}"
    );
    mail.assert_nothing_sent();
    Ok(())
}

#[tokio::test]
async fn the_memory_store_saves_recipients_in_linear_time() -> laravel::Result<()> {
    let store = InMemoryCampaignStore::default();
    let recipients: Vec<CampaignRecipient> = (0..50_000_u32)
        .map(|index| {
            CampaignRecipient::new(
                format!("{index:08x}-0000-4000-8000-000000000000"),
                "R",
                Some(format!("r{index}@example.com")),
                None,
            )
        })
        .collect::<Result<_, _>>()?;
    assert!(store.insert(&Campaign::new(UUID, "x", "x", "", "")).await?);
    let started = std::time::Instant::now();
    store.save_recipients(UUID, &recipients).await?;
    store.save_recipients(UUID, &recipients[..1_000]).await?;
    assert!(
        started.elapsed() < std::time::Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(store.count_recipients(UUID).await?.total, 50_000);
    assert_eq!(
        store.find_recipient(UUID, &recipients[49_999].uuid).await?,
        Some(recipients[49_999].clone().for_campaign(UUID))
    );
    Ok(())
}

/// The database store with a hook that plays another process at one moment.
struct Hooked {
    inner: DatabaseCampaignStore,
    hook: Hook,
    fired: AtomicBool,
}

#[derive(Clone, Copy)]
enum Hook {
    /// A worker finishes the campaign as soon as its batch reads cancelled (the batch's `finally`).
    FinishOnceTheBatchIsCancelled,
    /// A start moves the campaign to Processing just before a cancel writes.
    StartBeforeTheCancelWrites,
    /// The next [`STALE_READS`] reads miss the batch id (read before the start recorded it).
    StaleBatchReads,
}

/// How many reads still miss the batch id under [`Hook::StaleBatchReads`].
static STALE_READS: Mutex<usize> = Mutex::new(0);

fn stale_read() -> bool {
    let mut left = STALE_READS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let stale = *left > 0;
    *left = left.saturating_sub(1);
    stale
}

#[async_trait]
impl CampaignStore for Hooked {
    async fn find(&self, uuid: &str) -> campaigns_for_rust_laravel::Result<Option<Campaign>> {
        let found = self.inner.find(uuid).await?;
        if let Hook::FinishOnceTheBatchIsCancelled = self.hook
            && let Some(campaign) = &found
            && campaign.progress.status == CampaignStatus::Processing
            && let Some(id) = campaign.batch.as_deref().and_then(|id| id.parse::<BatchId>().ok())
            && queue::find_batch(id).await?.is_some_and(|batch| batch.is_cancelled())
        {
            let mut finished = campaign.clone();
            finished.progress.status = CampaignStatus::Completed;
            finished.ended_at = Some(laravel::now().timestamp());
            self.inner.save_if_status(&finished, CampaignStatus::Processing).await?;
            return self.inner.find(uuid).await;
        }
        if let Hook::StaleBatchReads = self.hook
            && stale_read()
        {
            return Ok(found.map(|mut campaign| {
                campaign.batch = None;
                campaign
            }));
        }
        Ok(found)
    }

    async fn all(&self, offset: usize, limit: usize) -> campaigns_for_rust_laravel::Result<Vec<Campaign>> {
        self.inner.all(offset, limit).await
    }

    async fn insert(&self, campaign: &Campaign) -> campaigns_for_rust_laravel::Result<bool> {
        self.inner.insert(campaign).await
    }

    async fn save(&self, campaign: &Campaign) -> campaigns_for_rust_laravel::Result<()> {
        self.inner.save(campaign).await
    }

    async fn save_if_status(
        &self,
        campaign: &Campaign,
        expected: CampaignStatus,
    ) -> campaigns_for_rust_laravel::Result<bool> {
        if let Hook::StartBeforeTheCancelWrites = self.hook
            && campaign.progress.status == CampaignStatus::Canceled
            && expected == CampaignStatus::Pending
            && !self.fired.swap(true, Ordering::SeqCst)
        {
            let mut started = campaign.clone();
            started.progress.status = CampaignStatus::Processing;
            started.ended_at = None;
            started.started_at = Some(laravel::now().timestamp());
            self.inner.save_if_status(&started, CampaignStatus::Pending).await?;
        }
        self.inner.save_if_status(campaign, expected).await
    }

    async fn save_recipients(
        &self,
        uuid: &str,
        recipients: &[CampaignRecipient],
    ) -> campaigns_for_rust_laravel::Result<()> {
        self.inner.save_recipients(uuid, recipients).await
    }

    async fn recipients(
        &self,
        uuid: &str,
        offset: usize,
        limit: Option<usize>,
    ) -> campaigns_for_rust_laravel::Result<Vec<CampaignRecipient>> {
        self.inner.recipients(uuid, offset, limit).await
    }

    async fn find_recipient(
        &self,
        uuid: &str,
        recipient: &str,
    ) -> campaigns_for_rust_laravel::Result<Option<CampaignRecipient>> {
        self.inner.find_recipient(uuid, recipient).await
    }

    async fn count_recipients(&self, uuid: &str) -> campaigns_for_rust_laravel::Result<RecipientCounts> {
        self.inner.count_recipients(uuid).await
    }
}

fn hooked(hook: Hook) -> Application {
    common::configure_with(CampaignsServiceProvider::new().store(Hooked {
        inner: DatabaseCampaignStore,
        hook,
        fired: AtomicBool::new(false),
    }))
    .with_env("QUEUE_CONNECTION", "database")
    .create()
}

fn finishing_on_cancel() -> Application {
    hooked(Hook::FinishOnceTheBatchIsCancelled)
}

fn starting_before_cancel() -> Application {
    hooked(Hook::StartBeforeTheCancelWrites)
}

fn stale_batch_reads() -> Application {
    hooked(Hook::StaleBatchReads)
}

#[laravel::test(app = stale_batch_reads)]
async fn a_cancel_on_a_stale_read_keeps_and_cancels_the_batch(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let campaign = campaigns()
        .await?
        .create("Sale", "Body")
        .to_all(["a@example.com", "b@example.com"])
        .dispatch()
        .await?;
    assert_eq!(campaign.progress.status, CampaignStatus::Processing);
    let batch = campaign.batch.clone().expect("a batch");
    *STALE_READS.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = 2;
    let cancelled = campaigns().await?.cancel(&campaign.uuid).await?;
    assert_eq!(cancelled.progress.status, CampaignStatus::Canceled);
    let stored = DatabaseCampaignStore.find(&campaign.uuid).await?.expect("stored");
    assert_eq!(stored.batch.as_deref(), Some(batch.as_str()));
    let id: BatchId = batch.parse().expect("a batch id");
    assert!(queue::find_batch(id).await?.is_some_and(|batch| batch.is_cancelled()));
    Ok(())
}

#[laravel::test(app = finishing_on_cancel)]
async fn a_cancel_moves_the_status_before_it_cancels_the_batch(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = event::fake();
    let campaign = campaigns()
        .await?
        .create("Sale", "Body")
        .to_all(["a@example.com", "b@example.com"])
        .dispatch()
        .await?;
    assert_eq!(campaign.progress.status, CampaignStatus::Processing);
    let cancelled = campaigns().await?.cancel(&campaign.uuid).await?;
    assert_eq!(cancelled.progress.status, CampaignStatus::Canceled);
    events.assert_dispatched::<campaigns_for_rust_laravel::events::CampaignCancelled>();
    let batch = campaigns().await?.of(&cancelled).batch().await?;
    assert!(batch.is_some_and(|batch| batch.is_cancelled()));
    Ok(())
}

#[laravel::test(app = starting_before_cancel)]
async fn a_cancel_that_loses_to_a_start_still_cancels(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let campaign = campaigns()
        .await?
        .create("Sale", "Body")
        .to("a@example.com")
        .prepare()
        .await?;
    let cancelled = campaigns().await?.cancel(&campaign.uuid).await?;
    assert_eq!(cancelled.progress.status, CampaignStatus::Canceled);
    Ok(())
}

#[laravel::test(app = common::create_database)]
async fn a_processing_campaign_whose_batch_finished_heals_on_read(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _mail = mail::fake();
    let campaign = campaigns()
        .await?
        .create("Sale", "Body")
        .to("a@example.com")
        .dispatch()
        .await?;
    assert_eq!(campaign.progress.status, CampaignStatus::Completed);
    // The batch's `finally` failed (a database blip): the campaign stayed Processing.
    let mut stuck = campaign.clone();
    stuck.progress.status = CampaignStatus::Processing;
    stuck.ended_at = None;
    DatabaseCampaignStore.save(&stuck).await?;
    let found = campaigns().await?.find_or_fail(&campaign.uuid).await?;
    assert_eq!(found.progress.status, CampaignStatus::Completed);
    assert!(found.ended_at.is_some());
    let listed = campaigns().await?.all(0, 10).await?;
    assert_eq!(listed[0].progress.status, CampaignStatus::Completed);
    Ok(())
}

/// A notification that only has an SMS.
pub struct TextOnly {
    campaign: Campaign,
}

impl CampaignNotification for TextOnly {
    fn new(campaign: Campaign, _recipient: CampaignRecipient) -> Self {
        Self { campaign }
    }
}

#[laravel::notification]
impl TextOnly {
    fn sms(&self, _route: &CampaignRoute) -> String {
        self.campaign.subject.clone()
    }
}

fn text_only(channel: &str) -> Application {
    common::configure_with(
        CampaignsServiceProvider::new()
            .recipient_job::<SendCampaignNotification>()
            .notification::<TextOnly>(),
    )
    .with_env("CAMPAIGNS_STORE", "database")
    .with_env("CAMPAIGNS_NOTIFICATION_CHANNEL", channel)
    .create()
}

fn text_only_on_mail() -> Application {
    text_only("mail")
}

fn text_only_on_sms() -> Application {
    text_only("sms")
}

fn text_only_on_slack() -> Application {
    text_only("slack")
}

async fn the_only_recipient_failed(address: &str, reason: &str) -> laravel::Result<()> {
    let notifications = laravel::notification::fake();
    let campaign = campaigns().await?.create("Sale", "Body").to(address).dispatch().await?;
    assert_eq!(campaign.progress.status, CampaignStatus::Failed);
    let recipient = campaigns().await?.recipients(&campaign.uuid, 0, None).await?.remove(0);
    assert!(
        recipient
            .error_message
            .as_deref()
            .is_some_and(|error| error.contains(reason)),
        "{:?}",
        recipient.error_message
    );
    notifications.assert_nothing_sent();
    Ok(())
}

#[laravel::test(app = text_only_on_mail)]
async fn a_channel_the_notification_does_not_answer_fails_the_recipient(app: Application) -> laravel::Result<()> {
    let _ = &app;
    the_only_recipient_failed("ann@example.com", "[mail]").await
}

#[laravel::test(app = text_only_on_sms)]
async fn an_unknown_channel_option_fails_the_recipient(app: Application) -> laravel::Result<()> {
    let _ = &app;
    <campaigns_for_rust_laravel::settings::DefaultChannel as options_for_rust_laravel::Setting>::global()
        .set("telegram".to_owned())
        .await?;
    the_only_recipient_failed("ann@example.com", "telegram").await
}

#[laravel::test(app = text_only_on_slack)]
async fn a_slack_address_outside_hooks_slack_com_is_refused(app: Application) -> laravel::Result<()> {
    let _ = &app;
    the_only_recipient_failed("https://internal.example/hook", "hooks.slack.com").await
}

#[test]
fn only_slack_webhook_urls_become_webhooks() {
    let route = |address: &str| CampaignRoute::new("slack", address, "x").slack_route();
    assert!(route("https://internal.example/hook").is_none());
    assert!(route("http://hooks.slack.com/services/x").is_none());
    assert!(route("https://hooks.slack.com/services/T0/B0/x").is_some());
    assert!(route("#general").is_some());
}

#[test]
fn an_unknown_notification_channel_fails_the_boot() {
    let mut config = CampaignsConfig::current();
    campaigns_for_rust_laravel::recipient_key_type().clone_into(&mut config.recipient_key_type);
    config.notification_channel = "telegram".to_owned();
    assert!(config.validate().is_err());
    for channel in ["mail", "sms", "vonage", "slack", ""] {
        config.notification_channel = channel.to_owned();
        assert!(config.validate().is_ok(), "{channel}");
    }
}

#[laravel::test(app = common::create_database)]
async fn a_long_failure_reason_is_cut_where_it_is_stored(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = event::fake();
    let campaign = campaigns()
        .await?
        .create("Sale", "Body")
        .to("a@example.com")
        .prepare()
        .await?;
    let recipient = campaigns().await?.recipients(&campaign.uuid, 0, None).await?.remove(0);
    let reason = "é".repeat(35_000);
    campaigns()
        .await?
        .of(&campaign)
        .mark_failed(recipient.clone(), &reason)
        .await?;
    let stored = campaigns().await?.recipient(&campaign.uuid, &recipient.uuid).await?;
    let message = stored.error_message.unwrap_or_default();
    assert!(message.len() <= 60_000 && message.len() > 59_000, "{}", message.len());
    events.assert_dispatched_where::<RecipientFailed>(|failed| failed.error.len() == 70_000);
    Ok(())
}

#[laravel::test(app = common::create_database)]
async fn a_delivery_job_skips_a_processed_recipient_and_a_cancelled_campaign(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mail = mail::fake();
    let campaign = campaigns()
        .await?
        .create("Sale", "Body")
        .to_all(["a@example.com", "b@example.com"])
        .prepare()
        .await?;
    let recipients = campaigns().await?.recipients(&campaign.uuid, 0, None).await?;
    let job = |index: usize| {
        <SendCampaignEmail as campaigns_for_rust_laravel::ProcessesCampaignRecipient>::new(
            campaign.clone(),
            recipients[index].clone(),
        )
    };
    queue::dispatch(job(0)).await?;
    queue::dispatch(job(0)).await?;
    mail.assert_sent_times::<Message>(1);

    campaigns().await?.cancel(&campaign.uuid).await?;
    queue::dispatch(job(1)).await?;
    mail.assert_sent_times::<Message>(1);
    Ok(())
}

async fn an_upper_case_uuid_is_kept_lower_case() -> laravel::Result<()> {
    const UPPER: &str = "3B0F8A52-6C1E-4F7A-9D2B-8E5C4A1F0D73";
    let campaign = campaigns()
        .await?
        .create("Sale", "Body")
        .uuid(UPPER)
        .to("a@example.com")
        .prepare()
        .await?;
    assert_eq!(campaign.uuid, UPPER.to_lowercase());
    let recipient = campaigns().await?.recipients(UPPER, 0, None).await?.remove(0);
    let mine = Campaign::new(UPPER, "Sale", "Body", "", "");
    let processed = campaigns().await?.of(&mine).mark_processed(recipient).await?;
    assert!(processed.has_been_processed);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_upper_case_uuid_is_kept_lower_case_in_memory(app: Application) -> laravel::Result<()> {
    let _ = &app;
    an_upper_case_uuid_is_kept_lower_case().await
}

#[laravel::test(app = common::create_database)]
async fn an_upper_case_uuid_is_kept_lower_case_in_the_database(app: Application) -> laravel::Result<()> {
    let _ = &app;
    an_upper_case_uuid_is_kept_lower_case().await
}

#[laravel::test(app = common::create_database)]
async fn a_trashed_contact_is_no_recipient(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut contact = contacts_for_rust_laravel::Contact::factory()
        .of_type("email")
        .state(|contact, _| contact.value(Some("gone@example.com".to_owned())))
        .create()
        .await?;
    contact.deleted_at = Some(laravel::now().timestamp());
    let pending = campaigns().await?.create("Sale", "Body").to_contact(&contact).await?;
    assert_eq!(pending.recipients().len(), 0);
    Ok(())
}

#[tokio::test]
async fn the_actions_never_panic_outside_an_application() {
    let store: Arc<dyn CampaignStore> = Arc::new(InMemoryCampaignStore::default());
    let campaign = Campaign::new(UUID, "Sale", "Body", "", "");
    let prepared = campaigns_for_rust_laravel::actions::PrepareCampaign::new(Arc::clone(&store))
        .execute(&campaign, Vec::new())
        .await;
    assert!(prepared.is_err());
    let fake = campaigns_for_rust_laravel::CampaignsFake::new();
    let prepared = campaigns_for_rust_laravel::CampaignsApi::prepare(
        &fake,
        &campaign,
        vec![CampaignRecipient::address("Ann", "ann@example.com")],
    )
    .await;
    assert!(prepared.is_ok());
    assert!(
        campaigns_for_rust_laravel::CampaignsApi::start(&fake, UUID)
            .await
            .is_ok_and(|started| started.started_at.is_some())
    );
    assert!(
        campaigns_for_rust_laravel::CampaignsApi::cancel(&fake, UUID)
            .await
            .is_ok_and(|cancelled| cancelled.progress.status == CampaignStatus::Canceled)
    );
}

#[test]
fn wrapped_errors_keep_their_type() {
    let error = CampaignsError::from(contacts_for_rust_laravel::ContactsError::UnsupportedKey(
        "team:acme".to_owned(),
    ));
    assert!(matches!(
        error,
        CampaignsError::Contacts(contacts_for_rust_laravel::ContactsError::UnsupportedKey(_))
    ));
    let framework = CampaignsError::from(contacts_for_rust_laravel::ContactsError::Framework(
        laravel::Error::from(CampaignsError::NotificationNotConfigured),
    ));
    assert!(matches!(framework, CampaignsError::NotificationNotConfigured));
    let options = CampaignsError::from(options_for_rust_laravel::OptionsError::Framework(laravel::Error::msg(
        "down",
    )));
    assert!(matches!(options, CampaignsError::Framework(_)));
}

#[laravel::test(app = common::create_database)]
async fn records_trash_restore_and_force_delete(app: Application) -> laravel::Result<()> {
    use campaigns_for_rust_laravel::events::{CampaignRestored, CampaignTrashed, RecipientRestored, RecipientTrashed};
    use campaigns_for_rust_laravel::models::{CampaignRecipientRecord, CampaignRecord};

    let _ = &app;
    let mail = mail::fake();
    let events = event::fake();
    campaigns()
        .await?
        .create("Sale", "Body")
        .uuid(UUID)
        .to_all(["a@example.com", "b@example.com"])
        .prepare()
        .await?;
    let mut record = CampaignRecord::not_trashed()
        .first()
        .await?
        .unwrap_or_else(|| panic!("no campaign"));
    record.trash().await?;
    assert!(record.trashed());
    events.assert_dispatched::<CampaignTrashed>();
    events.assert_not_dispatched::<laravel::model::Updated<CampaignRecord>>();
    assert!(campaigns().await?.find(UUID).await?.is_none());
    // Trashing keeps the uuid taken.
    let again = campaigns()
        .await?
        .create("Sale", "Body")
        .uuid(UUID)
        .to("c@example.com")
        .prepare()
        .await;
    assert!(matches!(again, Err(CampaignsError::CampaignAlreadyExists { .. })));
    record.restore().await?;
    events.assert_dispatched::<CampaignRestored>();
    assert!(campaigns().await?.find(UUID).await?.is_some());

    let mut recipient = CampaignRecipientRecord::not_trashed()
        .first()
        .await?
        .unwrap_or_else(|| panic!("no recipient"));
    recipient.trash().await?;
    events.assert_dispatched::<RecipientTrashed>();
    assert_eq!(CampaignRecipientRecord::only_trashed().count().await?, 1);
    assert_eq!(campaigns().await?.recipients(UUID, 0, None).await?.len(), 1);
    recipient.restore().await?;
    events.assert_dispatched::<RecipientRestored>();
    let extra = CampaignRecipientRecord::factory().create().await?;
    extra.force_delete().await?;
    assert_eq!(CampaignRecipientRecord::query().count().await?, 2);

    // Force-deleting frees the uuid: the new campaign sends only to its own recipient.
    record.force_delete().await?;
    assert_eq!(CampaignRecipientRecord::query().count().await?, 0);
    campaigns()
        .await?
        .create("Sale", "Body")
        .uuid(UUID)
        .to("c@example.com")
        .dispatch()
        .await?;
    mail.assert_sent_times::<Message>(1);
    Ok(())
}
