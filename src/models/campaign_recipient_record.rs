//! The `campaign_recipients` row.

use laravel::db::{Builder, Condition, col};
use laravel::model::{Faker, IntoCreate, create, factory, model, update};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::events::{RecipientRestored, RecipientTrashed};
use crate::keys::{self, RecipientId};
use crate::models::CampaignRecord;

/// One recipient of one campaign as the database store keeps it (the PHP
/// `CampaignRecipientRecord`). Rows are keyed by `(campaign_uuid, uuid)`: one recipient saved
/// under two campaigns is two rows.
#[model(table = "campaign_recipients", morph = "campaign_recipient")]
pub struct CampaignRecipientRecord {
    /// The key.
    pub id: i64,
    /// The recipient's uuid.
    pub uuid: Uuid,
    /// Its campaign's uuid.
    pub campaign_uuid: Uuid,
    /// The display name.
    pub name: String,
    /// The address, unless it stands for a model only.
    pub reachable_at: Option<String>,
    /// Whether the delivery got through.
    #[default]
    pub has_been_processed: bool,
    /// Whether the delivery failed.
    #[default]
    pub error_occured: bool,
    /// Why the delivery failed.
    pub error_message: Option<String>,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was trashed.
    pub deleted_at: Option<Timestamp>,
    /// The morph name of the model it stands for.
    pub recipient_type: Option<String>,
    /// The key of the model it stands for.
    pub recipient_id: Option<RecipientId>,
    /// Host data.
    pub meta: Option<Value>,
}

impl CampaignRecipientRecord {
    /// Live rows: `deleted_at IS NULL`.
    pub fn live() -> Condition {
        col("campaign_recipients.deleted_at").is_null()
    }

    /// Live recipients (PHP's default `CampaignRecipientRecord::query()`).
    pub fn not_trashed() -> Builder<Self> {
        Self::query().filter(Self::live())
    }

    /// Whether it was trashed.
    pub fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// The host model it stands for (the PHP `recipient` morph relation), as a reference.
    pub fn recipient(&self) -> Option<ModelRef> {
        match (&self.recipient_type, &self.recipient_id) {
            (Some(kind), Some(id)) => Some(ModelRef::new(kind.clone(), keys::to_ref(id))),
            _ => None,
        }
    }

    /// Trashed recipients only (PHP's `onlyTrashed()`).
    pub fn only_trashed() -> Builder<Self> {
        Self::query().filter(col("campaign_recipients.deleted_at").is_not_null())
    }

    /// Its live campaign (the PHP `campaign` relation, which the `SoftDeletes` scope filters):
    /// `None` once the campaign was trashed.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn campaign(&self) -> laravel::Result<Option<CampaignRecord>> {
        CampaignRecord::not_trashed()
            .filter(CampaignRecord::uuid.eq(self.campaign_uuid))
            .first()
            .await
    }

    /// Its campaign, trashed or not (PHP's `campaign()->withTrashed()`).
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn campaign_with_trashed(&self) -> laravel::Result<Option<CampaignRecord>> {
        CampaignRecord::query()
            .filter(CampaignRecord::uuid.eq(self.campaign_uuid))
            .first()
            .await
    }

    /// Trashes it (PHP's soft `delete()`): the row stays, every store read skips it, and
    /// [`RecipientTrashed`] fires. Like PHP's soft delete, it fires no `Updated` event.
    ///
    /// # Errors
    ///
    /// A database or listener failure.
    pub async fn trash(&mut self) -> laravel::Result<()> {
        update!(self {
            deleted_at: Some(crate::campaign::now())
        })
        .quietly()
        .await?;
        RecipientTrashed { record: self.clone() }.dispatch().await
    }

    /// Restores a trashed recipient (PHP's `restore()`) and fires [`RecipientRestored`].
    ///
    /// # Errors
    ///
    /// A database or listener failure.
    pub async fn restore(&mut self) -> laravel::Result<()> {
        update!(self {
            deleted_at: None::<Timestamp>
        })
        .await?;
        RecipientRestored { record: self.clone() }.dispatch().await
    }

    /// Deletes the row for good (PHP's `forceDelete()`).
    ///
    /// # Errors
    ///
    /// A database failure.
    pub async fn force_delete(self) -> laravel::Result<()> {
        Self::query().filter(Self::id.eq(self.id)).delete().await?;
        Ok(())
    }
}

/// Builds recipients: a random name and address under a random campaign uuid.
#[factory(CampaignRecipientRecord)]
pub struct CampaignRecipientRecordFactory;

impl CampaignRecipientRecordFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<CampaignRecipientRecord> {
        create!(CampaignRecipientRecord {
            uuid: laravel::str::uuid(),
            campaign_uuid: laravel::str::uuid(),
            name: fake.name(),
            reachable_at: Some(fake.email()),
            error_message: None,
            recipient_type: None,
            recipient_id: None,
            meta: None,
        })
    }

    /// Under the campaign `campaign_uuid`.
    #[must_use]
    pub fn in_campaign(self, campaign_uuid: Uuid) -> Self {
        self.state(move |recipient, _| recipient.campaign_uuid(campaign_uuid))
    }

    /// Standing for `model` (the PHP `forModel`), with an address when `with_address`.
    ///
    /// # Panics
    ///
    /// When the reference's key doesn't fit this build's `recipient_id` column.
    #[must_use]
    pub fn for_model(self, model: &ModelRef, with_address: bool) -> Self {
        let kind = model.kind.clone();
        #[allow(clippy::expect_used)] // a test helper; a mismatched key is a test bug
        let id = keys::parse(&model.id).expect("the model's key fits the recipient_id column");
        self.state(move |recipient, fake| {
            let recipient = recipient.recipient_type(Some(kind.clone())).recipient_id(Some(id));
            if with_address {
                recipient.reachable_at(Some(fake.email()))
            } else {
                recipient.reachable_at(None::<String>)
            }
        })
    }
}
