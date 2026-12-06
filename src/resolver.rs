//! Turns contacts and contact owners into recipients (the PHP `RecipientResolver`).

use contacts_for_rust_laravel::models::scopes;
use contacts_for_rust_laravel::{Contact, ContactType};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::Result;
use crate::recipient::CampaignRecipient;
use crate::registry::CampaignsRegistry;

/// A recipient at `contact`'s value; `None` for a trashed contact, for an unverified contact when only verified ones
/// count, and for a contact without a value. Named after its owner (when the owner's model was
/// registered with `.owner::<M>()` and names itself), else the contact's name, label or value.
pub(crate) async fn from_contact(contact: &Contact, verified_only: bool) -> Result<Option<CampaignRecipient>> {
    from_contact_named(contact, verified_only, OwnerName::LookUp).await
}

/// A recipient at `owner`'s contact of `kind`: its primary one first, else the first in order.
pub(crate) async fn from_owner(
    owner: &ModelRef,
    owner_name: Option<String>,
    kind: ContactType,
    verified_only: bool,
) -> Result<Option<CampaignRecipient>> {
    let query = || -> Result<_> {
        let mut query = Contact::of_owner(owner)?.filter(scopes::of_type(kind.as_str()));
        if verified_only {
            query = query.filter(scopes::verified(true));
        }
        Ok(query)
    };
    let primary = query()?.filter(scopes::primary()).first().await?;
    let contact = match primary {
        Some(contact) => Some(contact),
        None => query()?.first().await?,
    };
    match contact {
        Some(contact) => from_contact_named(&contact, verified_only, OwnerName::Known(owner_name)).await,
        None => Ok(None),
    }
}

/// Where a recipient's owner name comes from.
enum OwnerName {
    /// The owner was handed in and named itself (or not).
    Known(Option<String>),
    /// Load the contact's owner, when its model was registered.
    LookUp,
}

async fn from_contact_named(
    contact: &Contact,
    verified_only: bool,
    owner_name: OwnerName,
) -> Result<Option<CampaignRecipient>> {
    // A trashed contact (from a host list read with trashed rows) is no recipient, as the
    // owner path's live-only read already guarantees.
    if contact.is_trashed() || (verified_only && !contact.is_verified()) {
        return Ok(None);
    }
    let Some(value) = contact.value.clone().filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let owner_name = match owner_name {
        OwnerName::Known(name) => name,
        OwnerName::LookUp => match contact.owner() {
            Some(owner) => {
                CampaignsRegistry::current()
                    .await
                    .owner_name(&owner.kind, owner.id)
                    .await?
            }
            None => None,
        },
    };
    let name = owner_name
        .filter(|name| !name.is_empty())
        .or_else(|| Some(contact.name.clone()).filter(|name| !name.is_empty()))
        .or_else(|| contact.label.clone().filter(|label| !label.is_empty()))
        .unwrap_or_else(|| value.clone());
    Ok(Some(CampaignRecipient::address(name, value)))
}
