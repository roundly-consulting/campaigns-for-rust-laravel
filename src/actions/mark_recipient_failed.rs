//! Records a delivery that failed (the PHP `MarkRecipientFailedAction`).

use std::sync::Arc;

use crate::campaign::Campaign;
use crate::error::{CampaignsError, Result};
use crate::events::RecipientFailed;
use crate::recipient::CampaignRecipient;
use crate::store::CampaignStore;

/// Marks a recipient failed with the reason and fires `RecipientFailed`.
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
    /// listener failures.
    pub async fn execute(
        &self,
        campaign: &Campaign,
        mut recipient: CampaignRecipient,
        error: &str,
    ) -> Result<CampaignRecipient> {
        if !recipient.belongs_to(&campaign.uuid) {
            return Err(CampaignsError::RecipientNotFound {
                campaign: campaign.uuid.clone(),
                recipient: recipient.uuid,
            });
        }
        recipient.has_been_processed = false;
        recipient.error_occured = true;
        recipient.error_message = Some(error.to_owned());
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
