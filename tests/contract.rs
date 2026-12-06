//! The PHP twin's contract fixtures: schema, payloads, percentages, messages and console output.

#![cfg_attr(any(feature = "uuid-keys", feature = "ulid-keys"), allow(unused_imports))]

mod common;

use campaigns_for_rust_laravel::{
    Campaign, CampaignProgress, CampaignRecipient, CampaignStatus, CampaignsError, ModelRef, RefKey,
};
use enums_for_rust_laravel::Helpers as _;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

fn golden(name: &str) -> Value {
    testing_for_rust_laravel::goldens::json(common::DIR, &format!("contract/{name}"))
}

fn at(text: &str) -> laravel::time::Timestamp {
    text.parse().unwrap_or_else(|error| panic!("{text}: {error}"))
}

#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))] // the golden is the bigint schema
#[laravel::test(app = common::create)]
async fn the_schema_matches_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    // The golden is the PHP twin's SQLite schema; the PostgreSQL leg checks behaviour only.
    if laravel::db::default_connection()?.driver() != laravel::db::Driver::Sqlite {
        return Ok(());
    }
    testing_for_rust_laravel::schema::assert_matches_golden(
        common::DIR,
        "contract/schema.sqlite.json",
        &["campaigns", "campaign_recipients"],
    )
    .await
}

#[test]
fn percentages_round_as_in_php() {
    let cases = golden("percentages.json");
    let cases = cases.as_array().unwrap_or_else(|| panic!("no cases"));
    assert!(cases.len() > 800, "{} cases", cases.len());
    for case in cases {
        let progress = CampaignProgress {
            sent: case[0].as_u64().unwrap_or_default(),
            total: case[1].as_u64().unwrap_or_default(),
            ..CampaignProgress::default()
        };
        let expected = case[2].as_f64().unwrap_or(-1.0);
        assert!(
            (progress.percentage() - expected).abs() < f64::EPSILON,
            "{case}: {}",
            progress.percentage()
        );
        assert_eq!(
            format!("{}", progress.percentage()),
            case[3].as_str().unwrap_or_default(),
            "{case}"
        );
    }
}

