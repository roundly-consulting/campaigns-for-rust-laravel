//! The package's tables: `campaigns` and `campaign_recipients`.

mod campaign_recipient_record;
mod campaign_record;

pub use campaign_recipient_record::{CampaignRecipientRecord, CampaignRecipientRecordFactory};
pub use campaign_record::{CampaignRecord, CampaignRecordFactory};
