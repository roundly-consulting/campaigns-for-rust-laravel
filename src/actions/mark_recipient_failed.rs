//! Records a delivery that failed (the PHP `MarkRecipientFailedAction`).

use std::sync::Arc;

use crate::campaign::Campaign;
use crate::error::{CampaignsError, Result};
use crate::events::RecipientFailed;
use crate::recipient::CampaignRecipient;
use crate::store::CampaignStore;

/// The longest failure reason stored, in bytes: a MySQL `text` column holds 65 535, and a
/// provider's error page can be longer.
pub(crate) const MAX_STORED_REASON: usize = 60_000;

/// `reason` cut to [`MAX_STORED_REASON`] bytes on a character boundary.
pub(crate) fn stored_reason(reason: &str) -> &str {
    let mut end = reason.len().min(MAX_STORED_REASON);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    &reason[..end]
}

/// Marks a recipient failed with the reason (stored up to 60 000 bytes; the event carries all of
/// it) and fires `RecipientFailed`.
pub struct MarkRecipientFailed {
    store: Arc<dyn CampaignStore>,
}

impl MarkRecipientFailed {
    /// The action on `store`.
    pub fn new(store: Arc<dyn CampaignStore>) -> Self {
        Self { store }
    }

    /// Marks `recipient` of `campaign` failed with `error`.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::RecipientNotFound`] for a recipient of another campaign; store and
    /// listener failures; [`NoApplication`](package_toolkit_for_rust_laravel::app::NoApplication)
    /// outside an application.
    pub async fn execute(
        &self,
        campaign: &Campaign,
        mut recipient: CampaignRecipient,
        error: &str,
    ) -> Result<CampaignRecipient> {
        package_toolkit_for_rust_laravel::app::ensure_running("MarkRecipientFailed::execute()")?;
        if !recipient.belongs_to(&campaign.uuid) {
            return Err(CampaignsError::RecipientNotFound {
                campaign: campaign.uuid.clone(),
                recipient: recipient.uuid,
            });
        }
        recipient.has_been_processed = false;
        recipient.error_occured = true;
        recipient.error_message = Some(stored_reason(error).to_owned());
        self.store
            .save_recipients(&campaign.uuid, std::slice::from_ref(&recipient))
            .await?;
        RecipientFailed {
            campaign: campaign.clone(),
            recipient: recipient.clone(),
            error: error.to_owned(),
        }
        .dispatch()
        .await?;
        Ok(recipient)
    }
}
