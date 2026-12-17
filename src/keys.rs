//! The key type of the host models a recipient can stand for (the PHP twin's
//! `campaigns.recipients.key-type`), chosen at build time because a model's field types can't
//! follow runtime config.

use package_toolkit_for_rust_laravel::reference::RefKey;

#[cfg(all(feature = "ulid-keys", feature = "uuid-keys"))]
compile_error!("enable one of the `ulid-keys` and `uuid-keys` features, not both");

/// The key of a recipient model as the `recipient_id` column stores it: an integer, or a ULID /
/// UUID with the `ulid-keys` / `uuid-keys` feature (`CAMPAIGNS_RECIPIENT_KEY_TYPE`).
#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
pub type RecipientId = i64;
/// The key of a recipient model (the `ulid-keys` feature): the framework's `Ulid`, bound, stored
/// and printed lower case as PHP's `HasUlids` writes it, read all upper or all lower case.
#[cfg(feature = "ulid-keys")]
pub type RecipientId = laravel::str::Ulid;
/// The key of a recipient model (the `uuid-keys` feature).
#[cfg(feature = "uuid-keys")]
pub type RecipientId = laravel::str::Uuid;

/// The recipient key type this build stores (`bigint`, `ulid` or `uuid`).
#[must_use]
pub const fn recipient_key_type() -> &'static str {
    if cfg!(feature = "ulid-keys") {
        "ulid"
    } else if cfg!(feature = "uuid-keys") {
        "uuid"
    } else {
        "bigint"
    }
}

/// `key` as this build's recipient key, when it is spelled canonically: an integer key as
/// `reference::parse_int_key` reads it (`"05"`, `"+5"` and `" 5"` are refused, so one row never
/// answers to many spellings); a UUID in its lower-case hyphenated form; a ULID all upper or all
/// lower case (PHP's `HasUlids` keeps lower case).
#[must_use]
pub fn parse(key: &RefKey) -> Option<RecipientId> {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    {
        key.as_int()
    }
    #[cfg(feature = "uuid-keys")]
    {
        match key {
            RefKey::String(id) => id.parse::<RecipientId>().ok().filter(|uuid| uuid.to_string() == *id),
            RefKey::Int(_) => None,
        }
    }
    #[cfg(feature = "ulid-keys")]
    {
        // All upper or all lower case; `Ulid`'s own parser would read mixed case too.
        match key {
            RefKey::String(id) => package_toolkit_for_rust_laravel::ulid::parse_one_case(id),
            RefKey::Int(_) => None,
        }
    }
}

/// A stored key as text, the way PHP writes it (a `Ulid` prints lower case).
#[must_use]
#[allow(clippy::trivially_copy_pass_by_ref)] // `Copy` only under the default (integer) build
pub(crate) fn render(id: &RecipientId) -> String {
    id.to_string()
}

/// A stored key as the reference key a recipient carries.
#[must_use]
#[allow(clippy::trivially_copy_pass_by_ref)] // `Copy` only under the default (integer) build
pub fn to_ref(id: &RecipientId) -> RefKey {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    {
        RefKey::Int(*id)
    }
    #[cfg(any(feature = "ulid-keys", feature = "uuid-keys"))]
    {
        RefKey::String(render(id))
    }
}

/// A host model's key as text to parse into its own key type: `None` for an integer spelled other
/// than canonically (`"05"`), which would otherwise parse as `5`.
pub(crate) fn host_key_text(key: &RefKey) -> Option<String> {
    match key {
        RefKey::Int(id) => Some(id.to_string()),
        RefKey::String(id) if id.parse::<i64>().is_ok() && key.as_int().is_none() => None,
        RefKey::String(id) => Some(id.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_keys_are_read_canonically() {
        assert_eq!(host_key_text(&RefKey::Int(5)).as_deref(), Some("5"));
        assert_eq!(host_key_text(&RefKey::String("5".into())).as_deref(), Some("5"));
        assert_eq!(host_key_text(&RefKey::String("05".into())), None);
        assert_eq!(host_key_text(&RefKey::String("+5".into())), None);
        assert_eq!(host_key_text(&RefKey::String("acme".into())).as_deref(), Some("acme"));
    }

    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    #[test]
    fn integer_keys_are_canonical() {
        assert_eq!(parse(&RefKey::String("05".into())), None);
        assert_eq!(parse(&RefKey::String("+5".into())), None);
        assert_eq!(parse(&RefKey::String(" 5".into())), None);
        assert_eq!(parse(&RefKey::String("5".into())), Some(5));
        assert_eq!(parse(&RefKey::Int(7)), Some(7));
        assert_eq!(parse(&RefKey::String("abc".into())), None);
        assert_eq!(to_ref(&9), RefKey::Int(9));
        assert_eq!(recipient_key_type(), "bigint");
    }
}

#[cfg(all(test, feature = "ulid-keys"))]
mod ulid_tests {
    use super::*;

    #[test]
    fn ulids_keep_php_lower_case() {
        let lower = RefKey::String("01hx5zzkbkactav9wevgemmvrz".into());
        let id = parse(&lower).unwrap_or_else(|| panic!("parsed"));
        assert_eq!(to_ref(&id), lower);
        assert!(parse(&RefKey::String("01HX5ZZKBKACTAV9WEVGEMMVRZ".into())).is_some());
        assert!(parse(&RefKey::String("01hX5ZZKBKACTAV9WEVGEMMVRZ".into())).is_none());
    }
}

#[cfg(all(test, feature = "uuid-keys"))]
mod uuid_tests {
    use super::*;

    #[test]
    fn uuids_are_lower_case_hyphenated() {
        let key = RefKey::String("3b0f8a52-6c1e-4f7a-9d2b-8e5c4a1f0d73".into());
        let id = parse(&key).unwrap_or_else(|| panic!("parsed"));
        assert_eq!(to_ref(&id), key);
        assert!(parse(&RefKey::String("3B0F8A52-6C1E-4F7A-9D2B-8E5C4A1F0D73".into())).is_none());
    }
}
