//! The package's events, with the PHP twin's names and payloads. They are dispatched at once,
//! like the PHP events.

use laravel::event::Event;

use crate::campaign::Campaign;
use crate::models::{CampaignRecipientRecord, CampaignRecord};
use crate::recipient::CampaignRecipient;

/// A campaign was prepared (it is Pending).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct CampaignPrepared {
    /// The campaign.
    pub campaign: Campaign,
}

/// A campaign started sending (it is Processing).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct CampaignStarted {
    /// The campaign.
    pub campaign: Campaign,
}

/// A campaign finished with at least one delivery through (or nobody to send to).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct CampaignCompleted {
    /// The campaign.
    pub campaign: Campaign,
}

/// A campaign finished with every delivery failed.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct CampaignFailed {
    /// The campaign.
    pub campaign: Campaign,
}

/// A campaign was cancelled.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct CampaignCancelled {
    /// The campaign.
    pub campaign: Campaign,
}

/// A delivery got through.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct RecipientProcessed {
    /// The campaign.
    pub campaign: Campaign,
    /// The recipient.
    pub recipient: CampaignRecipient,
}

/// A delivery failed.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct RecipientFailed {
    /// The campaign.
    pub campaign: Campaign,
    /// The recipient.
    pub recipient: CampaignRecipient,
    /// Why it failed.
    pub error: String,
}

/// A campaign row was trashed ([`CampaignRecord::trash`]; PHP's soft `delete()`).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct CampaignTrashed {
    /// The row, as trashed.
    pub record: CampaignRecord,
}

/// A trashed campaign row was restored ([`CampaignRecord::restore`]).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct CampaignRestored {
    /// The row, as restored.
    pub record: CampaignRecord,
}

/// A recipient row was trashed ([`CampaignRecipientRecord::trash`]).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct RecipientTrashed {
    /// The row, as trashed.
    pub record: CampaignRecipientRecord,
}

/// A trashed recipient row was restored ([`CampaignRecipientRecord::restore`]).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct RecipientRestored {
    /// The row, as restored.
    pub record: CampaignRecipientRecord,
}
