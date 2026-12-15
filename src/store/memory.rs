//! The in-memory store.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use package_toolkit_for_rust_laravel::async_trait;

use super::{CampaignStore, RecipientCounts};
use crate::campaign::{Campaign, normalise_uuid};
use crate::error::Result;
use crate::recipient::CampaignRecipient;
use crate::status::CampaignStatus;

/// Keeps campaigns in memory (the PHP `InMemoryCampaignStore`, the default). The configured one
/// lives for the current request, command, queued job or test: a queue worker in another context
/// starts empty, so deliveries and events still happen there but their progress isn't tracked.
#[derive(Debug, Default)]
pub struct InMemoryCampaignStore {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    /// Campaigns in insertion order, with an index by uuid: every lookup is constant time, as in
    /// PHP's keyed arrays.
    campaigns: Vec<Campaign>,
    index: HashMap<String, usize>,
    recipients: HashMap<String, Recipients>,
}

/// One campaign's recipients in the order they were added, indexed by uuid.
#[derive(Debug, Default)]
struct Recipients {
    list: Vec<CampaignRecipient>,
    index: HashMap<String, usize>,
}

impl InMemoryCampaignStore {
    fn with<T>(&self, work: impl FnOnce(&mut State) -> T) -> T {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        work(&mut state)
    }
}

/// The key a uuid is kept under: UUIDs in lower case, as the database store keeps them.
fn key(uuid: &str) -> String {
    normalise_uuid(uuid.to_owned())
}

impl State {
    fn find(&self, uuid: &str) -> Option<&Campaign> {
        self.index
            .get(&key(uuid))
            .and_then(|position| self.campaigns.get(*position))
    }

    fn put(&mut self, campaign: &Campaign) {
        let mut campaign = campaign.clone();
        campaign.uuid = key(&campaign.uuid);
        if let Some(position) = self.index.get(&campaign.uuid) {
            if let Some(stored) = self.campaigns.get_mut(*position) {
                *stored = campaign;
            }
        } else {
            self.index.insert(campaign.uuid.clone(), self.campaigns.len());
            self.campaigns.push(campaign);
        }
    }

    fn remove(&mut self, uuid: &str) {
        let uuid = key(uuid);
        self.recipients.remove(&uuid);
        if self.index.remove(&uuid).is_some() {
            self.campaigns.retain(|campaign| campaign.uuid != uuid);
            self.index = self
                .campaigns
                .iter()
                .enumerate()
                .map(|(position, campaign)| (campaign.uuid.clone(), position))
                .collect();
        }
    }
}

#[async_trait]
impl CampaignStore for InMemoryCampaignStore {
    async fn find(&self, campaign_uuid: &str) -> Result<Option<Campaign>> {
        Ok(self.with(|state| state.find(campaign_uuid).cloned()))
    }

    async fn all(&self, offset: usize, limit: usize) -> Result<Vec<Campaign>> {
        Ok(self.with(|state| state.campaigns.iter().skip(offset).take(limit).cloned().collect()))
    }

    async fn insert(&self, campaign: &Campaign) -> Result<bool> {
        Ok(self.with(|state| {
            if state.find(&campaign.uuid).is_some() {
                return false;
            }
            state.put(campaign);
            true
        }))
    }

    async fn save(&self, campaign: &Campaign) -> Result<()> {
        self.with(|state| state.put(campaign));
        Ok(())
    }

    async fn save_if_status(&self, campaign: &Campaign, expected: CampaignStatus) -> Result<bool> {
        Ok(self.with(|state| {
            let Some((status, batch)) = state
                .find(&campaign.uuid)
                .map(|stored| (stored.progress.status, stored.batch.clone()))
            else {
                return false;
            };
            if status != expected {
                return false;
            }
            // A campaign without a batch id keeps the stored one (see the trait).
            if campaign.batch.is_none() && batch.is_some() {
                let mut kept = campaign.clone();
                kept.batch = batch;
                state.put(&kept);
            } else {
                state.put(campaign);
            }
            true
        }))
    }

    async fn save_recipients(&self, campaign_uuid: &str, recipients: &[CampaignRecipient]) -> Result<()> {
        let campaign_uuid = key(campaign_uuid);
        self.with(|state| {
            let stored = state.recipients.entry(campaign_uuid.clone()).or_default();
            for recipient in recipients {
                let mut recipient = recipient.clone();
                recipient.uuid = key(&recipient.uuid);
                recipient.campaign_uuid = Some(campaign_uuid.clone());
                if let Some(position) = stored.index.get(&recipient.uuid) {
                    if let Some(existing) = stored.list.get_mut(*position) {
                        *existing = recipient;
                    }
                } else {
                    stored.index.insert(recipient.uuid.clone(), stored.list.len());
                    stored.list.push(recipient);
                }
            }
        });
        Ok(())
    }

    async fn recipients(
        &self,
        campaign_uuid: &str,
        offset: usize,
        limit: Option<usize>,
    ) -> Result<Vec<CampaignRecipient>> {
        Ok(self.with(|state| {
            state.recipients.get(&key(campaign_uuid)).map_or_default(|stored| {
                stored
                    .list
                    .iter()
                    .skip(offset)
                    .take(limit.unwrap_or(usize::MAX))
                    .cloned()
                    .collect()
            })
        }))
    }

    async fn find_recipient(&self, campaign_uuid: &str, recipient_uuid: &str) -> Result<Option<CampaignRecipient>> {
        Ok(self.with(|state| {
            state.recipients.get(&key(campaign_uuid)).and_then(|stored| {
                stored
                    .index
                    .get(&key(recipient_uuid))
                    .and_then(|position| stored.list.get(*position))
                    .cloned()
            })
        }))
    }

    async fn count_recipients(&self, campaign_uuid: &str) -> Result<RecipientCounts> {
        Ok(self.with(|state| {
            let list = state
                .recipients
                .get(&key(campaign_uuid))
                .map_or(&[][..], |stored| stored.list.as_slice());
            RecipientCounts {
                total: list.len() as u64,
                processed: list.iter().filter(|recipient| recipient.has_been_processed).count() as u64,
                failed: list.iter().filter(|recipient| recipient.error_occured).count() as u64,
            }
        }))
    }

    async fn discard(&self, campaign_uuid: &str) -> Result<()> {
        self.with(|state| state.remove(campaign_uuid));
        Ok(())
    }
}
