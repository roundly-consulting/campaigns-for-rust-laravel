//! The database store.

use laravel::db;
use laravel::model::{create, update};
use laravel::str::Uuid;
use package_toolkit_for_rust_laravel::async_trait;
use serde_json::Value;

use super::{CampaignStore, RecipientCounts};
use crate::campaign::{Campaign, CampaignProgress};
use crate::error::{CampaignsError, Result};
use crate::keys;
use crate::models::{CampaignRecipientRecord, CampaignRecord};
use crate::recipient::CampaignRecipient;
use crate::status::CampaignStatus;

/// Keeps campaigns in the `campaigns` / `campaign_recipients` tables (the PHP
/// `DatabaseCampaignStore`). Behaves exactly like [`InMemoryCampaignStore`](super::InMemoryCampaignStore):
/// one contract suite runs against both.
///
/// A non-UUID can never match a `uuid` column, so every lookup by one reads as nothing without a
/// query (PostgreSQL would otherwise refuse the comparison). Reads skip trashed rows; writes
/// include them, because the keys stay unique.
#[derive(Debug, Clone, Copy, Default)]
pub struct DatabaseCampaignStore;

/// `value` as a UUID when it has the canonical `8-4-4-4-12` hex shape (PHP's `Str::isUuid`).
pub(crate) fn uuid_of(value: &str) -> Option<Uuid> {
    let shape = value.len() == 36
        && value.char_indices().all(|(index, character)| match index {
            8 | 13 | 18 | 23 => character == '-',
            _ => character.is_ascii_hexdigit(),
        });
    if shape { Uuid::try_parse(value).ok() } else { None }
}

fn require_uuid(value: &str) -> Result<Uuid> {
    uuid_of(value).ok_or_else(|| CampaignsError::NotAUuid { uuid: value.to_owned() })
}

/// An offset or a limit as the builder takes it, never past what a signed 64-bit bind holds.
fn bound(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX).min(i64::MAX.unsigned_abs())
}

