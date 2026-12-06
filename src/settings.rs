//! The send defaults: options-for-rust-laravel options seeded from the config (the PHP twin's
//! `Options\*` classes), and [`CampaignSettings`], the typed reader over them. A stored option
//! wins; forgetting it falls back to the config again.

use contacts_for_rust_laravel::ContactType;
use options_for_rust_laravel::{OptionEntry, OptionRegistry, Setting};
use serde::{Deserialize, Serialize};

use crate::config::CampaignsConfig;
use crate::error::Result;

/// The sender name used when a campaign is built without `from()` (option `campaigns.from-name`).
#[derive(Debug, Clone, Copy)]
pub struct DefaultFromName;

impl Setting for DefaultFromName {
    const KEY: &'static str = "DefaultFromName";
    type Value = String;

    fn default_value() -> Option<String> {
        Some(CampaignsConfig::current().from_name())
    }
}

/// The sender address used when a campaign is built without `from()` (option
/// `campaigns.from-address`).
#[derive(Debug, Clone, Copy)]
pub struct DefaultFromAddress;

impl Setting for DefaultFromAddress {
    const KEY: &'static str = "DefaultFromAddress";
    type Value = String;

    fn default_value() -> Option<String> {
        Some(CampaignsConfig::current().from_address())
    }
}

/// The channel `SendCampaignNotification` routes on (option `campaigns.channel`).
#[derive(Debug, Clone, Copy)]
pub struct DefaultChannel;

impl Setting for DefaultChannel {
    const KEY: &'static str = "DefaultChannel";
    type Value = String;

    fn default_value() -> Option<String> {
        Some(CampaignsConfig::current().notification_channel())
    }
}

/// The queue every delivery job runs on (option `campaigns.sending-queue`).
#[derive(Debug, Clone, Copy)]
pub struct DefaultSendingQueue;

impl Setting for DefaultSendingQueue {
    const KEY: &'static str = "DefaultSendingQueue";
    type Value = String;

    fn default_value() -> Option<String> {
        Some(CampaignsConfig::current().sending_queue())
    }
}

/// Whether contact-resolved recipients must be verified (option
/// `campaigns.only-verified-recipients`).
#[derive(Debug, Clone, Copy)]
pub struct OnlyVerifiedRecipients;

impl Setting for OnlyVerifiedRecipients {
    const KEY: &'static str = "OnlyVerifiedRecipients";
    type Value = bool;

    fn default_value() -> Option<bool> {
        Some(CampaignsConfig::current().only_verified().unwrap_or(false))
    }
}

/// The contact kind an owner is resolved through (option `campaigns.recipient-contact-type`).
#[derive(Debug, Clone, Copy)]
pub struct DefaultRecipientContactType;

impl Setting for DefaultRecipientContactType {
    const KEY: &'static str = "DefaultRecipientContactType";
    type Value = RecipientContactType;

    fn default_value() -> Option<RecipientContactType> {
        Some(RecipientContactType(
            CampaignsConfig::current()
                .recipient_contact_type()
                .unwrap_or(ContactType::Email),
        ))
    }
}

/// A contacts [`ContactType`] as an option value, stored as its backing value (`email`), like the
/// PHP twin's `EnumCast`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RecipientContactType(pub ContactType);

options_for_rust_laravel::option_enum!(RecipientContactType);

/// Registers every send-default option under its `campaigns.*` alias, as the PHP provider does.
pub(crate) fn register(registry: &OptionRegistry) {
    registry.register("campaigns.from-name", OptionEntry::of::<DefaultFromName>());
    registry.register("campaigns.from-address", OptionEntry::of::<DefaultFromAddress>());
    registry.register("campaigns.channel", OptionEntry::of::<DefaultChannel>());
    registry.register("campaigns.sending-queue", OptionEntry::of::<DefaultSendingQueue>());
    registry.register(
        "campaigns.only-verified-recipients",
        OptionEntry::of::<OnlyVerifiedRecipients>(),
    );
    registry.register(
        "campaigns.recipient-contact-type",
        OptionEntry::of::<DefaultRecipientContactType>(),
    );
}

/// The effective send defaults: the stored option, else the config (`campaigns().await?.settings()`).
#[derive(Debug, Clone, Copy, Default)]
pub struct CampaignSettings;

impl CampaignSettings {
    /// The default sender name.
    ///
    /// # Errors
    ///
    /// When the option can't be read.
    pub async fn from_name(&self) -> Result<String> {
        Ok(DefaultFromName::global().get().await?.unwrap_or_default())
    }

    /// The default sender address.
    ///
    /// # Errors
    ///
    /// When the option can't be read.
    pub async fn from_address(&self) -> Result<String> {
        Ok(DefaultFromAddress::global().get().await?.unwrap_or_default())
    }

    /// The channel `SendCampaignNotification` routes on.
    ///
    /// # Errors
    ///
    /// When the option can't be read.
    pub async fn notification_channel(&self) -> Result<String> {
        Ok(DefaultChannel::global().get().await?.unwrap_or_default())
    }

    /// The queue every delivery job runs on.
    ///
    /// # Errors
    ///
    /// When the option can't be read.
    pub async fn sending_queue(&self) -> Result<String> {
        Ok(DefaultSendingQueue::global().get().await?.unwrap_or_default())
    }

    /// Whether only verified contacts are resolved.
    ///
    /// # Errors
    ///
    /// When the option can't be read.
    pub async fn only_verified_recipients(&self) -> Result<bool> {
        Ok(OnlyVerifiedRecipients::global().get().await?.unwrap_or(false))
    }

    /// The contact kind an owner is resolved through.
    ///
    /// # Errors
    ///
    /// When the option can't be read.
    pub async fn default_recipient_contact_type(&self) -> Result<ContactType> {
        Ok(DefaultRecipientContactType::global()
            .get()
            .await?
            .map_or(ContactType::Email, |kind| kind.0))
    }
}
