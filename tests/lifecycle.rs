//! Prepare → start → deliveries → finish, on the in-memory and the database store.

#![cfg_attr(any(feature = "uuid-keys", feature = "ulid-keys"), allow(unused_imports))]

mod common;

use campaigns_for_rust_laravel::events::{
    CampaignCancelled, CampaignCompleted, CampaignFailed, CampaignPrepared, CampaignStarted, RecipientFailed,
    RecipientProcessed,
};
use campaigns_for_rust_laravel::{CampaignRecipient, CampaignStatus, CampaignsError, ModelRef, campaigns};
use laravel::event;
use laravel::mail::{self, Message};
use laravel::testing::prelude::*;

async fn dispatch_to_two() -> laravel::Result<campaigns_for_rust_laravel::Campaign> {
    Ok(campaigns()
        .await?
        .create("Spring sale", "<p>Sale</p>")
        .from_named("news@shop.test", "Shop")
        .to("ann@example.com")
        .to("bob@example.com")
        .dispatch()
        .await?)
}

async fn sends_and_completes() -> laravel::Result<()> {
    let mail = mail::fake();
    let campaign = dispatch_to_two().await?;
    assert_eq!(campaign.progress.status, CampaignStatus::Completed);
    assert_eq!(campaign.progress.sent, 2);
    assert_eq!(campaign.progress.total, 2);
    assert_eq!(campaign.progress.pending, 0);
    assert!(campaign.started_at.is_some() && campaign.ended_at.is_some());
    assert!(campaign.batch.is_some());
    mail.assert_sent_times::<Message>(2);
    mail.assert_sent_where::<Message>(|sent| {
        sent.has_to("ann@example.com")
            && sent.subject() == "Spring sale"
            && sent.html().is_some_and(|html| html.contains("Sale"))
    });

    let stored = campaigns().await?.find_or_fail(&campaign.uuid).await?;
    assert_eq!(stored.progress.status, CampaignStatus::Completed);
    assert_eq!(stored.batch, campaign.batch);
    let recipients = campaigns().await?.recipients(&campaign.uuid, 0, None).await?;
    assert!(recipients.iter().all(|recipient| recipient.has_been_processed));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_memory_store_tracks_only_its_own_context(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mail = mail::fake();
    let events = event::fake();
    // Every job (a sync one too) and the batch's `finally` run in contexts of their own, each
    // with its own in-memory store: the deliveries happen and the campaign completes there, while
    // this context's copy stays Processing. Progress across contexts needs the database store.
    let campaign = dispatch_to_two().await?;
    mail.assert_sent_times::<Message>(2);
    events.assert_dispatched_times::<RecipientProcessed>(2);
    events.assert_dispatched_times::<CampaignCompleted>(1);
    assert_eq!(campaign.progress.status, CampaignStatus::Processing);
    assert_eq!((campaign.progress.total, campaign.progress.sent), (2, 0));
    assert!(campaign.batch.is_some());
    Ok(())
}

#[laravel::test(app = common::create_database)]
async fn a_campaign_sends_and_completes_in_the_database(app: Application) -> laravel::Result<()> {
    let _ = &app;
    sends_and_completes().await
}

#[laravel::test(app = common::create_database)]
async fn every_transition_fires_its_event(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _mail = mail::fake();
    let events = event::fake();
    let campaign = dispatch_to_two().await?;
    events.assert_dispatched_times::<CampaignPrepared>(1);
    events.assert_dispatched_times::<CampaignStarted>(1);
    events.assert_dispatched_times::<CampaignCompleted>(1);
    events.assert_dispatched_times::<RecipientProcessed>(2);
    events.assert_not_dispatched::<RecipientFailed>();
    events.assert_dispatched_where::<CampaignCompleted>(|event| event.campaign.uuid == campaign.uuid);
    Ok(())
}

#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))] // an integer-keyed `User`
#[laravel::test(app = common::create_database)]
async fn a_campaign_where_every_delivery_failed_ends_failed(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _mail = mail::fake();
    let events = event::fake();
    let user = common::user("Ann").await;
    let recipient = CampaignRecipient::for_model(&user, "Ann", None)?;
    let campaign = campaigns()
        .await?
        .create("Hi", "Hello")
        .to_recipient(recipient.clone())
        .dispatch()
        .await?;
    assert_eq!(campaign.progress.status, CampaignStatus::Failed);
    assert_eq!(campaign.progress.failed, 1);
    assert_eq!(campaign.progress.sent, 0);
    events.assert_dispatched::<CampaignFailed>();
    let stored = campaigns().await?.recipient(&campaign.uuid, &recipient.uuid).await?;
    assert!(stored.error_occured);
    assert_eq!(
        stored.error_message.as_deref(),
        Some(
            CampaignsError::RecipientHasNoAddress {
                recipient: recipient.uuid.clone()
            }
            .to_string()
            .as_str()
        )
    );
    assert_eq!(stored.recipient, Some(ModelRef::new("user", user.id)));
    Ok(())
}

// As in PHP: `forModel()` takes a trashed model, and the mail job delivers to its address.
#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))] // an integer-keyed `User`
#[laravel::test(app = common::create_database)]
async fn a_trashed_model_recipient_with_an_address_is_delivered(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _mail = mail::fake();
    let user = common::trash(common::user("Ann").await).await;
    let campaign = campaigns()
        .await?
        .create("Hi", "Hello")
        .to_recipient(CampaignRecipient::for_model(
            &user,
            "Ann",
            Some("ann@example.com".to_owned()),
        )?)
        .dispatch()
        .await?;
    assert_eq!(campaign.progress.status, CampaignStatus::Completed);
    assert_eq!((campaign.progress.sent, campaign.progress.failed), (1, 0));
    Ok(())
}

#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))] // an integer-keyed `User`
#[laravel::test(app = common::create_database)]
async fn a_mixed_campaign_completes_and_counts_both(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _mail = mail::fake();
    let user = common::user("Ann").await;
    let campaign = campaigns()
        .await?
        .create("Hi", "Hello")
        .to("bob@example.com")
        .to_recipient(CampaignRecipient::for_model(&user, "Ann", None)?)
        .dispatch()
        .await?;
    assert_eq!(campaign.progress.status, CampaignStatus::Completed);
    assert_eq!((campaign.progress.sent, campaign.progress.failed), (1, 1));
    assert!((campaign.progress.percentage() - 50.0).abs() < f64::EPSILON);
    Ok(())
}

#[laravel::test(app = common::create_database)]
async fn nobody_to_send_to_completes_at_once(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let campaign = campaigns().await?.create("Hi", "Hello").dispatch().await?;
    assert_eq!(campaign.progress.status, CampaignStatus::Completed);
    assert_eq!(campaign.progress.total, 0);
    assert!(campaign.batch.is_none());
    Ok(())
}

#[laravel::test(app = common::create_database)]
async fn preparing_resets_the_campaign_and_refuses_a_taken_uuid(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = campaigns().await?;
    let campaign = api
        .create("Hi", "Hello")
        .uuid("3b0f8a52-6c1e-4f7a-9d2b-8e5c4a1f0d73")
        .to("ann@example.com")
        .prepare()
        .await?;
    assert_eq!(campaign.progress.status, CampaignStatus::Pending);
    assert_eq!(campaign.progress.total, 1);
    assert!(campaign.batch.is_none());

    let again = api
        .create("Other", "Body")
        .uuid("3b0f8a52-6c1e-4f7a-9d2b-8e5c4a1f0d73")
        .prepare()
        .await;
    assert!(matches!(again, Err(CampaignsError::CampaignAlreadyExists { .. })));
    assert_eq!(api.find_or_fail(&campaign.uuid).await?.subject, "Hi");
    Ok(())
}

#[laravel::test(app = common::create_database)]
async fn only_a_pending_campaign_starts(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _mail = mail::fake();
    let campaign = dispatch_to_two().await?;
    let again = campaigns().await?.start(&campaign.uuid).await;
    assert!(matches!(
        again,
        Err(CampaignsError::CannotStart {
            status: CampaignStatus::Completed,
            ..
        })
    ));
    assert!(matches!(
        campaigns().await?.start("3b0f8a52-6c1e-4f7a-9d2b-8e5c4a1f0d73").await,
        Err(CampaignsError::CampaignNotFound { .. })
    ));
    Ok(())
}

#[laravel::test(app = common::create_database)]
async fn cancelling_ends_a_live_campaign_and_leaves_a_finished_one(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let _mail = mail::fake();
    let events = event::fake();
    let api = campaigns().await?;
    let pending = api.create("Hi", "Hello").to("ann@example.com").prepare().await?;
    let cancelled = api.cancel(&pending.uuid).await?;
    assert_eq!(cancelled.progress.status, CampaignStatus::Canceled);
    assert!(cancelled.ended_at.is_some());
    events.assert_dispatched_times::<CampaignCancelled>(1);

    let again = api.cancel(&pending.uuid).await?;
    assert_eq!(again.progress.status, CampaignStatus::Canceled);
    events.assert_dispatched_times::<CampaignCancelled>(1);
    assert!(matches!(
        api.start(&pending.uuid).await,
        Err(CampaignsError::CannotStart { .. })
    ));

    let done = dispatch_to_two().await?;
    assert_eq!(api.cancel(&done.uuid).await?.progress.status, CampaignStatus::Completed);
    assert!(matches!(
        api.cancel("missing-uuid").await,
        Err(CampaignsError::CampaignNotFound { .. })
    ));
    Ok(())
}

#[laravel::test(app = common::create_database)]
async fn handles_read_and_record(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = campaigns().await?;
    let campaign = api
        .create("Hi", "Hello")
        .to_all(["a@example.com", "b@example.com", "c@example.com"])
        .prepare()
        .await?;
    let handle = api.campaign(&campaign.uuid).await?;
    assert_eq!(handle.uuid(), campaign.uuid);
    assert!(handle.batch().await?.is_none());
    let recipients = handle.recipients(0, None).await?;
    assert_eq!(recipients.len(), 3);
    assert_eq!(handle.recipients(1, Some(1)).await?[0].uuid, recipients[1].uuid);
    assert_eq!(handle.recipients(2, None).await?.len(), 1);

    handle.mark_processed(recipients[0].clone()).await?;
    handle.mark_failed(recipients[1].clone(), "Mailbox full").await?;
    let progress = handle.progress().await?;
    assert_eq!(
        (progress.sent, progress.failed, progress.pending, progress.total),
        (1, 1, 1, 3)
    );
    assert!((progress.percentage() - 33.33).abs() < f64::EPSILON);
    assert_eq!(
        handle.recipient(&recipients[1].uuid).await?.error_message.as_deref(),
        Some("Mailbox full")
    );

    let other = api.create("Other", "Body").to("z@example.com").prepare().await?;
    let stranger = api.recipients(&other.uuid, 0, None).await?.remove(0);
    assert!(matches!(
        handle.mark_processed(stranger.clone()).await,
        Err(CampaignsError::RecipientNotFound { .. })
    ));
    assert!(matches!(
        api.mark_recipient_failed(&campaign, stranger.clone(), "x").await,
        Err(CampaignsError::RecipientNotFound { .. })
    ));
    assert!(matches!(
        handle.recipient(&stranger.uuid).await,
        Err(CampaignsError::RecipientNotFound { .. })
    ));
    assert!(matches!(
        api.campaign("missing").await,
        Err(CampaignsError::CampaignNotFound { .. })
    ));
    assert!(api.find("missing").await?.is_none());

    let listed = api.all(0, 10).await?;
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].progress.sent, 1);
    Ok(())
}

#[laravel::test(app = common::create_database)]
async fn a_recipient_of_another_campaign_is_copied_never_moved(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let api = campaigns().await?;
    let first = api.create("One", "Body").to("ann@example.com").prepare().await?;
    let original = api.recipients(&first.uuid, 0, None).await?.remove(0);
    let second = api
        .create("Two", "Body")
        .to_recipient(original.clone())
        .prepare()
        .await?;
    let copy = api.recipients(&second.uuid, 0, None).await?.remove(0);
    assert_ne!(copy.uuid, original.uuid);
    assert_eq!(copy.reachable_at, original.reachable_at);
    assert_eq!(api.recipients(&first.uuid, 0, None).await?, vec![original]);
    Ok(())
}
