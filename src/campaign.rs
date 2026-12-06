//! The campaign value objects: [`Campaign`] and its [`CampaignProgress`].

use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::status::CampaignStatus;

/// A campaign: its content, sender, progress, timestamps and job batch. A plain value: changing
/// one changes nothing until a store saves it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Campaign {
    /// The campaign's uuid (its identity in every store).
    pub uuid: String,
    /// The subject.
    pub subject: String,
    /// The HTML content.
    pub content: String,
    /// The sender's name; blank keeps the mailer's own.
    pub from_name: String,
    /// The sender's address; blank keeps the mailer's `MAIL_FROM_*`.
    pub from_address: String,
    /// Where the campaign stands.
    pub progress: CampaignProgress,
    /// When it started sending.
    pub started_at: Option<Timestamp>,
    /// When it reached a terminal status.
    pub ended_at: Option<Timestamp>,
    /// Its job batch's id, once it started sending.
    pub batch: Option<String>,
}

impl Campaign {
    /// A campaign in its initial state (Created, no progress, no timestamps, no batch).
    pub fn new(
        uuid: impl Into<String>,
        subject: impl Into<String>,
        content: impl Into<String>,
        from_name: impl Into<String>,
        from_address: impl Into<String>,
    ) -> Self {
        Self {
            uuid: normalise_uuid(uuid.into()),
            subject: subject.into(),
            content: content.into(),
            from_name: from_name.into(),
            from_address: from_address.into(),
            progress: CampaignProgress::default(),
            started_at: None,
            ended_at: None,
            batch: None,
        }
    }

    /// The PHP twin's `toArray()`: camelCase keys, the progress array, ISO 8601 timestamps in the
    /// application's timezone.
    #[must_use]
    pub fn to_array(&self) -> Value {
        json!({
            "uuid": self.uuid,
            "subject": self.subject,
            "content": self.content,
            "fromName": self.from_name,
            "fromAddress": self.from_address,
            "progress": self.progress.to_array(),
            "startedAt": self.started_at.map(iso8601),
            "endedAt": self.ended_at.map(iso8601),
            "batch": self.batch,
        })
    }
}

/// Where a campaign stands: `total` recipients, of which `sent` were delivered, `failed` failed
/// (recorded as failed by their job, or their job failed outright) and `pending` have no outcome
/// yet. A failed delivery is never counted as sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CampaignProgress {
    /// The lifecycle status.
    pub status: CampaignStatus,
    /// Deliveries that got through.
    pub sent: u64,
    /// Recipients with no outcome yet.
    pub pending: u64,
    /// Every recipient.
    pub total: u64,
    /// Deliveries that failed.
    pub failed: u64,
}

impl CampaignProgress {
    /// A progress in `status` with no counts.
    #[must_use]
    pub fn with_status(status: CampaignStatus) -> Self {
        Self {
            status,
            ..Self::default()
        }
    }

    /// The share of recipients delivered so far (failures excluded), 0–100, rounded to two
    /// places as PHP's `round()` does.
    #[must_use]
    pub fn percentage(&self) -> f64 {
        if self.total == 0 {
            return 0.0;
        }
        #[allow(clippy::cast_precision_loss)] // counts far below 2^53
        let share = (self.sent as f64 / self.total as f64) * 100.0;
        php_round(share, 2)
    }

    /// Whether the campaign reached a terminal status.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.status.is_terminal()
    }

    /// Whether the campaign is sending.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.status == CampaignStatus::Processing
    }

    /// Recipients with no outcome yet (neither sent nor failed), never negative.
    #[must_use]
    pub const fn remaining(&self) -> u64 {
        self.total.saturating_sub(self.sent).saturating_sub(self.failed)
    }

    /// The PHP twin's `toArray()`.
    #[must_use]
    pub fn to_array(&self) -> Value {
        json!({
            "status": self.status.as_str(),
            "sent": self.sent,
            "failed": self.failed,
            "pending": self.pending,
            "total": self.total,
            "remaining": self.remaining(),
            "percentage": self.percentage(),
        })
    }
}

