//! Bulk email and notification campaigns for Laravel Rust, the twin of `campaigns-for-laravel`.
//!
//! Build a campaign, add recipients (addresses, contacts, contact owners or host models),
//! prepare it and start it: one queued job per recipient runs in a single job batch, progress is
//! counted live from the recipients, and the campaign ends Completed (or Failed when nothing got
//! through) once the batch finished. Every status change fires an event.
//!
//! The public API comes in three layers that run the same code:
//!
//! - [`campaigns()`]: the facade stand-in, resolving the [`CampaignsApi`] contract from the
//!   container (a test can swap in [`CampaignsFake`]), with the builder and handles on top;
//! - [`CampaignsManager`]: the contract's implementation, for dependency injection;
//! - [`actions`]: the use cases themselves.
//!
//! ```ignore
//! let campaign = campaigns()
//!     .await?
//!     .create("Spring sale", "<p>Everything is 20% off.</p>")
//!     .from_named("news@shop.test", "Shop")
//!     .to("ann@example.com")
//!     .dispatch()
//!     .await?;
//! ```

pub mod actions;
mod batches;
mod campaign;
mod commands;
mod config;
mod contract;
mod error;
pub mod events;
mod fake;
mod handle;
mod jobs;
mod keys;
mod manager;
pub mod models;
mod notification;
mod owner;
mod pending;
mod provider;
mod recipient;
mod registry;
mod resolver;
pub mod settings;
mod status;
pub mod store;

pub use campaign::{Campaign, CampaignProgress};
pub use config::{CampaignsConfig, StoreKind};
pub use contract::CampaignsApi;
pub use enums_for_rust_laravel::Helpers;
pub use error::{CampaignsError, Result};
pub use fake::{CampaignsFake, RecipientMatch};
pub use handle::{CampaignHandle, Campaigns, campaigns};
pub use jobs::{ProcessesCampaignRecipient, SendCampaignEmail, SendCampaignNotification};
pub use keys::{RecipientId, recipient_key_type};
pub use manager::CampaignsManager;
pub use notification::{CampaignNotification, CampaignRoute};
pub use owner::CampaignOwner;
pub use package_toolkit_for_rust_laravel::async_trait;
/// The host-model soft-delete hook every [`CampaignOwner`] and every `recipient.model::<M>()` type
/// implements (`impl SoftDeletable for User {}`).
pub use package_toolkit_for_rust_laravel::database::SoftDeletable;
pub use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
pub use pending::PendingCampaign;
pub use provider::CampaignsServiceProvider;
pub use recipient::CampaignRecipient;
pub use registry::CampaignsRegistry;
pub use settings::CampaignSettings;
pub use status::CampaignStatus;
pub use store::{CampaignStore, DatabaseCampaignStore, InMemoryCampaignStore, RecipientCounts};
