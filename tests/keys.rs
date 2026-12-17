//! The `uuid-keys` / `ulid-keys` builds: a model recipient keyed by UUID or ULID round-trips
//! through the database store, and a key in another spelling is refused.

#![cfg(any(feature = "uuid-keys", feature = "ulid-keys"))]

mod common;

use campaigns_for_rust_laravel::{CampaignRecipient, CampaignsError, ModelRef, RefKey, campaigns, recipient_key_type};
use laravel::testing::prelude::*;

/// A key of this build's type, as PHP stores it, and the same key upper-cased.
fn keys() -> (&'static str, String) {
    let key = if recipient_key_type() == "uuid" {
        "3b0f8a52-6c1e-4f7a-9d2b-8e5c4a1f0d73"
    } else {
        "01hx5zzkbkactav9wevgemmvrz"
    };
    (key, key.to_ascii_uppercase())
}

fn member(uuid: &str, key: &str) -> laravel::Result<CampaignRecipient> {
    Ok(CampaignRecipient::new(
        uuid,
        "Ann",
        Some("ann@example.com".to_owned()),
        Some(ModelRef::new("member", key.to_owned())),
    )?)
}

#[laravel::test(app = common::create_database)]
async fn a_keyed_model_recipient_round_trips(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (key, _) = keys();
    let campaign = campaigns()
        .await?
        .create("Hi", "Hello")
        .to_recipient(member("00000000-0000-4000-8000-000000000001", key)?)
        .prepare()
        .await?;
    let stored = campaigns().await?.recipients(&campaign.uuid, 0, None).await?;
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].recipient_id(), Some(&RefKey::String(key.to_owned())));
    assert!(stored[0].is_for_ref(&ModelRef::new("member", key.to_owned())));
    Ok(())
}

#[laravel::test(app = common::create_database)]
async fn a_key_in_another_spelling_is_refused_or_kept_as_php_keeps_it(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (key, upper) = keys();
    let result = campaigns()
        .await?
        .create("Hi", "Hello")
        .to_recipient(member("00000000-0000-4000-8000-000000000002", &upper)?)
        .prepare()
        .await;
    if recipient_key_type() == "uuid" {
        // Only the lower-case hyphenated form is a stored UUID key.
        assert!(
            matches!(result, Err(CampaignsError::UnsupportedKey { .. })),
            "{result:?}"
        );
    } else {
        // An all-upper ULID is the same key, stored in PHP's lower case.
        let campaign = result?;
        let stored = campaigns().await?.recipients(&campaign.uuid, 0, None).await?;
        assert_eq!(stored[0].recipient_id(), Some(&RefKey::String(key.to_owned())));
    }
    Ok(())
}

#[cfg(feature = "ulid-keys")]
#[laravel::test(app = common::create_database)]
async fn ulid_keys_are_stored_lower_case_as_php_stores_them(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (key, upper) = keys();
    campaigns()
        .await?
        .create("Hi", "Hello")
        .to_recipient(member("00000000-0000-4000-8000-000000000003", &upper)?)
        .prepare()
        .await?;
    let stored: Vec<String> = laravel::db::table("campaign_recipients")
        .select(["recipient_id"])
        .pluck("recipient_id")
        .await?;
    assert_eq!(stored, vec![key.to_owned()]);
    Ok(())
}

// One recipient never answers to many spellings: a mixed-case ULID is refused (laravel-rust 0.4's
// `Ulid` parser would read it).
#[cfg(feature = "ulid-keys")]
#[laravel::test(app = common::create_database)]
async fn a_mixed_case_ulid_key_is_refused(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let result = campaigns()
        .await?
        .create("Hi", "Hello")
        .to_recipient(member(
            "00000000-0000-4000-8000-000000000004",
            "01hx5zzkbkactav9wevgemmvrZ",
        )?)
        .prepare()
        .await;
    assert!(
        matches!(result, Err(CampaignsError::UnsupportedKey { .. })),
        "{result:?}"
    );
    Ok(())
}
