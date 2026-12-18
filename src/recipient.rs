//! The recipient value object.

use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::{CampaignsError, Result};
use crate::keys;

/// One recipient of a campaign: an address (`reachable_at`), a host model (`recipient`), or both.
/// Without a model the address is required. `meta` is host data the package stores and hands
/// back but never reads.
///
/// `campaign_uuid` is filled in when the recipient is added to a campaign; a recipient you build
/// yourself starts without one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CampaignRecipient {
    /// The recipient's uuid, unique within its campaign.
    pub uuid: String,
    /// The display name.
    pub name: String,
    /// The address a delivery goes to (an email, a phone, a route).
    pub reachable_at: Option<String>,
    /// Whether the delivery got through.
    pub has_been_processed: bool,
    /// Whether the delivery failed (the PHP twin's spelling of the column).
    pub error_occured: bool,
    /// Why the delivery failed.
    pub error_message: Option<String>,
    /// The campaign it belongs to.
    pub campaign_uuid: Option<String>,
    /// The host model it stands for: its morph name and key.
    pub recipient: Option<ModelRef>,
    /// Host data carried with the recipient.
    pub meta: Option<Map<String, Value>>,
}

impl CampaignRecipient {
    /// A recipient at `reachable_at`, with a fresh uuid.
    pub fn address(name: impl Into<String>, reachable_at: impl Into<String>) -> Self {
        Self::unchecked(laravel::str::uuid().to_string(), name, Some(reachable_at.into()), None)
    }

    /// A recipient from its parts (the PHP constructor): a model reference with a blank morph
    /// name and a blank key counts as none.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::HalfAModel`] when only one half of the model is blank,
    /// [`CampaignsError::NoAddress`] when it names neither an address nor a model.
    pub fn new(
        uuid: impl Into<String>,
        name: impl Into<String>,
        reachable_at: Option<String>,
        recipient: Option<ModelRef>,
    ) -> Result<Self> {
        let recipient = match recipient {
            None => None,
            Some(reference) => {
                let blank_kind = reference.kind.is_empty();
                let blank_id = matches!(&reference.id, RefKey::String(id) if id.is_empty());
                match (blank_kind, blank_id) {
                    (true, true) => None,
                    (false, false) => Some(reference),
                    _ => return Err(CampaignsError::HalfAModel),
                }
            }
        };
        if recipient.is_none() && reachable_at.is_none() {
            return Err(CampaignsError::NoAddress);
        }
        Ok(Self::unchecked(uuid.into(), name, reachable_at, recipient))
    }

    /// A recipient that stands for `model` (a user, a member), keyed by its morph name and key,
    /// with a fresh uuid. The address is optional: a job that delivers to the model resolves it
    /// with [`model`](Self::model) and needs none.
    ///
    /// A trashed model is taken as it is, as the PHP twin's `forModel()` takes it: a job that
    /// delivers to the address still delivers, and [`model`](Self::model) reads `None`.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::UnsavedModel`] when the model has no key yet (`0` or blank) or a key
    /// this build's `recipient_id` column can't store.
    pub fn for_model<M>(model: &M, name: impl Into<String>, reachable_at: Option<String>) -> Result<Self>
    where
        M: Model,
        M::Key: Into<RefKey>,
    {
        let reference = ModelRef::of(model);
        let unsaved = match &reference.id {
            RefKey::Int(id) => *id == 0,
            RefKey::String(id) => id.is_empty(),
        };
        if unsaved || keys::parse(&reference.id).is_none() {
            return Err(CampaignsError::UnsavedModel);
        }
        Ok(Self::unchecked(
            laravel::str::uuid().to_string(),
            name,
            reachable_at,
            Some(reference),
        ))
    }

    fn unchecked(
        uuid: String,
        name: impl Into<String>,
        reachable_at: Option<String>,
        recipient: Option<ModelRef>,
    ) -> Self {
        Self {
            uuid,
            name: name.into(),
            reachable_at,
            has_been_processed: false,
            error_occured: false,
            error_message: None,
            campaign_uuid: None,
            recipient,
            meta: None,
        }
    }

    /// With host data.
    #[must_use]
    pub fn with_meta(mut self, meta: Map<String, Value>) -> Self {
        self.meta = Some(meta);
        self
    }

    /// Whether it belongs to the campaign `campaign_uuid`.
    pub fn belongs_to(&self, campaign_uuid: &str) -> bool {
        self.campaign_uuid
            .as_deref()
            .is_some_and(|own| crate::campaign::same_uuid(own, campaign_uuid))
    }

