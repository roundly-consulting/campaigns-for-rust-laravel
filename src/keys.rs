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
/// The key of a recipient model (the `ulid-keys` feature).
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

/// Whether `key` is an unsigned decimal of at most 19 digits that fits a signed 64-bit integer:
/// `"05"` fits, `"-1"`, `"1.0"` and `"9223372036854775808"` don't.
fn is_bigint(key: &str) -> bool {
    if key.is_empty() || key.len() > 19 || !key.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    key.len() < 19 || key <= "9223372036854775807"
}

/// `key` as this build's recipient key, when it fits: an integer key drops its leading zeros
/// (`"05"` → 5), as PHP reads a bigint back as an int.
#[must_use]
pub fn parse(key: &RefKey) -> Option<RecipientId> {
    let text = key.to_string();
    if recipient_key_type() == "bigint" && !is_bigint(&text) {
        return None;
    }
    text.parse().ok()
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
        RefKey::String(id.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bigint_shapes() {
        assert!(is_bigint("05"));
        assert!(is_bigint("9223372036854775807"));
        assert!(!is_bigint("9223372036854775808"));
        assert!(!is_bigint("-1"));
        assert!(!is_bigint(""));
        assert!(!is_bigint("1.0"));
    }

    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    #[test]
    fn integer_keys_are_normalised() {
        assert_eq!(parse(&RefKey::String("05".into())), Some(5));
        assert_eq!(parse(&RefKey::Int(7)), Some(7));
        assert_eq!(parse(&RefKey::String("abc".into())), None);
        assert_eq!(to_ref(&9), RefKey::Int(9));
        assert_eq!(recipient_key_type(), "bigint");
    }
}
