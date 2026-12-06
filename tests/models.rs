//! The records, their factories and relations, and the small value types.

#![cfg_attr(any(feature = "uuid-keys", feature = "ulid-keys"), allow(unused_imports))]

mod common;

use std::sync::Arc;

use campaigns_for_rust_laravel::models::{CampaignRecipientRecord, CampaignRecord};
use campaigns_for_rust_laravel::{
    CampaignStatus, Campaigns, CampaignsError, CampaignsManager, CampaignsServiceProvider, InMemoryCampaignStore,
    ModelRef, campaigns,
};
use laravel::mail;
use laravel::testing::prelude::*;

#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))] // an integer-keyed `User`
#[laravel::test(app = common::create_database)]
async fn records_relate_and_trash(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let campaign = CampaignRecord::factory().create().await?;
    assert_eq!(campaign.status, CampaignStatus::Created);
    assert!(!campaign.trashed());
    let user = common::user("Ann").await;
    let reference = ModelRef::new("user", user.id);
    let modelled = CampaignRecipientRecord::factory()
        .in_campaign(campaign.uuid)
        .for_model(&reference, false)
        .create()
        .await?;
    let addressed = CampaignRecipientRecord::factory()
        .in_campaign(campaign.uuid)
        .for_model(&reference, true)
        .create()
        .await?;
    CampaignRecipientRecord::factory().create().await?;

    assert_eq!(modelled.recipient(), Some(reference.clone()));
    assert!(modelled.reachable_at.is_none());
    assert!(addressed.reachable_at.is_some());
    assert!(!modelled.trashed());
    assert_eq!(campaign.recipients().await?.len(), 2);
    assert_eq!(modelled.campaign().await?.map(|found| found.id), Some(campaign.id));
    assert_eq!(CampaignRecipientRecord::not_trashed().count().await?, 3);

    let mut gone = campaign.clone();
    laravel::model::update!(gone {
        deleted_at: Some(laravel::now().timestamp())
    })
    .await?;
    assert!(gone.trashed());
    assert_eq!(CampaignRecord::not_trashed().count().await?, 0);
    assert_eq!(CampaignRecord::only_trashed().count().await?, 1);
    // The PHP relation applies the campaign's SoftDeletes scope.
    assert!(modelled.campaign().await?.is_none());
    assert!(
        modelled
            .campaign_with_trashed()
            .await?
            .is_some_and(|found| found.trashed())
    );
    Ok(())
}

#[laravel::test(app = common::create_database)]
async fn handles_start_and_cancel(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _mail = mail::fake();
    let api = campaigns().await?;
    assert!(format!("{api:?}").contains("Campaigns"));
    let first = api.create("One", "Body").to("a@example.com").prepare().await?;
    let handle = api.of(&first);
    assert!(format!("{handle:?}").contains(&first.uuid));
    assert_eq!(handle.get().await?.progress.status, CampaignStatus::Pending);
    let started = handle.start().await?;
    assert_eq!(started.progress.status, CampaignStatus::Completed);
    assert!(handle.batch().await?.is_some_and(|batch| batch.total_jobs() == 1));

    let second = api.create("Two", "Body").to("b@example.com").prepare().await?;
    assert_eq!(
        api.of(&second).cancel().await?.progress.status,
        CampaignStatus::Canceled
    );

    let own = Campaigns::new(Arc::new(CampaignsManager));
    assert_eq!(
        own.find_or_fail(&second.uuid).await?.progress.status,
        CampaignStatus::Canceled
    );
    Ok(())
}

#[test]
fn statuses_read_and_print_their_values() {
    for status in CampaignStatus::ALL {
        assert_eq!(CampaignStatus::from_value(status.as_str()), Some(status));
        assert_eq!(status.to_string(), status.as_str());
    }
    assert_eq!(CampaignStatus::from_value("Sent"), None);
}

#[test]
fn errors_keep_their_kind_through_the_framework() {
    let error = CampaignsError::CampaignNotFound { uuid: "x".to_owned() };
    let framework: laravel::Error = error.clone().into();
    assert!(matches!(
        CampaignsError::lift(framework),
        CampaignsError::CampaignNotFound { .. }
    ));
    let other = laravel::Error::msg("boom");
    assert!(matches!(CampaignsError::from(other), CampaignsError::Framework(_)));
    assert_eq!(
        CampaignsError::UnsavedModel.to_string(),
        "A model recipient needs a saved model with an int or string key."
    );
    assert!(
        CampaignsError::NotAUuid { uuid: "x".to_owned() }
            .to_string()
            .contains("[x]")
    );
}