#[test]
fn payloads_match_the_php_twin() {
    let payloads = golden("payloads.json");

    let mut campaign = Campaign::new(
        "851d62ce-9d90-475b-89f8-b14f56050dd8",
        "Spring sale",
        "<h1>Hi</h1>",
        "Shop",
        "shop@example.com",
    );
    campaign.progress = CampaignProgress {
        status: CampaignStatus::Completed,
        sent: 2,
        pending: 0,
        total: 3,
        failed: 1,
    };
    campaign.started_at = Some(at("2026-01-02T03:04:05Z"));
    campaign.ended_at = Some(at("2026-01-02T03:09:00Z"));
    campaign.batch = Some("0199f3c2-5b8d-7f3e-9a16-2d4b8e0c7f53".to_owned());
    assert_eq!(campaign.to_array(), payloads["campaign"]);

    let draft = Campaign::new("fc6aa8c0-79fa-420f-92a3-405167140616", "Draft", "", "", "");
    assert_eq!(draft.to_array(), payloads["created_campaign"]);

    let progress = [
        (0, 0, 0, CampaignStatus::Created),
        (1, 0, 3, CampaignStatus::Processing),
        (2, 0, 3, CampaignStatus::Processing),
        (10, 2, 33, CampaignStatus::Processing),
        (2, 0, 2, CampaignStatus::Completed),
        (0, 3, 3, CampaignStatus::Failed),
        (1, 9, 7, CampaignStatus::Canceled),
    ]
    .map(|(sent, failed, total, status)| {
        let mut progress = CampaignProgress {
            status,
            sent,
            pending: 0,
            total,
            failed,
        };
        progress.pending = progress.remaining();
        progress.to_array()
    });
    assert_eq!(Value::Array(progress.to_vec()), payloads["progress"]);

    let ann = CampaignRecipient::new(
        "00000000-0000-4000-8000-000000000001",
        "Ann",
        Some("ann@example.com".to_owned()),
        None,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let mut bob = CampaignRecipient::new(
        "00000000-0000-4000-8000-000000000002",
        "Bob",
        None,
        Some(ModelRef::new("user", 7)),
    )
    .unwrap_or_else(|error| panic!("{error}"))
    .with_meta(
        json!({"locale": "sk", "tier": 2})
            .as_object()
            .cloned()
            .unwrap_or_default(),
    );
    bob.has_been_processed = true;
    bob.campaign_uuid = Some("851d62ce-9d90-475b-89f8-b14f56050dd8".to_owned());
    let mut cyril = CampaignRecipient::new(
        "00000000-0000-4000-8000-000000000003",
        "Cyril",
        Some("cyril@example.com".to_owned()),
        Some(ModelRef::new(
            "member",
            RefKey::String("01JD8Z6X3M9V2Q4R5S6T7U8V9W".to_owned()),
        )),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    cyril.error_occured = true;
    cyril.error_message = Some("Mailbox full".to_owned());
    cyril.campaign_uuid = Some("851d62ce-9d90-475b-89f8-b14f56050dd8".to_owned());
    assert_eq!(
        json!([ann.to_array(), bob.to_array(), cyril.to_array()]),
        payloads["recipients"]
    );

    let statuses: Vec<Value> = CampaignStatus::ALL
        .iter()
        .map(|status| json!({"value": status.as_str(), "label": status.label(), "terminal": status.is_terminal()}))
        .collect();
    assert_eq!(Value::Array(statuses), payloads["statuses"]);
}

#[test]
fn messages_match_the_php_twin() {
    let messages = golden("messages.json");
    let uuid = "851d62ce-9d90-475b-89f8-b14f56050dd8";
    let recipient = "00000000-0000-4000-8000-000000000009";
    let cases = [
        (
            "campaign_not_found",
            CampaignsError::CampaignNotFound {
                uuid: "missing-uuid".to_owned(),
            },
        ),
        (
            "campaign_already_exists",
            CampaignsError::CampaignAlreadyExists { uuid: uuid.to_owned() },
        ),
        (
            "cannot_start",
            CampaignsError::CannotStart {
                uuid: uuid.to_owned(),
                status: CampaignStatus::Processing,
            },
        ),
        (
            "cannot_move",
            CampaignsError::CannotMove {
                uuid: uuid.to_owned(),
                status: CampaignStatus::Processing,
                from: CampaignStatus::Pending,
                to: CampaignStatus::Processing,
            },
        ),
        (
            "recipient_not_found",
            CampaignsError::RecipientNotFound {
                campaign: uuid.to_owned(),
                recipient: recipient.to_owned(),
            },
        ),
        (
            "recipient_has_no_address",
            CampaignsError::RecipientHasNoAddress {
                recipient: recipient.to_owned(),
            },
        ),
    ];
    for (key, error) in cases {
        let message = error.to_string();
        let php = messages[key].as_str().unwrap_or_default();
        // A message naming a PHP config key adds the Rust equivalent after PHP's text.
        if key == "recipient_has_no_address" {
            assert!(
                message.starts_with(php) && message.ends_with("recipient_job::<J>()."),
                "{message}"
            );
        } else {
            assert_eq!(message, php, "{key}");
        }
    }

    let half = CampaignRecipient::new(
        "x",
        "x",
        Some("x@example.com".to_owned()),
        Some(ModelRef::new("user", "")),
    );
    assert_eq!(
        half.err().map(|error| error.to_string()).as_deref(),
        messages["half_a_model"].as_str()
    );
    let none = CampaignRecipient::new("x", "x", None, None);
    assert_eq!(
        none.err().map(|error| error.to_string()).as_deref(),
        messages["no_address"].as_str()
    );
    // `not_a_recipient` and `invalid_recipient_input` are PHP runtime type checks: the Rust
    // builder's signatures accept only addresses, recipients, contacts and owners.
    assert!(messages["not_a_recipient"].is_string());
    assert!(messages["invalid_recipient_input"].is_string());
}

#[test]
fn payloads_carry_no_class_names() {
    let mut recipient = CampaignRecipient::new(
        "00000000-0000-4000-8000-000000000002",
        "Bob",
        None,
        Some(ModelRef::new("user", 7)),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    recipient.campaign_uuid = Some("851d62ce-9d90-475b-89f8-b14f56050dd8".to_owned());
    let mut campaign = Campaign::new(
        "851d62ce-9d90-475b-89f8-b14f56050dd8",
        "Sale",
        "Body",
        "Shop",
        "s@example.com",
    );
    campaign.progress.status = CampaignStatus::Processing;
    testing_for_rust_laravel::json::assert_no_class_names(&json!({
        "campaign": campaign.to_array(),
        "recipient": recipient.to_array(),
        "serialized": serde_json::to_value(&recipient).unwrap_or_default(),
    }));
}
