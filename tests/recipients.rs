//! Recipients from addresses, contacts, contact owners and host models.

#![cfg_attr(any(feature = "uuid-keys", feature = "ulid-keys"), allow(unused_imports))]

mod common;

use campaigns_for_rust_laravel::settings::{DefaultRecipientContactType, OnlyVerifiedRecipients, RecipientContactType};
use campaigns_for_rust_laravel::{CampaignRecipient, CampaignsError, ModelRef, RefKey, campaigns};
use contacts_for_rust_laravel::{Contact, ContactType};
use laravel::testing::prelude::*;
use options_for_rust_laravel::Setting;

async fn contact(
    owner: Option<&ModelRef>,
    kind: &str,
    value: &str,
    name: &str,
    label: Option<&str>,
    primary: bool,
    verified: bool,
) -> laravel::Result<Contact> {
    let value = value.to_owned();
    let name = name.to_owned();
    let label = label.map(str::to_owned);
    let mut factory = Contact::factory().of_type(kind).state(move |contact, _| {
        contact
            .value(Some(value.clone()))
            .name(name.clone())
            .label(label.clone())
    });
    if let Some(owner) = owner {
        factory = factory.for_owner(owner);
    }
    if primary {
        factory = factory.primary();
    }
    if verified {
        factory = factory.verified();
    }
    factory.create().await
}

#[laravel::test(app = common::create)]
async fn addresses_are_added_once_whatever_their_case(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let pending = campaigns()
        .await?
        .create("Hi", "Hello")
        .to("Ann@Example.com")
        .to(" ann@example.com ")
        .to_all(["bob@example.com", "BOB@example.com"])
        .to_recipient(CampaignRecipient::address("Cyril", "cyril@example.com"))
        .to("cyril@example.com");
    let added: Vec<_> = pending
        .recipients()
        .iter()
        .map(|recipient| recipient.name.clone())
        .collect();
    assert_eq!(added, ["Ann@Example.com", "bob@example.com", "Cyril"]);
    Ok(())
}

