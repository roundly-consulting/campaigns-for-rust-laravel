//! The fake records what a test does and refuses what the manager refuses.

#![cfg_attr(any(feature = "uuid-keys", feature = "ulid-keys"), allow(unused_imports))]

mod common;

use campaigns_for_rust_laravel::{CampaignRecipient, CampaignStatus, CampaignsError, RecipientMatch, campaigns};
use laravel::testing::prelude::*;

#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))] // an integer-keyed `User`
#[laravel::test(app = common::create)]
async fn the_fake_records_and_asserts(app: Application) -> laravel::Result<()> {
    let fake = common::faked(&app);
    fake.assert_nothing_created();
    fake.assert_nothing_dispatched();
    fake.assert_nothing_started();
    fake.assert_nothing_cancelled();
    fake.assert_nothing_processed();
    fake.assert_nothing_failed();

    let user = common::user("Ann").await;
    let api = campaigns().await?;
    let prepared = api
        .create("Draft", "Body")
        .to("ann@example.com")
        .to_recipient(CampaignRecipient::for_model(&user, "Ann", None)?)
        .prepare()
        .await?;
    assert_eq!(prepared.progress.status, CampaignStatus::Pending);
    assert_eq!(prepared.progress.total, 2);
    fake.assert_created();
    fake.assert_created_where(|campaign, recipients| campaign.subject == "Draft" && recipients.len() == 2);
    fake.assert_nothing_dispatched();

    let sent = api.create("Sale", "Body").to("bob@example.com").dispatch().await?;
    assert_eq!(sent.progress.status, CampaignStatus::Processing);
    assert!(sent.started_at.is_some());
    fake.assert_dispatched();
    fake.assert_dispatched_where(|campaign, _| campaign.subject == "Sale");
    fake.assert_started(Some(&sent.uuid));
    fake.assert_started(None);
    assert!(matches!(
        api.start(&sent.uuid).await,
        Err(CampaignsError::CannotStart { .. })
    ));
    assert!(matches!(
        api.create("Again", "Body").uuid(&sent.uuid).prepare().await,
        Err(CampaignsError::CampaignAlreadyExists { .. })
    ));

    let handle = api.of(&prepared);
    let recipients = handle.recipients(0, None).await?;
    handle.mark_processed(recipients[0].clone()).await?;
    handle.mark_failed(recipients[1].clone(), "Bounced").await?;
    fake.assert_recipient_processed(None);
    fake.assert_recipient_processed(Some(RecipientMatch::from(&recipients[0])));
    fake.assert_recipient_processed(Some(RecipientMatch::from(recipients[0].uuid.as_str())));
    fake.assert_recipient_failed(None, None);
    fake.assert_recipient_failed(Some(RecipientMatch::model(&user)), Some("Bounced"));
    assert_eq!(handle.progress().await?.sent, 1);
    assert!(handle.batch().await?.is_none());
    assert_eq!(
        handle.recipient(&recipients[1].uuid).await?.error_message.as_deref(),
        Some("Bounced")
    );

    let stranger = CampaignRecipient::address("x", "x@example.com").for_campaign(&sent.uuid);
    assert!(matches!(
        api.mark_recipient_processed(&prepared, stranger.clone()).await,
        Err(CampaignsError::RecipientNotFound { .. })
    ));
    assert!(matches!(
        api.mark_recipient_failed(&prepared, stranger, "x").await,
        Err(CampaignsError::RecipientNotFound { .. })
    ));
    assert!(matches!(
        api.recipient(&prepared.uuid, "nope").await,
        Err(CampaignsError::RecipientNotFound { .. })
    ));

    let cancelled = api.cancel(&prepared.uuid).await?;
    assert_eq!(cancelled.progress.status, CampaignStatus::Canceled);
    fake.assert_cancelled(Some(&prepared.uuid));
    fake.assert_cancelled(None);
    assert_eq!(api.all(0, 10).await?.len(), 2);
    assert_eq!(fake.created().len(), 2);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_fake_assertions_fail_loudly(app: Application) -> laravel::Result<()> {
    let fake = common::faked(&app);
    let failures = [
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake.assert_created())),
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake.assert_created_where(|_, _| true))),
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake.assert_dispatched())),
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            fake.assert_dispatched_where(|_, _| true);
        })),
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake.assert_started(None))),
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake.assert_started(Some("x")))),
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake.assert_cancelled(None))),
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake.assert_cancelled(Some("x")))),
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake.assert_recipient_processed(None))),
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            fake.assert_recipient_processed(Some(RecipientMatch::from("x")));
        })),
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            fake.assert_recipient_failed(None, Some("x"));
        })),
    ];
    assert!(failures.iter().all(Result::is_err));

    let sent = campaigns()
        .await?
        .create("Sale", "Body")
        .to("a@example.com")
        .dispatch()
        .await?;
    let recipient = campaigns().await?.recipients(&sent.uuid, 0, None).await?.remove(0);
    campaigns().await?.of(&sent).mark_failed(recipient.clone(), "x").await?;
    campaigns().await?.cancel(&sent.uuid).await?;
    let more = [
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake.assert_nothing_created())),
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake.assert_nothing_dispatched())),
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake.assert_nothing_started())),
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake.assert_nothing_cancelled())),
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake.assert_nothing_failed())),
    ];
    assert!(more.iter().all(Result::is_err));
    campaigns().await?.of(&sent).mark_processed(recipient).await?;
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake.assert_nothing_processed())).is_err());
    Ok(())
}
