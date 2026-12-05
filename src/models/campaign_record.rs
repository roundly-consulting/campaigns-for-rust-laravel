//! The `campaigns` row.

use laravel::db::{Builder, Condition, col};
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::CampaignRecipientRecord;
use crate::status::CampaignStatus;

/// One campaign as the database store keeps it (the PHP `CampaignRecord`). Trashing sets
/// `deleted_at` and keeps the row (and its uuid) taken. Laravel Rust has no global scopes, so the
/// generated `query()` reads every row; start from [`CampaignRecord::not_trashed`] for live ones.
#[model(table = "campaigns", morph = "campaign")]
pub struct CampaignRecord {
    /// The key.
    pub id: i64,
    /// The campaign's uuid.
    pub uuid: Uuid,
    /// The subject.
    pub subject: String,
    /// The HTML content.
    pub content: String,
    /// The sender's name.
    pub from_name: String,
    /// The sender's address.
    pub from_address: String,
    /// The lifecycle status.
    #[default]
    pub status: CampaignStatus,
    /// Deliveries that got through, as of the last status change.
    #[default]
    pub sent: i64,
    /// Deliveries that failed, as of the last status change.
    #[default]
    pub failed: i64,
    /// Recipients without an outcome, as of the last status change.
    #[default]
    pub pending: i64,
    /// Every recipient, as of the last status change.
    #[default]
    pub total: i64,
    /// The job batch's id.
    pub batch: Option<String>,
    /// When it started sending.
    pub started_at: Option<Timestamp>,
    /// When it ended.
    pub ended_at: Option<Timestamp>,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was trashed.
    pub deleted_at: Option<Timestamp>,
}

impl CampaignRecord {
    /// Live rows: `deleted_at IS NULL` (the PHP `SoftDeletes` scope).
    pub fn live() -> Condition {
        col("campaigns.deleted_at").is_null()
    }

    /// Live campaigns (PHP's default `CampaignRecord::query()`).
    pub fn not_trashed() -> Builder<Self> {
        Self::query().filter(Self::live())
    }

    /// Trashed campaigns only (PHP's `onlyTrashed()`).
    pub fn only_trashed() -> Builder<Self> {
        Self::query().filter(col("campaigns.deleted_at").is_not_null())
    }

    /// Whether it was trashed.
    pub fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// Its live recipients in the order they were added (the PHP `recipients` relation).
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn recipients(&self) -> laravel::Result<Vec<CampaignRecipientRecord>> {
        CampaignRecipientRecord::not_trashed()
            .filter(CampaignRecipientRecord::campaign_uuid.eq(self.uuid))
            .order_by(CampaignRecipientRecord::id.asc())
            .get()
            .await
    }
}

/// Builds campaigns: a random subject, content and sender, status Created.
#[factory(CampaignRecord)]
pub struct CampaignRecordFactory;

impl CampaignRecordFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<CampaignRecord> {
        create!(CampaignRecord {
            uuid: laravel::str::uuid(),
            subject: fake.sentence(),
            content: fake.paragraph(),
            from_name: fake.company(),
            from_address: fake.email(),
        })
    }
}
