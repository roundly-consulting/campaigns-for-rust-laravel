//! The `campaigns:*` console commands, with the PHP twin's names, arguments, options and output.

use laravel::console::{Console, command};

use crate::campaign::{Campaign, minutes, php_float};
use crate::error::CampaignsError;
use crate::handle::campaigns;
use crate::status::CampaignStatus;

/// The list command's columns.
pub(crate) const HEADERS: [&str; 7] = [
    "ID",
    "Subject",
    "Sender",
    "Status",
    "Progress",
    "Started at",
    "Ended at",
];

/// One `campaigns:list` row.
pub(crate) fn row(campaign: &Campaign) -> [String; 7] {
    let progress = &campaign.progress;
    [
        campaign.uuid.clone(),
        campaign.subject.clone(),
        format!("{} ({})", campaign.from_name, campaign.from_address),
        progress.status.as_str().to_owned(),
        format!(
            "{}% ({} sent, {} failed, {} to be sent of {})",
            php_float(progress.percentage()),
            progress.sent,
            progress.failed,
            progress.remaining(),
            progress.total
        ),
        campaign.started_at.map_or_else(|| "N/A".to_owned(), minutes),
        campaign.ended_at.map_or_else(|| "N/A".to_owned(), minutes),
    ]
}

/// PHP's `(int)` cast of an option: its leading integer, `0` for none, never negative here.
fn php_int(value: &str) -> usize {
    let value = value.trim_start();
    let digits: String = value
        .strip_prefix('+')
        .unwrap_or(value)
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    if value.starts_with('-') {
        return 0;
    }
    if digits.is_empty() {
        return 0;
    }
    digits.parse().unwrap_or(usize::MAX)
}

/// List campaigns and progress.
#[command("campaigns:list")]
pub async fn list(
    /// How many campaigns to skip.
    #[arg(long, default_value = "0")]
    offset: String,
    /// How many campaigns to list.
    #[arg(long, default_value = "10")]
    limit: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let rows: Vec<[String; 7]> = campaigns()
        .await?
        .all(php_int(&offset), php_int(&limit))
        .await?
        .iter()
        .map(row)
        .collect();
    console.table(HEADERS, rows);
    Ok(0)
}

/// Cancel a running campaign and its batch.
#[command("campaigns:cancel")]
pub async fn cancel(
    /// The campaign's uuid.
    uuid: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let campaign = match campaigns().await?.cancel(&uuid).await {
        Ok(campaign) => campaign,
        Err(error @ CampaignsError::CampaignNotFound { .. }) => {
            console.error(error.to_string());
            return Ok(1);
        }
        Err(error) => return Err(error.into()),
    };
    if campaign.progress.status != CampaignStatus::Canceled {
        console.warn(format!(
            "Campaign [{uuid}] already ended ({}); nothing to cancel.",
            campaign.progress.status.as_str()
        ));
        return Ok(0);
    }
    console.info(format!("Campaign [{uuid}] cancelled."));
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_cast_like_php() {
        assert_eq!(php_int("10"), 10);
        assert_eq!(php_int(" 3abc"), 3);
        assert_eq!(php_int("abc"), 0);
        assert_eq!(php_int("-4"), 0);
        assert_eq!(php_int("+2"), 2);
    }
}
