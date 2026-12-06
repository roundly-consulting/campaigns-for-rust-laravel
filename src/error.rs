//! The package's errors (the PHP `CampaignException` family and the builder's
//! `InvalidArgumentException`s), with the PHP twin's messages word for word.

use std::sync::Arc;

use contacts_for_rust_laravel::ContactsError;
use options_for_rust_laravel::OptionsError;
use package_toolkit_for_rust_laravel::config::ConfigError;

use crate::status::CampaignStatus;

/// Everything the package can fail with.
#[derive(Debug, Clone, thiserror::Error, laravel::errors::Status)]
pub enum CampaignsError {
    /// No campaign holds the uuid (the PHP `CampaignNotFound`).
    #[error("No campaign found for uuid [{uuid}].")]
    #[status(404)]
    CampaignNotFound {
        /// The uuid looked up.
        uuid: String,
    },

    /// Another campaign (live or trashed) already holds the uuid (the PHP
    /// `CampaignAlreadyExists`). Preparing never overwrites a campaign.
    #[error("A campaign with uuid [{uuid}] already exists; prepare the new campaign under its own uuid.")]
    #[status(409)]
    CampaignAlreadyExists {
        /// The taken uuid.
        uuid: String,
    },

    /// Only a Pending campaign starts (the PHP `InvalidCampaignTransition::cannotStart`).
    #[error("Campaign [{uuid}] is {}; only a Pending (prepared) campaign can start.", .status.as_str())]
    #[status(409)]
    CannotStart {
        /// The campaign.
        uuid: String,
        /// Its status.
        status: CampaignStatus,
    },

    /// The campaign is not (or no longer) in the status a transition requires, including when
    /// another process moved it first (the PHP `InvalidCampaignTransition::cannotMove`).
    #[error("Campaign [{uuid}] is {}; only a {} campaign can move to {}.", .status.as_str(), .from.as_str(), .to.as_str())]
    #[status(409)]
    CannotMove {
        /// The campaign.
        uuid: String,
        /// Its status now.
        status: CampaignStatus,
        /// The status it had to be in.
        from: CampaignStatus,
        /// The status it was moving to.
        to: CampaignStatus,
    },

    /// The recipient is not part of the campaign: unknown, or a recipient of another campaign
    /// (the PHP `RecipientNotFound`).
    #[error("No recipient [{recipient}] in campaign [{campaign}].")]
    #[status(404)]
    RecipientNotFound {
        /// The campaign's uuid.
        campaign: String,
        /// The recipient's uuid.
        recipient: String,
    },

    /// An address-based delivery job was given a model recipient without an address (the PHP
    /// `RecipientHasNoAddress`).
    #[error(
        "Recipient [{recipient}] has no reachableAt address to deliver to. Give it one, or set campaigns.process-recipient-job to a job that delivers to the model. In Rust: CampaignsServiceProvider::new().recipient_job::<J>()."
    )]
    #[status(422)]
    RecipientHasNoAddress {
        /// The recipient's uuid.
        recipient: String,
    },

    /// A recipient that names half a model (the PHP constructor's `InvalidArgumentException`).
    #[error("A model recipient needs both a recipientType and a recipientId.")]
    #[status(422)]
    HalfAModel,

    /// A recipient with neither an address nor a model.
    #[error("A recipient needs a reachableAt address unless it stands for a model.")]
    #[status(422)]
    NoAddress,

    /// A model recipient built from a model that has not been saved (or whose key this build
    /// can't store).
    #[error("A model recipient needs a saved model with an int or string key.")]
    #[status(422)]
    UnsavedModel,

    /// `SendCampaignNotification` ran without a registered notification.
    #[error(
        "Set the [campaigns.notification] config to a CampaignNotification class before using SendCampaignNotification. In Rust: CampaignsServiceProvider::new().notification::<N>()."
    )]
    NotificationNotConfigured,

    /// `SendCampaignNotification` was told to route on a channel `CampaignRoute` doesn't answer.
    #[error("Campaign notifications are routed on mail, sms, vonage or slack; [{channel}] is none of them.")]
    UnsupportedChannel {
        /// The channel the `campaigns.channel` option names.
        channel: String,
    },

    /// The registered notification has no message on the channel the recipient is routed on.
    #[error("The campaign notification has no message on the [{channel}] channel, so nothing was sent.")]
    NothingToSend {
        /// The channel.
        channel: String,
    },

    /// A Slack recipient address that is a URL, but not a Slack incoming-webhook URL: the worker
    /// would POST to wherever the (often user-entered) address points.
    #[error(
        "Slack recipient routes are channel names or https://hooks.slack.com/ webhook URLs; [{address}] is neither."
    )]
    #[status(422)]
    SlackWebhookRefused {
        /// The refused address.
        address: String,
    },

    /// `start()` queued the batch but could not store its id on the campaign, which other
    /// processes kept changing.
    #[error("Campaign [{uuid}] started batch [{batch}], but its id could not be stored on the campaign.")]
    BatchNotRecorded {
        /// The campaign.
        uuid: String,
        /// The batch's id.
        batch: String,
    },

    /// The database store was handed a campaign or recipient uuid that is not a UUID.
    #[error("The database campaign store keeps UUIDs only; [{uuid}] is not one.")]
    #[status(422)]
    NotAUuid {
        /// The refused value.
        uuid: String,
    },

    /// A model recipient whose key this build's `recipient_id` column can't store (see the
    /// `uuid-keys` / `ulid-keys` features).
    #[error("Recipient [{recipient}] stands for a model keyed [{key}], which the recipient_id column can't store.")]
    #[status(422)]
    UnsupportedKey {
        /// The recipient's uuid.
        recipient: String,
        /// The refused key.
        key: String,
    },

    /// The configuration is invalid.
    #[error("{0}")]
    InvalidConfiguration(ConfigError),

    /// A contacts read failed (an owner whose key contacts can't store, say).
    #[error(transparent)]
    Contacts(ContactsError),

    /// An options read or write failed.
    #[error(transparent)]
    Options(Arc<OptionsError>),

    /// A database, queue or framework failure.
    #[error("{0}")]
    Framework(laravel::Error),
}

impl From<laravel::Error> for CampaignsError {
    fn from(error: laravel::Error) -> Self {
        Self::lift(error)
    }
}

impl From<ConfigError> for CampaignsError {
    fn from(error: ConfigError) -> Self {
        Self::InvalidConfiguration(error)
    }
}

impl From<ContactsError> for CampaignsError {
    fn from(error: ContactsError) -> Self {
        match error {
            ContactsError::Framework(inner) => Self::lift(inner),
            other => Self::Contacts(other),
        }
    }
}

impl From<OptionsError> for CampaignsError {
    fn from(error: OptionsError) -> Self {
        match error {
            OptionsError::Framework(inner) => Self::lift(inner),
            other => Self::Options(Arc::new(other)),
        }
    }
}

impl CampaignsError {
    /// The error as it is, when a framework error wraps one.
    #[must_use]
    pub fn lift(error: laravel::Error) -> Self {
        error.downcast_ref::<Self>().cloned().unwrap_or(Self::Framework(error))
    }
}

/// The package's result.
pub type Result<T, E = CampaignsError> = std::result::Result<T, E>;