/// A UUID-shaped value (`8-4-4-4-12` hex) in lower case, as every store keeps it; anything
/// else as it is.
pub(crate) fn normalise_uuid(value: String) -> String {
    if crate::store::uuid_of(&value).is_some() && value.bytes().any(|byte| byte.is_ascii_uppercase()) {
        value.to_ascii_lowercase()
    } else {
        value
    }
}

/// Whether two campaign or recipient uuids name the same one (UUIDs compare case-insensitively).
pub(crate) fn same_uuid(left: &str, right: &str) -> bool {
    left == right || (crate::store::uuid_of(left).is_some() && left.eq_ignore_ascii_case(right))
}

/// The application's clock, or the system clock outside an application.
pub(crate) fn now() -> Timestamp {
    if laravel::context::Context::current().is_some() {
        laravel::now().timestamp()
    } else {
        Timestamp::now()
    }
}

/// `timestamp` as Carbon's `toIso8601String()` in the application's timezone
/// (`2026-01-02T03:04:05+00:00`).
pub(crate) fn iso8601(timestamp: Timestamp) -> String {
    timestamp
        .to_zoned_datetime(app_timezone())
        .strftime("%Y-%m-%dT%H:%M:%S%:z")
        .to_string()
}

/// `timestamp` as `Y-m-d H:i` in the application's timezone (the list command's columns).
pub(crate) fn minutes(timestamp: Timestamp) -> String {
    timestamp
        .to_zoned_datetime(app_timezone())
        .strftime("%Y-%m-%d %H:%M")
        .to_string()
}

fn app_timezone() -> laravel::time::tz::TimeZone {
    if laravel::context::Context::current().is_some() {
        laravel::now().time_zone().clone()
    } else {
        laravel::time::tz::TimeZone::UTC
    }
}

/// PHP 8.4's `round($value, $places)` (half away from zero, with its edge-case check), so a
/// percentage such as 4.995 reads 5 in both languages.
pub(crate) fn php_round(value: f64, places: i32) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return value;
    }
    let exponent = 10_f64.powi(places.abs());
    let scaled = |value: f64| if places > 0 { value * exponent } else { value / exponent };
    let unscaled = |value: f64| if places > 0 { value / exponent } else { value * exponent };

    let (mut integral, next) = if value >= 0.0 {
        let integral = scaled(value).floor();
        (integral, integral + 1.0)
    } else {
        let integral = scaled(value).ceil();
        (integral, integral - 1.0)
    };
    #[allow(clippy::float_cmp)] // PHP compares the exact doubles
    if unscaled(next) == value {
        integral = next;
    }
    if integral.abs() >= 1e16 {
        return value;
    }
    let edge = unscaled(integral + 0.5_f64.copysign(integral)).abs();
    if value.abs() >= edge {
        integral += 1.0_f64.copysign(integral);
    }
    unscaled(integral)
}

/// A float as PHP's string conversion prints it (`30.3`, `100`, `0`).
pub(crate) fn php_float(value: f64) -> String {
    format!("{value}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn php_rounding() {
        assert!((php_round(4.995, 2) - 5.0).abs() < f64::EPSILON);
        assert!((php_round(0.285, 2) - 0.29).abs() < f64::EPSILON);
        assert!((php_round(-1.005, 2) - -1.01).abs() < f64::EPSILON);
        assert!((php_round(1e17, 2) - 1e17).abs() < f64::EPSILON);
        assert!((php_round(12.5, -1) - 10.0).abs() < f64::EPSILON);
        assert!(php_round(f64::NAN, 2).is_nan());
        assert_eq!(php_float(100.0), "100");
        assert_eq!(php_float(30.3), "30.3");
    }
}
