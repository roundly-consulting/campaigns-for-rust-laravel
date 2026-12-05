//! The campaign lifecycle status, with the PHP twin's values.

use enums_for_rust_laravel::Helpers;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

/// Where a campaign stands: `Created → Pending → Processing → Completed | Failed | Canceled`. The
/// stored value is the case name (`"Pending"`), as in PHP.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Enum, Helpers)]
pub enum CampaignStatus {
    /// Built, not stored yet.
    #[default]
    Created,
    /// Stored with its recipients; nothing sent yet.
    Pending,
    /// Sending.
    Processing,
    /// Every delivery job ran (some may have failed).
    Completed,
    /// Every delivery job ran and not one delivery got through.
    Failed,
    /// Cancelled.
    Canceled,
}

impl CampaignStatus {
    /// Every status, in declaration order.
    pub const ALL: [Self; 6] = [
        Self::Created,
        Self::Pending,
        Self::Processing,
        Self::Completed,
        Self::Failed,
        Self::Canceled,
    ];

    /// The stored value (`Created`, `Pending`, …).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Created => "Created",
            Self::Pending => "Pending",
            Self::Processing => "Processing",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
            Self::Canceled => "Canceled",
        }
    }

    /// The status for a stored value.
    #[must_use]
    pub fn from_value(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|status| status.as_str() == value)
    }

    /// Whether the status is an end state no further work changes (Completed, Failed, Canceled).
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Canceled)
    }
}

impl std::fmt::Display for CampaignStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}
