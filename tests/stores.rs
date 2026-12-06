//! One contract suite, run against both shipped stores.

mod common;

use std::sync::Arc;

use campaigns_for_rust_laravel::store::{CampaignStore, DatabaseCampaignStore, InMemoryCampaignStore, RecipientCounts};
use campaigns_for_rust_laravel::{Campaign, CampaignRecipient, CampaignStatus, CampaignsError, ModelRef};
use laravel::testing::prelude::*;
use serde_json::json;

const ONE: &str = "851d62ce-9d90-475b-89f8-b14f56050dd8";
const TWO: &str = "fc6aa8c0-79fa-420f-92a3-405167140616";

fn recipient(index: u32) -> CampaignRecipient {
    CampaignRecipient::new(
        format!("00000000-0000-4000-8000-{index:012}"),
        format!("R{index}"),
        Some(format!("r{index}@example.com")),
        None,
    )
    .unwrap_or_else(|error| panic!("{error}"))
}

async fn contract(store: Arc<dyn CampaignStore>) -> laravel::Result<()> {
    assert!(store.find(ONE).await?.is_none());
    let campaign = Campaign::new(ONE, "Subject", "Body", "Shop", "shop@example.com");
    assert!(store.insert(&campaign).await?);
    assert!(!store.insert(&campaign).await?, "a taken uuid is refused");
    assert_eq!(store.find(ONE).await?, Some(campaign.clone()));

    // Compare-and-set on the stored status.
    let mut pending = campaign.clone();
    pending.progress.status = CampaignStatus::Pending;
    assert!(!store.save_if_status(&pending, CampaignStatus::Processing).await?);
    assert!(store.save_if_status(&pending, CampaignStatus::Created).await?);
    assert!(!store.save_if_status(&pending, CampaignStatus::Created).await?);
    let missing = Campaign::new(TWO, "x", "x", "", "");
    assert!(!store.save_if_status(&missing, CampaignStatus::Created).await?);
    assert_eq!(
        store.find(ONE).await?.map(|stored| stored.progress.status),
        Some(CampaignStatus::Pending)
    );

    // save() inserts or updates.
    let mut second = Campaign::new(TWO, "Second", "Body", "", "");
    second.started_at = Some("2026-01-02T03:04:05Z".parse().unwrap_or_else(|error| panic!("{error}")));
    second.batch = Some("0199f3c2-5b8d-7f3e-9a16-2d4b8e0c7f53".to_owned());
    store.save(&second).await?;
    second.subject = "Renamed".to_owned();
    store.save(&second).await?;
    assert_eq!(store.find(TWO).await?, Some(second.clone()));
    let all = store.all(0, 10).await?;
    assert_eq!(
        all.iter().map(|campaign| campaign.uuid.as_str()).collect::<Vec<_>>(),
        [ONE, TWO]
    );
    assert_eq!(store.all(1, 1).await?.len(), 1);
    assert_eq!(store.all(2, 10).await?.len(), 0);

    // Recipients are keyed by (campaign, uuid).
    let mut model = CampaignRecipient::new(
        "00000000-0000-4000-8000-000000000099",
        "Model",
        None,
        Some(ModelRef::new("user", 7)),
    )?
    .with_meta(
        json!({"locale": "sk", "tier": 2})
            .as_object()
            .cloned()
            .unwrap_or_default(),
    );
    model.campaign_uuid = Some(ONE.to_owned());
    let list: Vec<_> = (1..=3).map(recipient).chain([model.clone()]).collect();
    store.save_recipients(ONE, &list).await?;
    store.save_recipients(TWO, &[recipient(1)]).await?;
    let stored = store.recipients(ONE, 0, None).await?;
    assert_eq!(stored.len(), 4);
    assert!(stored.iter().all(|recipient| recipient.belongs_to(ONE)));
    assert_eq!(stored[3], model);
    assert_eq!(store.recipients(ONE, 1, Some(2)).await?.len(), 2);
    assert_eq!(store.recipients(ONE, 3, None).await?.len(), 1);
    assert_eq!(store.recipients(TWO, 0, None).await?.len(), 1);
    assert!(store.find_recipient(TWO, &model.uuid).await?.is_none());
    assert_eq!(store.find_recipient(ONE, &model.uuid).await?, Some(model));

    let mut done = stored[0].clone();
    done.has_been_processed = true;
    let mut failed = stored[1].clone();
    failed.error_occured = true;
    failed.error_message = Some("Mailbox full".to_owned());
    store.save_recipients(ONE, &[done, failed]).await?;
    assert_eq!(
        store.count_recipients(ONE).await?,
        RecipientCounts {
            total: 4,
            processed: 1,
            failed: 1
        }
    );
    assert_eq!(store.count_recipients(TWO).await?.total, 1);
    assert_eq!(store.count_recipients("nobody").await?, RecipientCounts::default());

    // Anything that is not a UUID reads as nothing.
    assert!(store.find("not-a-uuid").await?.is_none());
    assert_eq!(store.recipients("not-a-uuid", 0, None).await?.len(), 0);
    assert!(store.find_recipient(ONE, "not-a-uuid").await?.is_none());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_memory_store_keeps_the_contract(app: Application) -> laravel::Result<()> {
    let _ = &app;
    contract(Arc::new(InMemoryCampaignStore::default())).await
}

#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))] // an integer-keyed `User`
#[laravel::test(app = common::create_database)]
async fn the_database_store_keeps_the_contract(app: Application) -> laravel::Result<()> {
    let _ = &app;
    contract(Arc::new(DatabaseCampaignStore)).await
}

#[laravel::test(app = common::create_database)]
async fn the_database_store_refuses_a_non_uuid_write(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let store = DatabaseCampaignStore;
    let campaign = Campaign::new("not-a-uuid", "x", "x", "", "");
    assert!(matches!(
        store.insert(&campaign).await,
        Err(CampaignsError::NotAUuid { .. })
    ));
    assert!(matches!(
        store.save(&campaign).await,
        Err(CampaignsError::NotAUuid { .. })
    ));
    assert!(!store.save_if_status(&campaign, CampaignStatus::Created).await?);
    let bad = CampaignRecipient::new("bad", "x", Some("x@example.com".to_owned()), None)?;
    assert!(matches!(
        store.save_recipients(ONE, &[bad]).await,
        Err(CampaignsError::NotAUuid { .. })
    ));
    let unsupported = CampaignRecipient::new(
        "00000000-0000-4000-8000-000000000001",
        "x",
        None,
        Some(ModelRef::new("member", "01JD8Z6X3M9V2Q4R5S6T7U8V9W")),
    )?;
    assert!(matches!(
        store.save_recipients(ONE, &[unsupported]).await,
        Err(CampaignsError::UnsupportedKey { .. })
    ));
    Ok(())
}

#[laravel::test(app = common::create_database)]
async fn a_trashed_campaign_keeps_its_uuid_taken(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let store = DatabaseCampaignStore;
    let campaign = Campaign::new(ONE, "x", "x", "", "");
    assert!(store.insert(&campaign).await?);
    let record = campaigns_for_rust_laravel::models::CampaignRecord::not_trashed()
        .first()
        .await?;
    let Some(mut record) = record else { panic!("no record") };
    laravel::model::update!(record {
        deleted_at: Some(laravel::now().timestamp())
    })
    .await?;
    assert!(store.find(ONE).await?.is_none());
    assert!(!store.insert(&campaign).await?);
    assert_eq!(
        campaigns_for_rust_laravel::models::CampaignRecord::only_trashed()
            .count()
            .await?,
        1
    );
    Ok(())
}
