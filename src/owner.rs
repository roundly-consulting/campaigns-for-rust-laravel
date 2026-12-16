//! Contact owners: host models whose contacts a campaign resolves recipients from.

use contacts_for_rust_laravel::HasContacts;
use package_toolkit_for_rust_laravel::database::{self, SoftDeletable};
use package_toolkit_for_rust_laravel::reference::RefKey;

/// A host model campaigns are sent to through its contacts (the PHP twin's `HasContacts` owner).
/// The recipient is named after the owner first: the PHP twin reads the model's `name`
/// attribute, which a Rust package can't read, so the model says it here.
///
/// The [`SoftDeletable`] supertrait says whether the model is soft-deleted: a trashed owner is no
/// recipient and names none, as the PHP twin's `SoftDeletes` scope hides it.
///
/// ```ignore
/// impl SoftDeletable for User {
///     const DELETED_AT: Option<&'static str> = Some("deleted_at");
/// }
///
/// impl CampaignOwner for User {
///     fn campaign_name(&self) -> Option<String> {
///         Some(self.name.clone())
///     }
/// }
/// ```
pub trait CampaignOwner: HasContacts + SoftDeletable
where
    Self::Key: Into<RefKey>,
{
    /// The name a recipient resolved from this owner carries; `None` (or blank) falls back to
    /// the contact's own name, then its label, then its value.
    fn campaign_name(&self) -> Option<String>;
}

/// The name of the owner keyed `key`, loaded fresh; `None` when it is gone, trashed or nameless
/// (PHP's `$contact->owner` is null for a trashed owner).
pub(crate) async fn load_name<M>(key: RefKey) -> laravel::Result<Option<String>>
where
    M: CampaignOwner,
    M::Key: Into<RefKey> + std::str::FromStr,
{
    let Some(Ok(key)) = crate::keys::host_key_text(&key).map(|text| text.parse::<M::Key>()) else {
        return Ok(None);
    };
    Ok(database::query_without_trashed::<M>()
        .find(key)
        .await?
        .and_then(|owner| owner.campaign_name())
        .filter(|name| !name.is_empty()))
}
