//! A recording stand-in for the API (the PHP `CampaignsFake`).

use std::sync::{Arc, Mutex, PoisonError};

use laravel::model::Model;
use laravel::queue::Batch;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

use crate::batches;
use crate::campaign::{Campaign, CampaignProgress};
use crate::contract::CampaignsApi;
use crate::error::{CampaignsError, Result};
use crate::recipient::CampaignRecipient;
use crate::status::CampaignStatus;
use crate::store::{CampaignStore, InMemoryCampaignStore};

/// Records what a test does instead of queueing deliveries: campaigns live in its own memory
/// store, nothing is batched and no event fires. It refuses what the manager refuses (a taken
/// uuid, starting a non-Pending campaign, a recipient of another campaign). Swap it in with
/// `app.swap_as(fake.clone() as Arc<dyn CampaignsApi>)`.
#[derive(Debug, Default)]
pub struct CampaignsFake {
    memory: Arc<InMemoryCampaignStore>,
    records: Mutex<Records>,
}

#[derive(Debug, Default)]
struct Records {
    created: Vec<(Campaign, Vec<CampaignRecipient>)>,
    started: Vec<String>,
    cancelled: Vec<String>,
    processed: Vec<CampaignRecipient>,
    failed: Vec<(CampaignRecipient, String)>,
}

/// Which recipient an assertion is about.
#[derive(Debug, Clone)]
pub enum RecipientMatch {
    /// The recipient with this uuid.
    Uuid(String),
    /// The recipient standing for this model.
    Model(ModelRef),
}

impl RecipientMatch {
    /// The recipient standing for `model`.
    pub fn model<M>(model: &M) -> Self
    where
        M: Model,
        M::Key: Into<RefKey>,
    {
        Self::Model(ModelRef::of(model))
    }

    fn matches(&self, recorded: &CampaignRecipient) -> bool {
        match self {
            Self::Uuid(uuid) => crate::campaign::same_uuid(&recorded.uuid, uuid),
            Self::Model(model) => recorded.is_for_ref(model),
        }
    }

    fn describe(&self) -> String {
        match self {
            Self::Uuid(uuid) => uuid.clone(),
            Self::Model(model) => format!("{}:{}", model.kind, model.id),
        }
    }
}

impl From<&str> for RecipientMatch {
    fn from(uuid: &str) -> Self {
        Self::Uuid(uuid.to_owned())
    }
}

impl From<&CampaignRecipient> for RecipientMatch {
    fn from(recipient: &CampaignRecipient) -> Self {
        Self::Uuid(recipient.uuid.clone())
    }
}

impl CampaignsFake {
    /// A fake with an empty store and no records.
    pub fn new() -> Self {
        Self::default()
    }

    fn records(&self) -> std::sync::MutexGuard<'_, Records> {
        self.records.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn guard(campaign: &Campaign, recipient: &CampaignRecipient) -> Result<()> {
        if recipient.belongs_to(&campaign.uuid) {
            Ok(())
        } else {
            Err(CampaignsError::RecipientNotFound {
                campaign: campaign.uuid.clone(),
                recipient: recipient.uuid.clone(),
            })
        }
    }

    /// The campaigns prepared, with their recipients.
    pub fn created(&self) -> Vec<(Campaign, Vec<CampaignRecipient>)> {
        self.records().created.clone()
    }

    fn created_matching(&self, matching: &dyn Fn(&Campaign, &[CampaignRecipient]) -> bool) -> Vec<Campaign> {
        self.records()
            .created
            .iter()
            .filter(|(campaign, recipients)| matching(campaign, recipients))
            .map(|(campaign, _)| campaign.clone())
            .collect()
    }

    fn dispatched_matching(&self, matching: &dyn Fn(&Campaign, &[CampaignRecipient]) -> bool) -> Vec<Campaign> {
        let started = self.records().started.clone();
        self.created_matching(matching)
            .into_iter()
            .filter(|campaign| started.contains(&campaign.uuid))
            .collect()
    }

    /// Asserts a campaign was prepared.
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_created(&self) {
        assert!(
            !self.created_matching(&|_, _| true).is_empty(),
            "Expected a campaign to be created, but none was."
        );
    }

    /// Asserts a matching campaign was prepared.
    ///
    /// # Panics
    ///
    /// When none matched.
    #[track_caller]
    pub fn assert_created_where(&self, matching: impl Fn(&Campaign, &[CampaignRecipient]) -> bool) {
        assert!(
            !self.created_matching(&matching).is_empty(),
            "Expected a matching campaign to be created, but none was."
        );
    }

