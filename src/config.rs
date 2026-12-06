//! The package settings (`CAMPAIGNS_*`), the PHP twin's `config/campaigns.php` with its strict
//! readers: a setting that is not set (absent or blank, like a host's `KEY=`) takes its default,
//! anything else unusable fails the boot naming the key.

use contacts_for_rust_laravel::ContactType;
use laravel::config::Section;
use laravel::context::Context;
use package_toolkit_for_rust_laravel::config::ConfigError;

use crate::keys;

/// The package's settings, read from the environment. Code-only parts (a custom store, the
/// delivery job, the notification) are registered on
/// [`CampaignsServiceProvider`](crate::CampaignsServiceProvider).
#[derive(Clone, Debug, Section)]
pub struct CampaignsConfig {
    /// Run the package migrations (`CAMPAIGNS_RUN_MIGRATIONS`); off when the host copies them.
    #[env("CAMPAIGNS_RUN_MIGRATIONS", default = true)]
    pub run_migrations: bool,

    /// Where campaigns are kept (`CAMPAIGNS_STORE`): `memory` (default) or `database`. The PHP
    /// class names (`…\InMemoryCampaignStore`, `…\DatabaseCampaignStore`) are accepted too.
    #[env("CAMPAIGNS_STORE", default = "")]
    pub store: String,

    /// The default sender name (`CAMPAIGNS_FROM_NAME`); blank keeps the mailer's own.
    #[env("CAMPAIGNS_FROM_NAME", default = "")]
    pub from_name: String,

    /// The default sender address (`CAMPAIGNS_FROM_ADDRESS`); blank keeps `MAIL_FROM_ADDRESS`.
    #[env("CAMPAIGNS_FROM_ADDRESS", default = "")]
    pub from_address: String,

    /// Skip owners and contacts without a verified contact (`CAMPAIGNS_ONLY_VERIFIED`):
    /// `true`/`1`/`on`/`yes` or `false`/`0`/`off`/`no`; blank is off.
    #[env("CAMPAIGNS_ONLY_VERIFIED", default = "")]
    pub only_verified: String,

    /// The contact kind an owner is resolved through (`CAMPAIGNS_RECIPIENT_CONTACT_TYPE`, a
    /// contacts `ContactType` value); blank is `email`.
    #[env("CAMPAIGNS_RECIPIENT_CONTACT_TYPE", default = "")]
    pub recipient_contact_type: String,

    /// The key type of recipient models (`CAMPAIGNS_RECIPIENT_KEY_TYPE`): `bigint`, `uuid` or
    /// `ulid`, and it must be the one this build stores (the `uuid-keys` / `ulid-keys` feature).
    #[env("CAMPAIGNS_RECIPIENT_KEY_TYPE", default = "")]
    pub recipient_key_type: String,

    /// The queue every delivery job runs on (`CAMPAIGNS_SENDING_QUEUE`); blank is `default`.
    #[env("CAMPAIGNS_SENDING_QUEUE", default = "")]
    pub sending_queue: String,

    /// The channel `SendCampaignNotification` routes on (`CAMPAIGNS_NOTIFICATION_CHANNEL`); blank
    /// is `mail`.
    #[env("CAMPAIGNS_NOTIFICATION_CHANNEL", default = "")]
    pub notification_channel: String,
}

/// Which shipped store `CAMPAIGNS_STORE` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreKind {
    /// The per-context in-memory store.
    Memory,
    /// The database store.
    Database,
}

impl CampaignsConfig {
    /// The running application's settings; the defaults outside one.
    #[must_use]
    pub fn current() -> Self {
        Context::current()
            .and_then(|_| laravel::config().get::<Self>().cloned())
            .unwrap_or_default()
    }

    /// The store `CAMPAIGNS_STORE` names.
    ///
    /// # Errors
    ///
    /// Anything but `memory`, `database` or the PHP class names.
    pub fn store_kind(&self) -> Result<StoreKind, ConfigError> {
        let value = self.store.trim();
        match value {
            "" | "memory" => Ok(StoreKind::Memory),
            "database" => Ok(StoreKind::Database),
            _ if class_named(value, "InMemoryCampaignStore") => Ok(StoreKind::Memory),
            _ if class_named(value, "DatabaseCampaignStore") => Ok(StoreKind::Database),
            _ => Err(ConfigError::invalid(
                "campaigns.store",
                value,
                "expected memory or database (a custom store is registered on the provider)",
            )),
        }
    }