    /// Whether it stands for a model.
    pub fn has_model(&self) -> bool {
        self.recipient.is_some()
    }

    /// The model's morph name (the PHP `recipientType`).
    pub fn recipient_type(&self) -> Option<&str> {
        self.recipient.as_ref().map(|reference| reference.kind.as_str())
    }

    /// The model's key (the PHP `recipientId`).
    pub fn recipient_id(&self) -> Option<&RefKey> {
        self.recipient.as_ref().map(|reference| &reference.id)
    }

    /// Whether it stands for `model`. Keys compare as this build's key type, so `"5"` and `5`
    /// are the same integer key (`"05"` is no integer key).
    pub fn is_for<M>(&self, model: &M) -> bool
    where
        M: Model,
        M::Key: Into<RefKey>,
    {
        self.is_for_ref(&ModelRef::of(model))
    }

    /// Whether it stands for the model `reference` names.
    pub fn is_for_ref(&self, reference: &ModelRef) -> bool {
        self.recipient.as_ref().is_some_and(|own| {
            own.kind == reference.kind
                && match (keys::parse(&own.id), keys::parse(&reference.id)) {
                    (Some(left), Some(right)) => left == right,
                    _ => own.id.to_string() == reference.id.to_string(),
                }
        })
    }

    /// The model it stands for, looked up fresh; `None` for an address-only recipient, a
    /// recipient of another model type, and a model that no longer exists or is trashed (the
    /// PHP twin's `newQuery()->find()` applies the `SoftDeletes` scope, so `M` says what trashed
    /// is through [`SoftDeletable`](crate::SoftDeletable)). Rust has no runtime morph map, so
    /// name the type: `recipient.model::<User>().await?`.
    ///
    /// # Errors
    ///
    /// When the lookup fails.
    pub async fn model<M>(&self) -> Result<Option<M>>
    where
        M: package_toolkit_for_rust_laravel::database::SoftDeletable + Send + Sync + 'static,
        M::Key: Into<RefKey> + std::str::FromStr,
    {
        let Some(reference) = &self.recipient else {
            return Ok(None);
        };
        if reference.kind != M::META.morph {
            return Ok(None);
        }
        let text = match keys::parse(&reference.id) {
            Some(key) => keys::render(&key),
            None => match keys::host_key_text(&reference.id) {
                Some(text) => text,
                None => return Ok(None),
            },
        };
        let Ok(key) = text.parse::<M::Key>() else {
            return Ok(None);
        };
        Ok(package_toolkit_for_rust_laravel::database::query_without_trashed::<M>()
            .find(key)
            .await?)
    }

    /// A copy scoped to the campaign `campaign_uuid`. An unscoped recipient (or one already in
    /// this campaign) keeps its uuid; a recipient of ANOTHER campaign becomes a fresh one (new
    /// uuid, clean delivery state, model and meta kept), so adding it never moves the original.
    #[must_use]
    pub fn for_campaign(&self, campaign_uuid: &str) -> Self {
        if self
            .campaign_uuid
            .as_deref()
            .is_some_and(|own| !crate::campaign::same_uuid(own, campaign_uuid))
        {
            let mut fresh = Self::unchecked(
                laravel::str::uuid().to_string(),
                self.name.clone(),
                self.reachable_at.clone(),
                self.recipient.clone(),
            );
            fresh.meta.clone_from(&self.meta);
            fresh.campaign_uuid = Some(campaign_uuid.to_owned());
            return fresh;
        }
        let mut copy = self.clone();
        copy.campaign_uuid = Some(campaign_uuid.to_owned());
        copy
    }

    /// Scopes a list of recipients to one campaign (see [`for_campaign`](Self::for_campaign)).
    pub fn scope_all(recipients: impl IntoIterator<Item = Self>, campaign_uuid: &str) -> Vec<Self> {
        recipients
            .into_iter()
            .map(|recipient| recipient.for_campaign(campaign_uuid))
            .collect()
    }

    /// The PHP twin's `toArray()`.
    #[must_use]
    pub fn to_array(&self) -> Value {
        json!({
            "uuid": self.uuid,
            "name": self.name,
            "reachableAt": self.reachable_at,
            "hasBeenProcessed": self.has_been_processed,
            "errorOccured": self.error_occured,
            "errorMessage": self.error_message,
            "campaignUuid": self.campaign_uuid,
            "recipientType": self.recipient_type(),
            "recipientId": self.recipient_id(),
            "meta": self.meta,
        })
    }
}