    /// Asserts no campaign was prepared.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_created(&self) {
        let count = self.records().created.len();
        assert!(count == 0, "Expected no campaign to be created, but {count} were.");
    }

    /// Asserts a campaign was prepared and started.
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_dispatched(&self) {
        assert!(
            !self.dispatched_matching(&|_, _| true).is_empty(),
            "Expected a campaign to be dispatched, but none was."
        );
    }

    /// Asserts a matching campaign was prepared and started.
    ///
    /// # Panics
    ///
    /// When none matched.
    #[track_caller]
    pub fn assert_dispatched_where(&self, matching: impl Fn(&Campaign, &[CampaignRecipient]) -> bool) {
        assert!(
            !self.dispatched_matching(&matching).is_empty(),
            "Expected a matching campaign to be dispatched, but none was."
        );
    }

    /// Asserts no campaign was prepared and started.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_dispatched(&self) {
        let count = self.dispatched_matching(&|_, _| true).len();
        assert!(count == 0, "Expected no campaign to be dispatched, but {count} were.");
    }

    /// Asserts a campaign (`Some(uuid)`: that one) was started.
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_started(&self, uuid: Option<&str>) {
        let started = self.records().started.clone();
        match uuid {
            None => assert!(!started.is_empty(), "Expected a campaign to be started, but none was."),
            Some(uuid) => assert!(
                started.iter().any(|started| crate::campaign::same_uuid(started, uuid)),
                "Expected campaign [{uuid}] to be started."
            ),
        }
    }

    /// Asserts no campaign was started.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_started(&self) {
        let count = self.records().started.len();
        assert!(count == 0, "Expected no campaign to be started, but {count} were.");
    }

    /// Asserts a campaign (`Some(uuid)`: that one) was cancelled.
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_cancelled(&self, uuid: Option<&str>) {
        let cancelled = self.records().cancelled.clone();
        match uuid {
            None => assert!(
                !cancelled.is_empty(),
                "Expected a campaign to be cancelled, but none was."
            ),
            Some(uuid) => assert!(
                cancelled
                    .iter()
                    .any(|cancelled| crate::campaign::same_uuid(cancelled, uuid)),
                "Expected campaign [{uuid}] to be cancelled."
            ),
        }
    }

    /// Asserts no campaign was cancelled.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_cancelled(&self) {
        let count = self.records().cancelled.len();
        assert!(count == 0, "Expected no campaign to be cancelled, but {count} were.");
    }

    /// Asserts a recipient (`Some(..)`: that one, by uuid or model) was marked processed.
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_recipient_processed(&self, recipient: Option<RecipientMatch>) {
        let processed = self.records().processed.clone();
        match recipient {
            None => assert!(
                !processed.is_empty(),
                "Expected a recipient to be marked processed, but none was."
            ),
            Some(matching) => assert!(
                processed.iter().any(|recorded| matching.matches(recorded)),
                "Expected recipient [{}] to be marked processed.",
                matching.describe()
            ),
        }
    }

    /// Asserts no recipient was marked processed.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_processed(&self) {
        let count = self.records().processed.len();
        assert!(
            count == 0,
            "Expected no recipient to be marked processed, but {count} were."
        );
    }

    /// Asserts a recipient (`Some(..)`: that one) was marked failed (`Some(error)`: with that
    /// error).
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_recipient_failed(&self, recipient: Option<RecipientMatch>, error: Option<&str>) {
        let failed = self.records().failed.clone();
        let found = failed.iter().any(|(recorded, reason)| {
            recipient.as_ref().is_none_or(|matching| matching.matches(recorded))
                && error.is_none_or(|error| reason == error)
        });
        let who = recipient.map_or_else(
            || "a recipient".to_owned(),
            |matching| format!("recipient [{}]", matching.describe()),
        );
        let with = error.map_or_default(|error| format!(" with [{error}]"));
        assert!(found, "Expected {who} to be marked failed{with}.");
    }

    /// Asserts no recipient was marked failed.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_failed(&self) {
        let count = self.records().failed.len();
        assert!(
            count == 0,
            "Expected no recipient to be marked failed, but {count} were."
        );
    }
}

