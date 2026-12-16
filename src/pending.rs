//! The campaign builder (the PHP `PendingCampaign`).

use std::collections::HashSet;
use std::sync::Arc;

use contacts_for_rust_laravel::{Contact, ContactType};
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

use crate::campaign::Campaign;
use crate::contract::CampaignsApi;
use crate::error::Result;
use crate::keys;
use crate::owner::CampaignOwner;
use crate::recipient::CampaignRecipient;
use crate::resolver;

/// Builds a campaign: subject, content, sender and recipients, then [`prepare`](Self::prepare)
/// or [`dispatch`](Self::dispatch). Each address (however it arrived) and each model is added
/// once: the first one added wins.
pub struct PendingCampaign {
    api: Arc<dyn CampaignsApi>,
    uuid: String,
    subject: String,
    content: String,
    from_name: Option<String>,
    from_address: Option<String>,
    only_verified: Option<bool>,
    contact_type: Option<ContactType>,
    recipients: Vec<CampaignRecipient>,
    seen: HashSet<String>,
}

impl std::fmt::Debug for PendingCampaign {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PendingCampaign")
            .field("uuid", &self.uuid)
            .field("subject", &self.subject)
            .field("recipients", &self.recipients.len())
            .finish_non_exhaustive()
    }
}

impl PendingCampaign {
    pub(crate) fn new(api: Arc<dyn CampaignsApi>, subject: String, content: String) -> Self {
        Self {
            api,
            uuid: laravel::str::uuid().to_string(),
            subject,
            content,
            from_name: None,
            from_address: None,
            only_verified: None,
            contact_type: None,
            recipients: Vec::new(),
            seen: HashSet::new(),
        }
    }

    /// Under this uuid instead of a fresh one.
    #[must_use]
    pub fn uuid(mut self, uuid: impl Into<String>) -> Self {
        self.uuid = crate::campaign::normalise_uuid(uuid.into());
        self
    }

    /// With this subject.
    #[must_use]
    pub fn subject(mut self, subject: impl Into<String>) -> Self {
        self.subject = subject.into();
        self
    }

    /// With this HTML content.
    #[must_use]
    pub fn content(mut self, content: impl Into<String>) -> Self {
        self.content = content.into();
        self
    }

    /// From `address`, named after the address (PHP `from($address)`).
    #[must_use]
    pub fn from(self, address: impl Into<String>) -> Self {
        let address = address.into();
        self.from_named(address.clone(), address)
    }

    /// From `address` under `name`.
    #[must_use]
    pub fn from_named(mut self, address: impl Into<String>, name: impl Into<String>) -> Self {
        self.from_address = Some(address.into());
        self.from_name = Some(name.into());
        self
    }

    /// Resolve only verified contacts (or all of them), whatever the option says.
    #[must_use]
    pub fn only_verified(mut self, only_verified: bool) -> Self {
        self.only_verified = Some(only_verified);
        self
    }

    /// Resolve owners through their contact of this kind, whatever the option says.
    #[must_use]
    pub fn via_contact_type(mut self, kind: ContactType) -> Self {
        self.contact_type = Some(kind);
        self
    }

    /// To an address, named after it.
    #[must_use]
    pub fn to(mut self, address: impl Into<String>) -> Self {
        let address = address.into();
        self.add(CampaignRecipient::address(address.clone(), address));
        self
    }

    /// To every address.
    #[must_use]
    pub fn to_all<S: Into<String>>(self, addresses: impl IntoIterator<Item = S>) -> Self {
        addresses.into_iter().fold(self, Self::to)
    }

    /// To a recipient you built (an address, a model, meta).
    #[must_use]
    pub fn to_recipient(mut self, recipient: CampaignRecipient) -> Self {
        self.add(recipient);
        self
    }

    /// To every recipient.
    #[must_use]
    pub fn to_recipients(self, recipients: impl IntoIterator<Item = CampaignRecipient>) -> Self {
        recipients.into_iter().fold(self, Self::to_recipient)
    }

