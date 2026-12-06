//! The README's usage example, run as written.

mod common;

use campaigns_for_rust_laravel::{CampaignStatus, campaigns};
use laravel::mail::{self, Message};
use laravel::testing::prelude::*;

#[laravel::test(app = common::create_database)]
async fn the_readme_example_works(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mail = mail::fake();
    let ann = common::user("Ann").await;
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
