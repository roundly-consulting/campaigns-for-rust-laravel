//! A campaign's job batch and its live progress (the PHP `CampaignBatches`).

use laravel::queue::{self, Batch, BatchId};

use crate::campaign::Campaign;
use crate::error::Result;
use crate::store::CampaignStore;

/// The campaign's batch; `None` before it started sending or once the batch was pruned.
pub(crate) async fn find(campaign: &Campaign) -> Result<Option<Batch>> {
    // Batches live in the application's queue tables: outside one there is none to read.
    let Some(id) = campaign
        .batch
        .as_deref()
        .and_then(|id| id.parse::<BatchId>().ok())
        .filter(|_| package_toolkit_for_rust_laravel::app::is_running())
    else {
        return Ok(None);
    };
    Ok(queue::find_batch(id).await?)
}

/// Recomputes the campaign's progress from its recipients (and its batch): `sent` counts
/// recipients marked processed, `failed` those marked failed plus jobs that failed outright,
/// never more than what is left. A store without per-recipient rows falls back to the batch.
pub(crate) async fn sync_progress(mut campaign: Campaign, store: &dyn CampaignStore) -> Result<Campaign> {
    let batch = find(&campaign).await?;
    let counts = store.count_recipients(&campaign.uuid).await?;
    let progress = &mut campaign.progress;
    match &batch {
        Some(batch) if counts.total == 0 && batch.total_jobs() > 0 => {
            progress.total = batch.total_jobs();
            progress.sent = batch.processed_jobs();
            progress.failed = batch.failed_jobs();
        }
        _ => {
            progress.total = counts.total;
            progress.sent = counts.processed;
            // A retried job can leave the batch's failed count behind; never exceed what is left.
            let batch_failed = batch.as_ref().map_or(0, Batch::failed_jobs);
            progress.failed = (counts.failed + batch_failed).min(counts.total.saturating_sub(counts.processed));
        }
    }
    progress.pending = progress.remaining();
    Ok(campaign)
}

/// The campaign as it reads now: a live one's progress recomputed, a finished one as stored.
pub(crate) async fn live(campaign: Campaign, store: &dyn CampaignStore) -> Result<Campaign> {
    if campaign.progress.is_complete() {
        return Ok(campaign);
    }
    sync_progress(campaign, store).await
}
