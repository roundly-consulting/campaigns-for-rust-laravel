//! `campaigns:list` and `campaigns:cancel` print what the PHP twin prints.

mod common;

use campaigns_for_rust_laravel::{Campaign, CampaignProgress, CampaignRecipient, CampaignStatus, campaigns};
use laravel::testing::prelude::*;
use serde_json::Value;

fn golden() -> Value {
    testing_for_rust_laravel::goldens::json(common::DIR, "contract/console.json")
}

/// The table's body rows, cell by cell, whatever the border characters.
fn rows(output: &str) -> Vec<Vec<String>> {
    output
        .lines()
        .map(|line| {
            line.split(['|', '│', '┃', '┆'])
                .map(str::trim)
                .filter(|cell| !cell.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .filter(|cells| cells.len() == 7 && cells[0].len() == 36)
        .collect()
}

fn strings(value: &Value) -> Vec<Vec<String>> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| {
            row.as_array()
                .into_iter()
                .flatten()
                .map(|cell| cell.as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .collect()
}

async fn seed() -> laravel::Result<()> {
    // Each command runs in its own context, so the rows live in the database store.
    let store = campaigns_for_rust_laravel::store::configured().await?;
    store
        .save(&Campaign::new(
            "851d62ce-9d90-475b-89f8-b14f56050dd8",
            "Unit",
            "Hello",
            "Unit Testing",
            "unit@testing.tld",
        ))
        .await?;
    let mut test = Campaign::new(
        "fc6aa8c0-79fa-420f-92a3-405167140616",
        "Test",
        "Hi",
        "Unit Testing",
        "unit@testing.tld",
    );
    test.progress = CampaignProgress::with_status(CampaignStatus::Processing);
    test.started_at = Some("2023-01-10T18:00:00Z".parse().unwrap_or_else(|error| panic!("{error}")));
    store.save(&test).await?;
    let recipients: Vec<CampaignRecipient> = (1..=33)
        .map(|index| {
            let mut recipient = CampaignRecipient::new(
                format!("00000000-0000-4000-8000-{index:012}"),
                format!("Recipient {index}"),
                Some(format!("r{index}@testing.tld")),
                None,
            )
            .unwrap_or_else(|error| panic!("{error}"));
            recipient.has_been_processed = index <= 10;
            recipient.error_occured = index > 10 && index <= 12;
            recipient
        })
        .collect();
    store.save_recipients(&test.uuid, &recipients).await?;
    let mut another = Campaign::new(
        "5fd217ef-6815-421c-9576-a0fd123f8d6d",
        "Another one!",
        "Heya",
        "Unit Testing",
        "unit@testing.tld",
    );
    another.progress = CampaignProgress {
        status: CampaignStatus::Completed,
        sent: 78,
        pending: 0,
        total: 80,
        failed: 2,
    };
    another.started_at = Some("2023-01-01T05:00:00Z".parse().unwrap_or_else(|error| panic!("{error}")));
    another.ended_at = Some("2023-01-01T05:01:00Z".parse().unwrap_or_else(|error| panic!("{error}")));
    store.save(&another).await?;
    Ok(())
}

#[laravel::test(app = common::create_database)]
async fn list_prints_the_php_rows(app: Application) -> laravel::Result<()> {
    seed().await?;
    let golden = golden();

    let list = app.command("campaigns:list").await;
    list.assert_successful();
    for header in golden["headers"].as_array().into_iter().flatten() {
        list.assert_output_contains(header.as_str().unwrap_or_default());
    }
    assert_eq!(rows(list.output()), strings(&golden["list"]), "{}", list.output());

    let page = app.command("campaigns:list --offset=1 --limit=1").await;
    assert_eq!(rows(page.output()), strings(&golden["page"]));
    Ok(())
}

#[laravel::test(app = common::create_database)]
async fn cancel_prints_the_php_messages(app: Application) -> laravel::Result<()> {
    seed().await?;
    let golden = golden();

    app.command("campaigns:cancel 5fd217ef-6815-421c-9576-a0fd123f8d6d")
        .await
        .assert_successful()
        .assert_error_output_contains(golden["already_ended"].as_str().unwrap_or_default());

    let _fake = common::faked(&app);
    let pending = campaigns()
        .await?
        .create("Unit", "Hello")
        .uuid("3b0f8a52-6c1e-4f7a-9d2b-8e5c4a1f0d73")
        .to("a@example.com")
        .prepare()
        .await?;
    app.command(&format!("campaigns:cancel {}", pending.uuid))
        .await
        .assert_successful()
        .assert_error_output_contains(golden["cancelled"].as_str().unwrap_or_default());
    app.command(&format!("campaigns:cancel {}", pending.uuid))
        .await
        .assert_successful()
        .assert_error_output_contains(golden["cancelled_again"].as_str().unwrap_or_default());

    let missing = app.command("campaigns:cancel missing-uuid").await;
    missing.assert_exit_code(u8::try_from(golden["missing"]["exit"].as_u64().unwrap_or(9)).unwrap_or(9));
    missing.assert_error_output_contains(golden["missing"]["output"].as_str().unwrap_or_default());
    Ok(())
}