    /// The default sender name; `""` (keep the mailer's) when not set.
    #[must_use]
    pub fn from_name(&self) -> String {
        sender(&self.from_name)
    }

    /// The default sender address; `""` (keep the mailer's) when not set.
    #[must_use]
    pub fn from_address(&self) -> String {
        sender(&self.from_address)
    }

    /// Whether only verified contacts are resolved.
    ///
    /// # Errors
    ///
    /// A value that is not one of PHP's boolean words.
    pub fn only_verified(&self) -> Result<bool, ConfigError> {
        let value = self.only_verified.trim().to_lowercase();
        match value.as_str() {
            "" | "false" | "0" | "off" | "no" => Ok(false),
            "true" | "1" | "on" | "yes" => Ok(true),
            _ => Err(ConfigError::invalid(
                "campaigns.recipients.only-verified",
                &self.only_verified,
                "expected true/1/on/yes or false/0/off/no",
            )),
        }
    }

    /// The contact kind an owner is resolved through.
    ///
    /// # Errors
    ///
    /// A value that is not a `ContactType`.
    pub fn recipient_contact_type(&self) -> Result<ContactType, ConfigError> {
        if self.recipient_contact_type.trim().is_empty() {
            return Ok(ContactType::Email);
        }
        ContactType::ALL
            .into_iter()
            .find(|kind| kind.as_str() == self.recipient_contact_type)
            .ok_or_else(|| {
                ConfigError::not_one_of(
                    "campaigns.recipients.contact-type",
                    &self.recipient_contact_type,
                    &ContactType::ALL.map(ContactType::as_str),
                )
            })
    }

    /// The recipient key type, checked against the one this build stores.
    ///
    /// # Errors
    ///
    /// Anything but `bigint`, `uuid` or `ulid`, or a type this build doesn't store.
    pub fn recipient_key_type(&self) -> Result<&'static str, ConfigError> {
        let value = match self.recipient_key_type.trim() {
            "" => "bigint",
            value => value,
        };
        let known = ["bigint", "uuid", "ulid"];
        let Some(known) = known.into_iter().find(|known| *known == value) else {
            return Err(ConfigError::not_one_of(
                "campaigns.recipients.key-type",
                value,
                &["bigint", "uuid", "ulid"],
            ));
        };
        if known != keys::recipient_key_type() {
            return Err(ConfigError::invalid(
                "campaigns.recipients.key-type",
                value,
                format!(
                    "expected {}, the type this build stores (enable the `uuid-keys` or `ulid-keys` feature for another)",
                    keys::recipient_key_type()
                ),
            ));
        }
        Ok(known)
    }

    /// The queue every delivery job runs on; `default` when not set.
    #[must_use]
    pub fn sending_queue(&self) -> String {
        or_default(&self.sending_queue, "default")
    }

    /// The channel `SendCampaignNotification` routes on; `mail` when not set.
    #[must_use]
    pub fn notification_channel(&self) -> String {
        or_default(&self.notification_channel, "mail")
    }

    /// Checks every setting, as the PHP twin's strict readers do one by one.
    ///
    /// # Errors
    ///
    /// The first unusable setting.
    pub fn validate(&self) -> Result<(), ConfigError> {
        self.store_kind()?;
        self.only_verified()?;
        self.recipient_contact_type()?;
        self.recipient_key_type()?;
        let channel = self.notification_channel();
        if !crate::notification::CHANNELS.contains(&channel.as_str()) {
            return Err(ConfigError::not_one_of(
                "campaigns.notification-channel",
                &channel,
                &crate::notification::CHANNELS,
            ));
        }
        Ok(())
    }
}

fn class_named(value: &str, basename: &str) -> bool {
    value.trim_start_matches('\\') == format!("RoundlyConsulting\\Campaigns\\Stores\\{basename}")
}

/// A sender field: any string; not set (blank) is `""`, meaning "the mailer's own".
fn sender(value: &str) -> String {
    if value.trim().is_empty() {
        String::new()
    } else {
        value.to_owned()
    }
}

fn or_default(value: &str, default: &str) -> String {
    if value.trim().is_empty() {
        default.to_owned()
    } else {
        value.to_owned()
    }
}
