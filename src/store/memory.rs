//! The in-memory store.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use package_toolkit_for_rust_laravel::async_trait;

use super::{CampaignStore, RecipientCounts};
use crate::campaign::Campaign;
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
    campaigns: Vec<Campaign>,
    recipients: HashMap<String, Vec<CampaignRecipient>>,
}

impl InMemoryCampaignStore {
    fn with<T>(&self, work: impl FnOnce(&mut State) -> T) -> T {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        work(&mut state)
    }
}

impl State {
    fn put(&mut self, campaign: &Campaign) {
        match self.campaigns.iter_mut().find(|stored| stored.uuid == campaign.uuid) {
            Some(stored) => *stored = campaign.clone(),
            None => self.campaigns.push(campaign.clone()),
        }
    }
}

#[async_trait]
impl CampaignStore for InMemoryCampaignStore {
    async fn find(&self, campaign_uuid: &str) -> Result<Option<Campaign>> {
        Ok(self.with(|state| {
            state
                .campaigns
                .iter()
                .find(|campaign| campaign.uuid == campaign_uuid)
                .cloned()
        }))
    }

    async fn all(&self, offset: usize, limit: usize) -> Result<Vec<Campaign>> {
        Ok(self.with(|state| state.campaigns.iter().skip(offset).take(limit).cloned().collect()))
    }

    async fn insert(&self, campaign: &Campaign) -> Result<bool> {
        Ok(self.with(|state| {
            if state.campaigns.iter().any(|stored| stored.uuid == campaign.uuid) {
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
            let current = state
                .campaigns
                .iter()
                .find(|stored| stored.uuid == campaign.uuid)
                .map(|stored| stored.progress.status);
            if current != Some(expected) {
                return false;
            }
            state.put(campaign);
            true
        }))
    }

    async fn save_recipients(&self, campaign_uuid: &str, recipients: &[CampaignRecipient]) -> Result<()> {
        self.with(|state| {
            let list = state.recipients.entry(campaign_uuid.to_owned()).or_default();
            for recipient in recipients {
                let mut stored = recipient.clone();
                stored.campaign_uuid = Some(campaign_uuid.to_owned());
                match list.iter_mut().find(|existing| existing.uuid == recipient.uuid) {
                    Some(existing) => *existing = stored,
                    None => list.push(stored),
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
            state.recipients.get(campaign_uuid).map_or_default(|list| {
                list.iter()
                    .skip(offset)
                    .take(limit.unwrap_or(usize::MAX))
                    .cloned()
                    .collect()
            })
        }))
    }

    async fn find_recipient(&self, campaign_uuid: &str, recipient_uuid: &str) -> Result<Option<CampaignRecipient>> {
        Ok(self.with(|state| {
            state
                .recipients
                .get(campaign_uuid)
                .and_then(|list| list.iter().find(|recipient| recipient.uuid == recipient_uuid))
                .cloned()
        }))
    }

    async fn count_recipients(&self, campaign_uuid: &str) -> Result<RecipientCounts> {
        Ok(self.with(|state| {
            let list = state.recipients.get(campaign_uuid).map_or(&[][..], Vec::as_slice);
            RecipientCounts {
                total: list.len() as u64,
                processed: list.iter().filter(|recipient| recipient.has_been_processed).count() as u64,
                failed: list.iter().filter(|recipient| recipient.error_occured).count() as u64,
            }
        }))
    }
}
