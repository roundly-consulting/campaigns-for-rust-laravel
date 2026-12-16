//! claude.ai chat review fixes: a batch that fails to dispatch leaves the campaign startable,
//! and the fake finishes an empty campaign and matches uuids in any case.

mod common;

use campaigns_for_rust_laravel::events::CampaignCompleted;
use campaigns_for_rust_laravel::{CampaignStatus, RecipientMatch, campaigns};
use laravel::event;
use laravel::testing::prelude::*;

/// A shared database, not a per-test transaction: MySQL commits the test's `ALTER TABLE` at once,
/// which ends a wrapping transaction (and its savepoints).
fn database_queue() -> Application {
    common::configure_shared("batch_dispatch")
        .with_env("QUEUE_CONNECTION", "database")
        .create()
}

async fn hide_the_jobs_table(hidden: bool) -> laravel::Result<()> {
    if hidden {
        laravel::db::query!("ALTER TABLE jobs RENAME TO jobs_gone")
            .statement()
            .await?;
    } else {
        laravel::db::query!("ALTER TABLE jobs_gone RENAME TO jobs")
            .statement()
            .await?;
    }
    Ok(())
}

#[laravel::test(app = database_queue)]
async fn a_batch_that_fails_to_dispatch_leaves_the_campaign_pending(app: Application) -> laravel::Result<()> {
    app.command("migrate:fresh --force").await.assert_successful();
    let events = event::fake();
    let campaign = campaigns()
        .await?
        .create("Sale", "Body")
        .to_all(["a@example.com", "b@example.com"])
        .prepare()
        .await?;
    hide_the_jobs_table(true).await?;
    assert!(campaigns().await?.start(&campaign.uuid).await.is_err());
    let stored = campaigns().await?.find_or_fail(&campaign.uuid).await?;
    assert_eq!(stored.progress.status, CampaignStatus::Pending);
    assert!(stored.ended_at.is_none());
    events.assert_not_dispatched::<CampaignCompleted>();
    hide_the_jobs_table(false).await?;
    let started = campaigns().await?.start(&campaign.uuid).await?;
    assert_eq!(started.progress.status, CampaignStatus::Processing);
    Ok(())
}

const UPPER: &str = "3B0F8A52-6C1E-4F7A-9D2B-8E5C4A1F0D73";

#[laravel::test(app = common::create)]
async fn the_fake_completes_a_campaign_with_nobody_to_send_to(app: Application) -> laravel::Result<()> {
    let fake = common::faked(&app);
    let campaign = campaigns().await?.create("S", "B").dispatch().await?;
    assert_eq!(campaign.progress.status, CampaignStatus::Completed);
    assert!(campaign.ended_at.is_some());
    fake.assert_started(Some(&campaign.uuid));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_fake_matches_uuids_in_any_case(app: Application) -> laravel::Result<()> {
    let fake = common::faked(&app);
    let campaign = campaigns()
        .await?
        .create("S", "B")
        .uuid(UPPER)
        .to("a@x.test")
        .dispatch()
        .await?;
    fake.assert_started(Some(UPPER));
    campaigns().await?.cancel(UPPER).await?;
    fake.assert_cancelled(Some(UPPER));
    let recipient = campaigns().await?.recipients(&campaign.uuid, 0, None).await?.remove(0);
    let upper = recipient.uuid.to_uppercase();
    campaigns().await?.of(&campaign).mark_processed(recipient).await?;
    fake.assert_recipient_processed(Some(RecipientMatch::Uuid(upper)));
    Ok(())
}