#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))] // an integer-keyed `User`
#[laravel::test(app = common::create)]
async fn a_model_is_added_once_whatever_its_key_reads(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let user = common::user("Ann").await;
    let by_text = CampaignRecipient::new(
        "00000000-0000-4000-8000-000000000001",
        "Ann",
        None,
        Some(ModelRef::new("user", user.id.to_string())),
    )?;
    // A zero-padded key is no spelling of the integer key: never the same model (A11).
    let padded = CampaignRecipient::new(
        "00000000-0000-4000-8000-000000000002",
        "Ann",
        None,
        Some(ModelRef::new("user", format!("0{}", user.id))),
    )?;
    assert!(!padded.is_for(&user));
    assert!(padded.model::<common::User>().await?.is_none());
    let pending = campaigns()
        .await?
        .create("Hi", "Hello")
        .to_recipient(CampaignRecipient::for_model(
            &user,
            "Ann",
            Some("ann@example.com".to_owned()),
        )?)
        .to_recipient(by_text)
        .to("ann@example.com");
    assert_eq!(pending.recipients().len(), 2, "the model once, the address once");
    let recipient = &pending.recipients()[0];
    assert!(recipient.is_for(&user));
    assert_eq!(recipient.recipient_id(), Some(&RefKey::Int(user.id)));
    assert_eq!(
        recipient.model::<common::User>().await?.map(|found| found.id),
        Some(user.id)
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_model_recipient_needs_a_saved_model(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let unsaved = common::User {
        id: 0,
        name: "Ghost".to_owned(),
        deleted_at: None,
        __connection: laravel::model::__Connection::default(),
    };
    assert!(matches!(
        CampaignRecipient::for_model(&unsaved, "Ghost", None),
        Err(CampaignsError::UnsavedModel)
    ));
    let gone = CampaignRecipient::new("x", "x", None, Some(ModelRef::new("user", 404)))?;
    assert!(gone.model::<common::User>().await?.is_none());
    let other = CampaignRecipient::new("x", "x", None, Some(ModelRef::new("member", 1)))?;
    assert!(other.model::<common::User>().await?.is_none());
    let address = CampaignRecipient::address("x", "x@example.com");
    assert!(address.model::<common::User>().await?.is_none());
    assert!(!address.has_model());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_owner_resolves_through_its_primary_contact_and_name(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ann = common::user("Ann").await;
    let owner = ModelRef::new("user", ann.id);
    contact(Some(&owner), "email", "first@example.com", "", None, false, true).await?;
    contact(Some(&owner), "email", "primary@example.com", "", None, true, true).await?;
    contact(Some(&owner), "phone", "+421900000000", "", None, true, true).await?;

    let pending = campaigns().await?.create("Hi", "Hello").to_owner(&ann).await?;
    let recipient = &pending.recipients()[0];
    assert_eq!(recipient.reachable_at.as_deref(), Some("primary@example.com"));
    assert_eq!(recipient.name, "Ann");

    let by_phone = campaigns()
        .await?
        .create("Hi", "Hello")
        .via_contact_type(ContactType::Phone)
        .to_owner(&ann)
        .await?;
    assert_eq!(by_phone.recipients()[0].reachable_at.as_deref(), Some("+421900000000"));

    DefaultRecipientContactType::global()
        .set(RecipientContactType(ContactType::Phone))
        .await?;
    let by_option = campaigns().await?.create("Hi", "Hello").to_owners(&[ann]).await?;
    assert_eq!(by_option.recipients()[0].reachable_at.as_deref(), Some("+421900000000"));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn only_verified_contacts_count_when_asked(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let bob = common::user("Bob").await;
    let owner = ModelRef::new("user", bob.id);
    contact(Some(&owner), "email", "unverified@example.com", "", None, true, false).await?;
    contact(Some(&owner), "email", "verified@example.com", "", None, false, true).await?;

    let all = campaigns().await?.create("Hi", "Hello").to_owner(&bob).await?;
    assert_eq!(
        all.recipients()[0].reachable_at.as_deref(),
        Some("unverified@example.com")
    );

    let verified = campaigns()
        .await?
        .create("Hi", "Hello")
        .only_verified(true)
        .to_owner(&bob)
        .await?;
    assert_eq!(
        verified.recipients()[0].reachable_at.as_deref(),
        Some("verified@example.com")
    );

    OnlyVerifiedRecipients::global().set(true).await?;
    let nobody = common::user("Nobody").await;
    contact(
        Some(&ModelRef::new("user", nobody.id)),
        "email",
        "n@example.com",
        "",
        None,
        true,
        false,
    )
    .await?;
    let skipped = campaigns().await?.create("Hi", "Hello").to_owner(&nobody).await?;
    assert_eq!(skipped.recipients().len(), 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_contact_is_named_after_its_owner_then_itself(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ann = common::user("Ann").await;
    let owned = contact(
        Some(&ModelRef::new("user", ann.id)),
        "email",
        "ann@example.com",
        "Work",
        None,
        false,
        false,
    )
    .await?;
    let titled = contact(None, "email", "named@example.com", "Named", Some("Label"), false, false).await?;
    let labelled = contact(None, "email", "labelled@example.com", "", Some("Label"), false, false).await?;
    let bare = contact(None, "email", "bare@example.com", "", None, false, false).await?;
    let foreign = contact(
        Some(&ModelRef::new("team", 1)),
        "email",
        "team@example.com",
        "Team",
        None,
        false,
        false,
    )
    .await?;
    let unverified = contact(None, "email", "u@example.com", "U", None, false, false).await?;

    let pending = campaigns()
        .await?
        .create("Hi", "Hello")
        .to_contacts(&[owned, titled, labelled, bare, foreign])
        .await?;
    let names: Vec<_> = pending
        .recipients()
        .iter()
        .map(|recipient| recipient.name.clone())
        .collect();
    assert_eq!(names, ["Ann", "Named", "Label", "bare@example.com", "Team"]);

    let verified_only = campaigns()
        .await?
        .create("Hi", "Hello")
        .only_verified(true)
        .to_contact(&unverified)
        .await?;
    assert_eq!(verified_only.recipients().len(), 0);
    Ok(())
}

// B6 / Q25: PHP's `newQuery()->find()` and `$contact->owner` apply the host model's
// `SoftDeletes` scope, so a trashed host model is no recipient, no model and no name.
#[laravel::test(app = common::create)]
async fn a_trashed_host_model_is_no_recipient(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ann = common::user("Ann").await;
    let owner = ModelRef::new("user", ann.id);
    let work = contact(Some(&owner), "email", "ann@example.com", "Work", None, true, true).await?;
    let ann = common::trash(ann).await;

    let by_owner = campaigns().await?.create("Hi", "Hello").to_owner(&ann).await?;
    assert_eq!(by_owner.recipients().len(), 0, "a trashed owner is no recipient");

    let by_contact = campaigns().await?.create("Hi", "Hello").to_contact(&work).await?;
    assert_eq!(
        by_contact.recipients()[0].name,
        "Work",
        "a trashed owner names no recipient"
    );

    let recipient = CampaignRecipient::new(
        "00000000-0000-4000-8000-000000000009",
        "Ann",
        Some("ann@example.com".to_owned()),
        Some(owner),
    )?;
    assert!(recipient.model::<common::User>().await?.is_none());
    Ok(())
}

// PHP's `CampaignRecipient::forModel()` only checks the key, so a trashed model passed explicitly
// is still a recipient (pinned against the PHP twin, 2026-12-18): it is added, and the host's
// delivery job finds no model (`model()` applies the `SoftDeletes` scope).
#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))] // an integer-keyed `User`
#[laravel::test(app = common::create)]
async fn a_trashed_model_passed_explicitly_is_a_recipient_as_in_php(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ann = common::trash(common::user("Ann").await).await;
    let recipient = CampaignRecipient::for_model(&ann, "Ann", Some("ann@example.com".to_owned()))?;
    assert!(recipient.is_for(&ann));
    assert_eq!(recipient.recipient_type(), Some("user"));
    assert_eq!(recipient.recipient_id(), Some(&RefKey::Int(ann.id)));
    assert!(
        recipient.model::<common::User>().await?.is_none(),
        "the delivery job finds no model"
    );
    let pending = campaigns().await?.create("Hi", "Hello").to_recipient(recipient);
    assert_eq!(pending.recipients().len(), 1, "the recipient is added");
    Ok(())
}

#[test]
fn a_recipient_needs_an_address_or_a_whole_model() {
    assert!(matches!(
        CampaignRecipient::new("x", "x", None, Some(ModelRef::new("", 5))),
        Err(CampaignsError::HalfAModel)
    ));
    assert!(matches!(
        CampaignRecipient::new("x", "x", None, Some(ModelRef::new("", ""))),
        Err(CampaignsError::NoAddress)
    ));
    let blank_model = CampaignRecipient::new("x", "x", Some("x@example.com".to_owned()), Some(ModelRef::new("", "")));
    assert!(blank_model.is_ok_and(|recipient| !recipient.has_model()));
}