#[async_trait]
impl CampaignsApi for CampaignsFake {
    async fn prepare(&self, campaign: &Campaign, recipients: Vec<CampaignRecipient>) -> Result<Campaign> {
        let mut campaign = campaign.clone();
        campaign.uuid = crate::campaign::normalise_uuid(campaign.uuid);
        campaign.progress = CampaignProgress::with_status(CampaignStatus::Pending);
        campaign.started_at = None;
        campaign.ended_at = None;
        campaign.batch = None;
        let recipients = CampaignRecipient::scope_all(recipients, &campaign.uuid);
        if !self.memory.insert(&campaign).await? {
            return Err(CampaignsError::CampaignAlreadyExists { uuid: campaign.uuid });
        }
        self.memory.save_recipients(&campaign.uuid, &recipients).await?;
        self.records().created.push((campaign.clone(), recipients));
        self.find_or_fail(&campaign.uuid).await
    }

    async fn start(&self, uuid: &str) -> Result<Campaign> {
        let mut campaign = self.find_or_fail(uuid).await?;
        if campaign.progress.status != CampaignStatus::Pending {
            return Err(CampaignsError::CannotStart {
                uuid: campaign.uuid,
                status: campaign.progress.status,
            });
        }
        self.records().started.push(campaign.uuid.clone());
        campaign.progress.status = CampaignStatus::Processing;
        campaign.started_at = Some(crate::campaign::now());
        // Nobody to send to: the real start completes it at once.
        if self.memory.recipients(&campaign.uuid, 0, Some(1)).await?.is_empty() {
            campaign.progress.status = CampaignStatus::Completed;
            campaign.ended_at = campaign.started_at;
        }
        self.memory.save(&campaign).await?;
        Ok(campaign)
    }

    async fn cancel(&self, uuid: &str) -> Result<Campaign> {
        let mut campaign = self.find_or_fail(uuid).await?;
        self.records().cancelled.push(campaign.uuid.clone());
        if !campaign.progress.status.is_terminal() {
            campaign.progress.status = CampaignStatus::Canceled;
            campaign.ended_at = Some(crate::campaign::now());
            self.memory.save(&campaign).await?;
        }
        Ok(campaign)
    }

    async fn find(&self, uuid: &str) -> Result<Option<Campaign>> {
        match self.memory.find(uuid).await? {
            Some(campaign) => Ok(Some(batches::live(campaign, self.memory.as_ref()).await?)),
            None => Ok(None),
        }
    }

    async fn all(&self, offset: usize, limit: usize) -> Result<Vec<Campaign>> {
        let mut campaigns = Vec::new();
        for campaign in self.memory.all(offset, limit).await? {
            campaigns.push(batches::live(campaign, self.memory.as_ref()).await?);
        }
        Ok(campaigns)
    }

    async fn recipients(&self, uuid: &str, offset: usize, limit: Option<usize>) -> Result<Vec<CampaignRecipient>> {
        self.memory.recipients(uuid, offset, limit).await
    }

    async fn recipient(&self, uuid: &str, recipient_uuid: &str) -> Result<CampaignRecipient> {
        self.memory
            .find_recipient(uuid, recipient_uuid)
            .await?
            .ok_or_else(|| CampaignsError::RecipientNotFound {
                campaign: uuid.to_owned(),
                recipient: recipient_uuid.to_owned(),
            })
    }

    async fn batch(&self, _campaign: &Campaign) -> Result<Option<Batch>> {
        Ok(None)
    }

    async fn mark_recipient_processed(
        &self,
        campaign: &Campaign,
        mut recipient: CampaignRecipient,
    ) -> Result<CampaignRecipient> {
        Self::guard(campaign, &recipient)?;
        recipient.has_been_processed = true;
        recipient.error_occured = false;
        recipient.error_message = None;
        self.memory
            .save_recipients(&campaign.uuid, std::slice::from_ref(&recipient))
            .await?;
        self.records().processed.push(recipient.clone());
        Ok(recipient)
    }

    async fn mark_recipient_failed(
        &self,
        campaign: &Campaign,
        mut recipient: CampaignRecipient,
        error: &str,
    ) -> Result<CampaignRecipient> {
        Self::guard(campaign, &recipient)?;
        recipient.has_been_processed = false;
        recipient.error_occured = true;
        recipient.error_message = Some(crate::actions::stored_reason(error).to_owned());
        self.memory
            .save_recipients(&campaign.uuid, std::slice::from_ref(&recipient))
            .await?;
        self.records().failed.push((recipient.clone(), error.to_owned()));
        Ok(recipient)
    }
}
