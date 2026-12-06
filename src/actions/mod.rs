//! The package's use cases, one struct each with one `execute`. They take the store they work
//! on; [`CampaignsManager`](crate::CampaignsManager) resolves the configured one.

mod cancel_campaign;
mod change_campaign_status;
mod finish_campaign;
mod mark_recipient_failed;
mod mark_recipient_processed;
mod prepare_campaign;
mod start_campaign;

pub use cancel_campaign::CancelCampaign;
pub(crate) use change_campaign_status::{ChangeCampaignStatus, announce};
pub(crate) use finish_campaign::FinishCampaign;
pub use mark_recipient_failed::MarkRecipientFailed;
pub(crate) use mark_recipient_failed::stored_reason;
pub use mark_recipient_processed::MarkRecipientProcessed;
pub use prepare_campaign::PrepareCampaign;
pub use start_campaign::StartCampaign;
