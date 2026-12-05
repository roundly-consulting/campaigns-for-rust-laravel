//! The service provider.

use std::sync::{Arc, Mutex, PoisonError};

use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;
use options_for_rust_laravel::OptionRegistry;
use package_toolkit_for_rust_laravel::reference::RefKey;

use crate::config::CampaignsConfig;
use crate::contract::CampaignsApi;
use crate::error::CampaignsError;
use crate::jobs::ProcessesCampaignRecipient;
use crate::manager::CampaignsManager;
use crate::notification::CampaignNotification;
use crate::owner::CampaignOwner;
use crate::registry::CampaignsRegistry;
use crate::store::CampaignStore;

laravel::db::migrations!(fn migrations = "database/migrations");

/// Registers the package: its config, migrations, commands, send-default options and API. The
/// PHP twin's class-string config keys are registered here in code.
///
/// ```ignore
/// providers.add(
///     CampaignsServiceProvider::new()
///         .recipient_job::<SendCampaignNotification>()
///         .notification::<Newsletter>()
///         .owner::<User>(),
/// );
/// ```
#[derive(Debug, Clone, Default)]
pub struct CampaignsServiceProvider {
    registry: Arc<Mutex<CampaignsRegistry>>,
}

impl CampaignsServiceProvider {
    /// The provider with the shipped defaults: the configured store, `SendCampaignEmail`, no
    /// notification.
    pub fn new() -> Self {
        Self::default()
    }

    fn with(self, change: impl FnOnce(&mut CampaignsRegistry)) -> Self {
        change(&mut self.registry.lock().unwrap_or_else(PoisonError::into_inner));
        self
    }

    /// Keeps campaigns in `store` instead of the one `CAMPAIGNS_STORE` names (the PHP
    /// `campaigns.store` class).
    #[must_use]
    pub fn store(self, store: impl CampaignStore + 'static) -> Self {
        let store: Arc<dyn CampaignStore> = Arc::new(store);
        self.with(|registry| registry.set_store(store))
    }

    /// Delivers each recipient with `J` instead of `SendCampaignEmail` (the PHP
    /// `campaigns.process-recipient-job`).
    #[must_use]
    pub fn recipient_job<J: ProcessesCampaignRecipient>(self) -> Self {
        self.with(CampaignsRegistry::set_job::<J>)
    }

    /// The notification `SendCampaignNotification` sends (the PHP `campaigns.notification`).
    #[must_use]
    pub fn notification<N: CampaignNotification>(self) -> Self {
        self.with(CampaignsRegistry::set_notification::<N>)
    }

    /// Registers a contact owner model, so a recipient resolved from one of its contacts is
    /// named after it.
    #[must_use]
    pub fn owner<M>(self) -> Self
    where
        M: CampaignOwner,
        M::Key: Into<RefKey> + std::str::FromStr,
    {
        self.with(|registry| registry.add_owner::<M>())
    }

    fn registry(&self) -> CampaignsRegistry {
        self.registry.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl ServiceProvider for CampaignsServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        package_toolkit_for_rust_laravel::configure(config, env);
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.instance(self.registry());
        app.instance_as(Arc::new(CampaignsManager) as Arc<dyn CampaignsApi>);
        app.discover(env!("CARGO_CRATE_NAME"));
        if app.config().section::<CampaignsConfig>().run_migrations {
            app.migrations().add(migrations());
        }
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        app.config()
            .section::<CampaignsConfig>()
            .validate()
            .map_err(CampaignsError::from)?;
        if let Ok(options) = app.resolve::<OptionRegistry>().await {
            crate::settings::register(&options);
        }
        Ok(())
    }
}
