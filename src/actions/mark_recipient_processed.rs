//! Records a delivery that got through (the PHP `MarkRecipientProcessedAction`).

use std::sync::Arc;

use crate::campaign::Campaign;
use crate::error::{CampaignsError, Result};
use crate::events::RecipientProcessed;
use crate::recipient::CampaignRecipient;
use crate::store::CampaignStore;

/// Marks a recipient processed (clearing any earlier failure) and fires `RecipientProcessed`.
pub struct MarkRecipientProcessed {
    store: Arc<dyn CampaignStore>,
}

impl MarkRecipientProcessed {
    /// The action on `store`.
    pub fn new(store: Arc<dyn CampaignStore>) -> Self {
        Self { store }
    }

    /// Marks `recipient` of `campaign` processed.
    ///
    /// # Errors
    ///
    /// [`CampaignsError::RecipientNotFound`] for a recipient of another campaign; store and
    /// listener failures; [`NoApplication`](package_toolkit_for_rust_laravel::app::NoApplication)
    /// outside an application.
    pub async fn execute(&self, campaign: &Campaign, mut recipient: CampaignRecipient) -> Result<CampaignRecipient> {
        package_toolkit_for_rust_laravel::app::ensure_running("MarkRecipientProcessed::execute()")?;
        if !recipient.belongs_to(&campaign.uuid) {
            return Err(CampaignsError::RecipientNotFound {
                campaign: campaign.uuid.clone(),
                recipient: recipient.uuid,
            });
        }
        recipient.has_been_processed = true;
        recipient.error_occured = false;
        recipient.error_message = None;
        self.store
            .save_recipients(&campaign.uuid, std::slice::from_ref(&recipient))
            .await?;
        RecipientProcessed {
            campaign: campaign.clone(),
            recipient: recipient.clone(),
        }
        .dispatch()
        .await?;
        Ok(recipient)
    }
}
