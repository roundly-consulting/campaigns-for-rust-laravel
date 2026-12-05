//! What the provider registers in code: a custom store, the delivery job, the notification and
//! the contact owners (the PHP twin's class-string config keys, which Rust can't instantiate).

use std::collections::BTreeMap;
use std::fmt;
use std::pin::Pin;
use std::sync::{Arc, RwLock};

use laravel::queue::PendingChain;
use package_toolkit_for_rust_laravel::reference::RefKey;

use crate::campaign::Campaign;
use crate::jobs::{ProcessesCampaignRecipient, SendCampaignEmail};
use crate::notification::{CampaignNotification, CampaignRoute};
use crate::owner::CampaignOwner;
use crate::recipient::CampaignRecipient;
use crate::store::CampaignStore;

type Boxed<T> = Pin<Box<dyn Future<Output = laravel::Result<T>> + Send>>;
type JobFactory = Arc<dyn Fn(Campaign, CampaignRecipient) -> PendingChain + Send + Sync>;
type NotificationSender = Arc<dyn Fn(Campaign, CampaignRecipient, CampaignRoute) -> Boxed<()> + Send + Sync>;
type OwnerName = Arc<dyn Fn(RefKey) -> Boxed<Option<String>> + Send + Sync>;

/// The code-registered parts, one per application.
#[derive(Clone, Default)]
pub struct CampaignsRegistry {
    store: Option<Arc<dyn CampaignStore>>,
    job: Option<(&'static str, JobFactory)>,
    notification: Option<NotificationSender>,
    owners: Arc<RwLock<BTreeMap<String, OwnerName>>>,
}

impl fmt::Debug for CampaignsRegistry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CampaignsRegistry")
            .field("store", &self.store.is_some())
            .field("job", &self.job.as_ref().map(|(name, _)| *name))
            .field("notification", &self.notification.is_some())
            .field("owners", &self.owner_types())
            .finish()
    }
}

impl CampaignsRegistry {
    /// The application's registry; an empty one outside an application or before the provider ran.
    pub(crate) async fn current() -> Arc<Self> {
        if laravel::context::Context::current().is_none() {
            return Arc::new(Self::default());
        }
        match laravel::resolve::<Self>().await {
            Ok(registry) => registry.into(),
            Err(_) => Arc::new(Self::default()),
        }
    }

    pub(crate) fn set_store(&mut self, store: Arc<dyn CampaignStore>) {
        self.store = Some(store);
    }

    pub(crate) fn set_job<J: ProcessesCampaignRecipient>(&mut self) {
        self.job = Some((
            std::any::type_name::<J>(),
            Arc::new(|campaign, recipient| laravel::queue::chain(J::new(campaign, recipient))),
        ));
    }

    pub(crate) fn set_notification<N: CampaignNotification>(&mut self) {
        self.notification = Some(Arc::new(|campaign, recipient, route| {
            Box::pin(async move {
                laravel::notification::to(&route)
                    .send(N::new(campaign, recipient))
                    .await
            })
        }));
    }

    pub(crate) fn add_owner<M>(&self)
    where
        M: CampaignOwner,
        M::Key: Into<RefKey> + std::str::FromStr,
    {
        let name: OwnerName = Arc::new(|key| Box::pin(crate::owner::load_name::<M>(key)));
        if let Ok(mut owners) = self.owners.write() {
            owners.insert(M::META.morph.to_owned(), name);
        }
    }

    /// The custom store, when one was registered.
    pub(crate) fn store(&self) -> Option<Arc<dyn CampaignStore>> {
        self.store.clone()
    }

    /// The delivery job for one recipient (`SendCampaignEmail` unless another was registered).
    pub(crate) fn job(&self, campaign: Campaign, recipient: CampaignRecipient) -> PendingChain {
        match &self.job {
            Some((_, factory)) => factory(campaign, recipient),
            None => laravel::queue::chain(SendCampaignEmail::new(campaign, recipient)),
        }
    }

    /// Sends the registered notification; `None` when none was registered.
    pub(crate) fn notify(
        &self,
        campaign: Campaign,
        recipient: CampaignRecipient,
        route: CampaignRoute,
    ) -> Option<Boxed<()>> {
        self.notification.as_ref().map(|send| send(campaign, recipient, route))
    }

    /// The display name of the owner `kind`/`key`, when its model was registered.
    pub(crate) async fn owner_name(&self, kind: &str, key: RefKey) -> laravel::Result<Option<String>> {
        let loader = self.owners.read().ok().and_then(|owners| owners.get(kind).cloned());
        match loader {
            Some(load) => load(key).await,
            None => Ok(None),
        }
    }

    /// The morph names of the registered owner models.
    pub fn owner_types(&self) -> Vec<String> {
        self.owners
            .read()
            .map_or_default(|owners| owners.keys().cloned().collect())
    }
}
