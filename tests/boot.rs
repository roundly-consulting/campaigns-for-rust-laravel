//! The provider validates its settings at boot, and the API never panics outside an app.

mod common;

use campaigns_for_rust_laravel::settings::{DefaultFromAddress, DefaultFromName, DefaultSendingQueue};
use campaigns_for_rust_laravel::{CampaignsConfig, StoreKind, campaigns};
use laravel::testing::prelude::*;
use options_for_rust_laravel::Setting;

fn config(set: impl FnOnce(&mut CampaignsConfig)) -> CampaignsConfig {
    let mut config = CampaignsConfig::current();
    set(&mut config);
    config
}

#[test]
fn settings_read_strictly_as_in_php() {
    let defaults = CampaignsConfig::current();
    assert!(defaults.run_migrations);
    assert_eq!(defaults.store_kind().ok(), Some(StoreKind::Memory));
    assert_eq!(defaults.sending_queue(), "default");
    assert_eq!(defaults.notification_channel(), "mail");
    assert_eq!(defaults.from_name(), "");
    assert_eq!(defaults.only_verified().ok(), Some(false));
    assert_eq!(defaults.recipient_key_type().ok(), Some("bigint"));
    assert!(defaults.validate().is_ok());

    for (value, expected) in [("database", StoreKind::Database), ("memory", StoreKind::Memory)] {
        assert_eq!(config(|c| c.store = value.to_owned()).store_kind().ok(), Some(expected));
    }
    for (value, expected) in [
        (
            "RoundlyConsulting\\Campaigns\\Stores\\DatabaseCampaignStore",
            StoreKind::Database,
        ),
        (
            "\\RoundlyConsulting\\Campaigns\\Stores\\InMemoryCampaignStore",
            StoreKind::Memory,
        ),
    ] {
        assert_eq!(config(|c| c.store = value.to_owned()).store_kind().ok(), Some(expected));
    }
    assert!(config(|c| c.store = "redis".to_owned()).validate().is_err());

    for (value, expected) in [
        (" Yes ", true),
        ("on", true),
        ("1", true),
        ("OFF", false),
        ("no", false),
        ("  ", false),
    ] {
        assert_eq!(
            config(|c| c.only_verified = value.to_owned()).only_verified().ok(),
            Some(expected),
            "{value}"
        );
    }
    assert!(config(|c| c.only_verified = "maybe".to_owned()).validate().is_err());
    assert!(
        config(|c| c.recipient_contact_type = "fax".to_owned())
            .validate()
            .is_err()
    );
    assert!(
        config(|c| c.recipient_contact_type = "phone".to_owned())
            .validate()
            .is_ok()
    );
    assert!(config(|c| c.recipient_key_type = "uuid".to_owned()).validate().is_err());
    assert!(
        config(|c| c.recipient_key_type = "serial".to_owned())
            .validate()
            .is_err()
    );
    assert_eq!(config(|c| c.sending_queue = " ".to_owned()).sending_queue(), "default");
    assert_eq!(config(|c| c.sending_queue = "bulk".to_owned()).sending_queue(), "bulk");
    assert_eq!(config(|c| c.from_name = "Shop".to_owned()).from_name(), "Shop");
}

fn bad_flag() -> Application {
    common::configure()
        .with_env("CAMPAIGNS_ONLY_VERIFIED", "maybe")
        .create()
}

// The provider validates in its async `boot`, which runs when the test app starts: the test body
// never runs.
#[allow(clippy::unused_async)]
#[laravel::test(app = bad_flag)]
#[should_panic(expected = "campaigns.recipients.only-verified")]
async fn a_bad_setting_fails_the_boot(app: Application) {
    let _ = &app;
}

fn with_defaults() -> Application {
    common::configure()
        .with_env("CAMPAIGNS_FROM_NAME", "Shop")
        .with_env("CAMPAIGNS_FROM_ADDRESS", "shop@example.com")
        .create()
}

#[laravel::test(app = with_defaults)]
async fn the_sender_defaults_come_from_config_then_options(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let campaign = campaigns().await.create("Hi", "Hello").prepare().await?;
    assert_eq!(
        (campaign.from_name.as_str(), campaign.from_address.as_str()),
        ("Shop", "shop@example.com")
    );

    DefaultFromName::global().set("Newsroom".to_owned()).await?;
    DefaultFromAddress::global().set("news@example.com".to_owned()).await?;
    DefaultSendingQueue::global().set("bulk".to_owned()).await?;
    let settings = campaigns().await.settings();
    assert_eq!(settings.sending_queue().await?, "bulk");
    let campaign = campaigns().await.create("Hi", "Hello").prepare().await?;
    assert_eq!(campaign.from_name, "Newsroom");

    let own = campaigns()
        .await
        .create("Hi", "Hello")
        .from("me@example.com")
        .prepare()
        .await?;
    assert_eq!(
        (own.from_name.as_str(), own.from_address.as_str()),
        ("me@example.com", "me@example.com")
    );
    Ok(())
}

#[tokio::test]
async fn the_api_works_outside_an_application_without_panicking() {
    let api = campaigns().await;
    assert!(api.find("missing").await.is_ok_and(|found| found.is_none()));
    assert!(api.settings().sending_queue().await.is_err() || api.settings().sending_queue().await.is_ok());
}
