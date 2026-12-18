//! The README's usage example, run as written.

mod common;

use campaigns_for_rust_laravel::{CampaignStatus, CampaignsServiceProvider, campaigns};
use laravel::mail::{self, Message};
use laravel::model::create;
use laravel::testing::prelude::*;

/// The README's host model, with the trait impls exactly as the README shows them.
// The README's import line is copied as written; `campaigns` is used in the test below.
#[allow(unused_imports)]
mod host {
    use laravel::model::model;

    #[model(morph = "user")]
    pub struct User {
        pub id: i64,
        #[default]
        pub name: String,
    }

    // README: Usage impls
    use campaigns_for_rust_laravel::{CampaignOwner, SoftDeletable, campaigns};
    use contacts_for_rust_laravel::HasContacts;

    impl HasContacts for User {}
    impl SoftDeletable for User {} // never soft-deleted; else DELETED_AT = Some("deleted_at")

    impl CampaignOwner for User {
        fn campaign_name(&self) -> Option<String> {
            Some(self.name.clone())
        }
    }
    // README: end
}

fn readme_app() -> Application {
    common::configure_with(CampaignsServiceProvider::new().owner::<host::User>())
        .with_env("CAMPAIGNS_STORE", "database")
        .create()
}

#[laravel::test(app = readme_app)]
async fn the_readme_example_works(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mail = mail::fake();
    let ann = create!(host::User { name: "Ann".to_owned() }).await?;
    contacts_for_rust_laravel::HasContacts::add_email(&ann, "ann@example.com", None, true).await?;

    // README: Usage
    let campaign = campaigns()
        .await?
        .create("Spring sale", "<p>Everything is 20% off this week.</p>")
        .from_named("news@shop.test", "Shop")
        .to("bob@example.com")
        .to_owner(&ann)
        .await?
        .dispatch()
        .await?;

    let progress = campaigns().await?.campaign(&campaign.uuid).await?.progress().await?;
    // progress.status == Completed, progress.sent == 2, progress.percentage() == 100.0
    // README: end

    assert_eq!(progress.status, CampaignStatus::Completed);
    assert_eq!(progress.sent, 2);
    assert!((progress.percentage() - 100.0).abs() < f64::EPSILON);
    mail.assert_sent_times::<Message>(2);
    mail.assert_sent_where::<Message>(|sent| sent.has_to("ann@example.com") && sent.subject() == "Spring sale");
    Ok(())
}

/// The README's install note: the enum helpers come through campaigns' own re-export, no extra crate.
#[test]
fn the_enum_helpers_need_no_extra_crate() {
    // README: Installation helpers
    use campaigns_for_rust_laravel::Helpers;
    // README: end
    assert_eq!(CampaignStatus::values().len(), 6);
    assert_eq!(CampaignStatus::try_from_name("Pending"), Some(CampaignStatus::Pending));
    assert_eq!(CampaignStatus::Canceled.label(), "Canceled");
}