#[test]
fn the_provider_registry_reports_what_was_registered() {
    let provider = CampaignsServiceProvider::new()
        .owner::<common::User>()
        .store(InMemoryCampaignStore::default())
        .recipient_job::<campaigns_for_rust_laravel::SendCampaignNotification>();
    let debug = format!("{provider:?}");
    assert!(debug.contains("user"), "{debug}");
    assert!(debug.contains("SendCampaignNotification"), "{debug}");
}

fn with_own_store() -> Application {
    common::configure_with(CampaignsServiceProvider::new().store(InMemoryCampaignStore::default())).create()
}

#[laravel::test(app = with_own_store)]
async fn a_registered_store_is_shared_by_every_context(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _mail = mail::fake();
    let campaign = campaigns()
        .await?
        .create("Hi", "Body")
        .to("a@example.com")
        .dispatch()
        .await?;
    // One store instance for the application: the jobs' outcomes land where the request reads.
    assert_eq!(campaign.progress.status, CampaignStatus::Completed);
    assert_eq!(campaign.progress.sent, 1);
    Ok(())
}

/// A store where another process always wins: right before each compare-and-set it cancels the
/// campaign.
#[derive(Default)]
struct Racing {
    inner: InMemoryCampaignStore,
}

#[package_toolkit_for_rust_laravel::async_trait]
impl campaigns_for_rust_laravel::CampaignStore for Racing {
    async fn find(
        &self,
        uuid: &str,
    ) -> campaigns_for_rust_laravel::Result<Option<campaigns_for_rust_laravel::Campaign>> {
        self.inner.find(uuid).await
    }
    async fn all(
        &self,
        offset: usize,
        limit: usize,
    ) -> campaigns_for_rust_laravel::Result<Vec<campaigns_for_rust_laravel::Campaign>> {
        self.inner.all(offset, limit).await
    }
    async fn insert(
        &self,
        campaign: &campaigns_for_rust_laravel::Campaign,
    ) -> campaigns_for_rust_laravel::Result<bool> {
        self.inner.insert(campaign).await
    }
    async fn save(&self, campaign: &campaigns_for_rust_laravel::Campaign) -> campaigns_for_rust_laravel::Result<()> {
        self.inner.save(campaign).await
    }
    async fn save_if_status(
        &self,
        campaign: &campaigns_for_rust_laravel::Campaign,
        expected: CampaignStatus,
    ) -> campaigns_for_rust_laravel::Result<bool> {
        if expected == CampaignStatus::Pending
            && let Some(mut stored) = self.inner.find(&campaign.uuid).await?
        {
            stored.progress.status = CampaignStatus::Canceled;
            self.inner.save(&stored).await?;
        }
        self.inner.save_if_status(campaign, expected).await
    }
    async fn save_recipients(
        &self,
        uuid: &str,
        recipients: &[campaigns_for_rust_laravel::CampaignRecipient],
    ) -> campaigns_for_rust_laravel::Result<()> {
        self.inner.save_recipients(uuid, recipients).await
    }
    async fn recipients(
        &self,
        uuid: &str,
        offset: usize,
        limit: Option<usize>,
    ) -> campaigns_for_rust_laravel::Result<Vec<campaigns_for_rust_laravel::CampaignRecipient>> {
        self.inner.recipients(uuid, offset, limit).await
    }
    async fn find_recipient(
        &self,
        uuid: &str,
        recipient: &str,
    ) -> campaigns_for_rust_laravel::Result<Option<campaigns_for_rust_laravel::CampaignRecipient>> {
        self.inner.find_recipient(uuid, recipient).await
    }
    async fn count_recipients(
        &self,
        uuid: &str,
    ) -> campaigns_for_rust_laravel::Result<campaigns_for_rust_laravel::RecipientCounts> {
        self.inner.count_recipients(uuid).await
    }
}

fn racing() -> Application {
    common::configure_with(CampaignsServiceProvider::new().store(Racing::default())).create()
}

#[laravel::test(app = racing)]
async fn a_transition_another_process_won_is_dropped(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let events = laravel::event::fake();
    let api = campaigns().await?;
    let first = api.create("One", "Body").to("a@example.com").prepare().await?;
    assert!(matches!(
        api.start(&first.uuid).await,
        Err(CampaignsError::CannotMove {
            status: CampaignStatus::Canceled,
            from: CampaignStatus::Pending,
            to: CampaignStatus::Processing,
            ..
        })
    ));
    events.assert_not_dispatched::<campaigns_for_rust_laravel::events::CampaignStarted>();

    let second = api.create("Two", "Body").to("b@example.com").prepare().await?;
    let cancelled = api.cancel(&second.uuid).await?;
    assert_eq!(cancelled.progress.status, CampaignStatus::Canceled);
    events.assert_not_dispatched::<campaigns_for_rust_laravel::events::CampaignCancelled>();
    Ok(())
}