    /// To a contact's value; skipped when it has none, or is unverified while only verified
    /// contacts count.
    ///
    /// # Errors
    ///
    /// When the option or the owner's name can't be read.
    pub async fn to_contact(mut self, contact: &Contact) -> Result<Self> {
        let verified_only = self.verified_only().await?;
        if let Some(recipient) = resolver::from_contact(contact, verified_only).await? {
            self.add(recipient);
        }
        Ok(self)
    }

    /// To every contact.
    ///
    /// # Errors
    ///
    /// See [`to_contact`](Self::to_contact).
    pub async fn to_contacts(mut self, contacts: &[Contact]) -> Result<Self> {
        for contact in contacts {
            self = self.to_contact(contact).await?;
        }
        Ok(self)
    }

    /// To an owner through its contact of the campaign's kind (primary first); skipped when it
    /// has none, and when the owner is trashed (a host list read with trashed rows, which PHP's
    /// `SoftDeletes` scope would have hidden).
    ///
    /// # Errors
    ///
    /// When the contacts can't be read, or the owner's key isn't the type contacts stores
    /// (contacts' own `uuid-keys` / `ulid-keys` builds pick it):
    /// [`CampaignsError::Contacts`](crate::CampaignsError::Contacts).
    pub async fn to_owner<M>(mut self, owner: &M) -> Result<Self>
    where
        M: CampaignOwner,
        M::Key: Into<RefKey>,
    {
        if package_toolkit_for_rust_laravel::database::is_trashed(owner) {
            return Ok(self);
        }
        let verified_only = self.verified_only().await?;
        let kind = match self.contact_type {
            Some(kind) => kind,
            None => self.api.settings().default_recipient_contact_type().await?,
        };
        let reference = ModelRef::of(owner);
        if let Some(recipient) = resolver::from_owner(&reference, owner.campaign_name(), kind, verified_only).await? {
            self.add(recipient);
        }
        Ok(self)
    }

    /// To every owner.
    ///
    /// # Errors
    ///
    /// See [`to_owner`](Self::to_owner).
    pub async fn to_owners<M>(mut self, owners: &[M]) -> Result<Self>
    where
        M: CampaignOwner,
        M::Key: Into<RefKey>,
    {
        for owner in owners {
            self = self.to_owner(owner).await?;
        }
        Ok(self)
    }

    /// The recipients added so far.
    pub fn recipients(&self) -> &[CampaignRecipient] {
        &self.recipients
    }

    /// Stores the campaign and its recipients (Pending).
    ///
    /// # Errors
    ///
    /// See [`CampaignsApi::prepare`].
    pub async fn prepare(self) -> Result<Campaign> {
        let settings = self.api.settings();
        let from_address = match self.from_address {
            Some(address) => address,
            None => settings.from_address().await?,
        };
        let from_name = match self.from_name {
            Some(name) => name,
            None => settings.from_name().await?,
        };
        let campaign = Campaign::new(self.uuid, self.subject, self.content, from_name, from_address);
        self.api.prepare(&campaign, self.recipients).await
    }

    /// Prepares the campaign and starts sending it.
    ///
    /// # Errors
    ///
    /// See [`CampaignsApi::prepare`] and [`CampaignsApi::start`].
    pub async fn dispatch(self) -> Result<Campaign> {
        let api = Arc::clone(&self.api);
        let campaign = self.prepare().await?;
        api.start(&campaign.uuid).await
    }

    async fn verified_only(&self) -> Result<bool> {
        match self.only_verified {
            Some(only) => Ok(only),
            None => self.api.settings().only_verified_recipients().await,
        }
    }

    fn add(&mut self, recipient: CampaignRecipient) {
        let key = match &recipient.recipient {
            Some(model) => {
                let id = keys::parse(&model.id).map_or_else(|| model.id.to_string(), |id| keys::render(&id));
                format!("model:{}:{id}", model.kind)
            }
            None => format!(
                "address:{}",
                php_trim(recipient.reachable_at.as_deref().unwrap_or_default()).to_lowercase()
            ),
        };
        if self.seen.insert(key) {
            self.recipients.push(recipient);
        }
    }
}

/// PHP's `trim()`: spaces, tabs, newlines, carriage returns, NUL bytes and vertical tabs.
fn php_trim(value: &str) -> &str {
    value.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B'])
}