fn count(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn counted(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn to_campaign(record: CampaignRecord) -> Campaign {
    Campaign {
        uuid: record.uuid.to_string(),
        subject: record.subject,
        content: record.content,
        from_name: record.from_name,
        from_address: record.from_address,
        progress: CampaignProgress {
            status: record.status,
            sent: counted(record.sent),
            pending: counted(record.pending),
            total: counted(record.total),
            failed: counted(record.failed),
        },
        started_at: record.started_at,
        ended_at: record.ended_at,
        batch: record.batch,
    }
}

fn to_recipient(record: CampaignRecipientRecord) -> CampaignRecipient {
    let recipient = record.recipient();
    CampaignRecipient {
        uuid: record.uuid.to_string(),
        name: record.name,
        reachable_at: record.reachable_at,
        has_been_processed: record.has_been_processed,
        error_occured: record.error_occured,
        error_message: record.error_message,
        campaign_uuid: Some(record.campaign_uuid.to_string()),
        recipient,
        meta: match record.meta {
            Some(Value::Object(map)) => Some(map),
            _ => None,
        },
    }
}

#[async_trait]
impl CampaignStore for DatabaseCampaignStore {
    async fn find(&self, campaign_uuid: &str) -> Result<Option<Campaign>> {
        let Some(uuid) = uuid_of(campaign_uuid) else {
            return Ok(None);
        };
        Ok(CampaignRecord::not_trashed()
            .filter(CampaignRecord::uuid.eq(uuid))
            .first()
            .await?
            .map(to_campaign))
    }

    async fn all(&self, offset: usize, limit: usize) -> Result<Vec<Campaign>> {
        Ok(CampaignRecord::not_trashed()
            .order_by(CampaignRecord::id.asc())
            .offset(bound(offset))
            .limit(bound(limit))
            .get()
            .await?
            .into_iter()
            .map(to_campaign)
            .collect())
    }

    async fn insert(&self, campaign: &Campaign) -> Result<bool> {
        let uuid = require_uuid(&campaign.uuid)?;
        // Recipient rows left under the uuid (a campaign row removed with a plain `DELETE`) keep it
        // taken too: a new campaign under it would send to them as well.
        if CampaignRecord::query()
            .filter(CampaignRecord::uuid.eq(uuid))
            .exists()
            .await?
            || CampaignRecipientRecord::query()
                .filter(CampaignRecipientRecord::campaign_uuid.eq(uuid))
                .exists()
                .await?
        {
            return Ok(false);
        }
        let values = campaign.clone();
        // A savepoint: losing the insert race to the unique index must leave a host's enclosing
        // transaction usable (PostgreSQL aborts it otherwise).
        let inserted = db::transaction(async move |_| {
            create!(CampaignRecord {
                uuid,
                subject: values.subject.clone(),
                content: values.content.clone(),
                from_name: values.from_name.clone(),
                from_address: values.from_address.clone(),
                status: values.progress.status,
                sent: count(values.progress.sent),
                failed: count(values.progress.failed),
                pending: count(values.progress.pending),
                total: count(values.progress.total),
                batch: values.batch.clone(),
                started_at: values.started_at,
                ended_at: values.ended_at,
            })
            .await
        })
        .await;
        match inserted {
            Ok(_) => Ok(true),
            Err(error) if db::is_unique_violation(&error) => Ok(false),
            Err(error) => Err(CampaignsError::lift(error)),
        }
    }

    async fn save(&self, campaign: &Campaign) -> Result<()> {
        let uuid = require_uuid(&campaign.uuid)?;
        CampaignRecord::update_or_create(
            CampaignRecord::uuid.eq(uuid),
            create!(CampaignRecord {
                subject: campaign.subject.clone(),
                content: campaign.content.clone(),
                from_name: campaign.from_name.clone(),
                from_address: campaign.from_address.clone(),
                status: campaign.progress.status,
                sent: count(campaign.progress.sent),
                failed: count(campaign.progress.failed),
                pending: count(campaign.progress.pending),
                total: count(campaign.progress.total),
                batch: campaign.batch.clone(),
                started_at: campaign.started_at,
                ended_at: campaign.ended_at,
                ..
            }),
        )
        .await?;
        Ok(())
    }

    async fn save_if_status(&self, campaign: &Campaign, expected: CampaignStatus) -> Result<bool> {
        let Some(uuid) = uuid_of(&campaign.uuid) else {
            return Ok(false);
        };
        // One conditional UPDATE: the status check and the write are atomic in the engine. A
        // campaign without a batch id keeps the stored one: a caller that read before the start
        // recorded it must not erase it (the batch could then never be cancelled).
        let matching =
            CampaignRecord::not_trashed().filter(CampaignRecord::uuid.eq(uuid) & CampaignRecord::status.eq(expected));
        let written = match &campaign.batch {
            Some(batch) => {
                update!(matching {
                    subject: campaign.subject.clone(),
                    content: campaign.content.clone(),
                    from_name: campaign.from_name.clone(),
                    from_address: campaign.from_address.clone(),
                    status: campaign.progress.status,
                    sent: count(campaign.progress.sent),
                    failed: count(campaign.progress.failed),
                    pending: count(campaign.progress.pending),
                    total: count(campaign.progress.total),
                    batch: Some(batch.clone()),
                    started_at: campaign.started_at,
                    ended_at: campaign.ended_at,
                })
                .await?
            }
            None => {
                update!(matching {
                    subject: campaign.subject.clone(),
                    content: campaign.content.clone(),
                    from_name: campaign.from_name.clone(),
                    from_address: campaign.from_address.clone(),
                    status: campaign.progress.status,
                    sent: count(campaign.progress.sent),
                    failed: count(campaign.progress.failed),
                    pending: count(campaign.progress.pending),
                    total: count(campaign.progress.total),
                    started_at: campaign.started_at,
                    ended_at: campaign.ended_at,
                })
                .await?
            }
        };
        Ok(written == 1)
    }

    async fn save_recipients(&self, campaign_uuid: &str, recipients: &[CampaignRecipient]) -> Result<()> {
        let campaign = require_uuid(campaign_uuid)?;
        for recipient in recipients {
            let uuid = require_uuid(&recipient.uuid)?;
            let (recipient_type, recipient_id) = match &recipient.recipient {
                Some(reference) => (
                    Some(reference.kind.clone()),
                    Some(
                        keys::parse(&reference.id).ok_or_else(|| CampaignsError::UnsupportedKey {
                            recipient: recipient.uuid.clone(),
                            key: reference.id.to_string(),
                        })?,
                    ),
                ),
                None => (None, None),
            };
            CampaignRecipientRecord::update_or_create(
                CampaignRecipientRecord::campaign_uuid.eq(campaign) & CampaignRecipientRecord::uuid.eq(uuid),
                create!(CampaignRecipientRecord {
                    name: recipient.name.clone(),
                    reachable_at: recipient.reachable_at.clone(),
                    recipient_type,
                    recipient_id,
                    meta: recipient.meta.clone().map(Value::Object),
                    has_been_processed: recipient.has_been_processed,
                    error_occured: recipient.error_occured,
                    error_message: recipient.error_message.clone(),
                    ..
                }),
            )
            .await?;
        }
        Ok(())
    }

    async fn recipients(
        &self,
        campaign_uuid: &str,
        offset: usize,
        limit: Option<usize>,
    ) -> Result<Vec<CampaignRecipient>> {
        let Some(campaign) = uuid_of(campaign_uuid) else {
            return Ok(Vec::new());
        };
        let mut query = CampaignRecipientRecord::not_trashed()
            .filter(CampaignRecipientRecord::campaign_uuid.eq(campaign))
            .order_by(CampaignRecipientRecord::id.asc());
        if offset > 0 || limit.is_some() {
            // SQLite rejects an OFFSET without a LIMIT, so "all from here" is the largest one.
            query = query
                .offset(bound(offset))
                .limit(limit.map_or(bound(usize::MAX), bound));
        }
        Ok(query.get().await?.into_iter().map(to_recipient).collect())
    }

    async fn find_recipient(&self, campaign_uuid: &str, recipient_uuid: &str) -> Result<Option<CampaignRecipient>> {
        let (Some(campaign), Some(uuid)) = (uuid_of(campaign_uuid), uuid_of(recipient_uuid)) else {
            return Ok(None);
        };
        Ok(CampaignRecipientRecord::not_trashed()
            .filter(CampaignRecipientRecord::campaign_uuid.eq(campaign) & CampaignRecipientRecord::uuid.eq(uuid))
            .first()
            .await?
            .map(to_recipient))
    }

    async fn discard(&self, campaign_uuid: &str) -> Result<()> {
        let Some(campaign) = uuid_of(campaign_uuid) else {
            return Ok(());
        };
        CampaignRecipientRecord::query()
            .filter(CampaignRecipientRecord::campaign_uuid.eq(campaign))
            .delete()
            .await?;
        CampaignRecord::query()
            .filter(CampaignRecord::uuid.eq(campaign))
            .delete()
            .await?;
        Ok(())
    }

    async fn count_recipients(&self, campaign_uuid: &str) -> Result<RecipientCounts> {
        let Some(campaign) = uuid_of(campaign_uuid) else {
            return Ok(RecipientCounts::default());
        };
        let of_campaign =
            || CampaignRecipientRecord::not_trashed().filter(CampaignRecipientRecord::campaign_uuid.eq(campaign));
        Ok(RecipientCounts {
            total: of_campaign().count().await?,
            processed: of_campaign()
                .filter(CampaignRecipientRecord::has_been_processed.eq(true))
                .count()
                .await?,
            failed: of_campaign()
                .filter(CampaignRecipientRecord::error_occured.eq(true))
                .count()
                .await?,
        })
    }
}
