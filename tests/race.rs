//! Concurrent starts and prepares: no recipient is ever queued twice, one prepare wins a uuid.

mod common;

use campaigns_for_rust_laravel::{CampaignStatus, CampaignsError, campaigns};
use laravel::mail::{self, Message};
use laravel::testing::prelude::*;

const UUID: &str = "3b0f8a52-6c1e-4f7a-9d2b-8e5c4a1f0d73";

fn create_starts() -> Application {
    common::create_shared("starts")
}

fn create_prepares() -> Application {
    common::create_shared("prepares")
}

/// Retries while SQLite is too busy to take the write.
async fn retried<T, F: Future<Output = Result<T, CampaignsError>>>(
    attempt: impl Fn() -> F,
) -> Result<T, CampaignsError> {
    let mut attempts = 0;
    loop {
        attempts += 1;
        match attempt().await {
            Err(CampaignsError::Framework(_)) if attempts < 50 => tokio::task::yield_now().await,
            outcome => return outcome,
        }
    }
}

#[laravel::test(app = create_starts)]
async fn concurrent_starts_send_each_recipient_once(app: Application) -> laravel::Result<()> {
    app.command("migrate:fresh --force").await.assert_successful();
    let mail = mail::fake();
    let campaign = campaigns()
        .await?
        .create("Sale", "Body")
        .uuid(UUID)
        .to_all(["a@example.com", "b@example.com", "c@example.com"])
        .prepare()
        .await?;

    let mut tasks = Vec::new();
    for _ in 0..6 {
        tasks.push(laravel::task::spawn(async {
            retried(|| async { campaigns().await?.start(UUID).await }).await
        }));
    }
    let (mut started, mut refused) = (0, 0);
    for task in tasks {
        match task.await? {
            Ok(_) => started += 1,
            Err(CampaignsError::CannotStart { .. } | CampaignsError::CannotMove { .. }) => refused += 1,
            Err(error) => return Err(error.into()),
        }
    }
    assert_eq!((started, refused), (1, 5));
    mail.assert_sent_times::<Message>(3);
    let stored = campaigns().await?.find_or_fail(&campaign.uuid).await?;
    assert_eq!(stored.progress.status, CampaignStatus::Completed);
    assert_eq!((stored.progress.sent, stored.progress.total), (3, 3));
    Ok(())
}

#[laravel::test(app = create_prepares)]
async fn concurrent_prepares_of_one_uuid_leave_one_campaign(app: Application) -> laravel::Result<()> {
    app.command("migrate:fresh --force").await.assert_successful();
    let mut tasks = Vec::new();
    for index in 0..6 {
        tasks.push(laravel::task::spawn(async move {
            retried(|| async {
                campaigns()
                    .await?
                    .create(format!("Take {index}"), "Body")
                    .uuid(UUID)
                    .to(format!("{index}@example.com"))
                    .prepare()
                    .await
            })
            .await
        }));
    }
    let (mut prepared, mut taken) = (0, 0);
    for task in tasks {
        match task.await? {
            Ok(_) => prepared += 1,
            Err(CampaignsError::CampaignAlreadyExists { .. }) => taken += 1,
            Err(error) => return Err(error.into()),
        }
    }
    assert_eq!((prepared, taken), (1, 5));
    assert_eq!(campaigns().await?.recipients(UUID, 0, None).await?.len(), 1);
    Ok(())
}
