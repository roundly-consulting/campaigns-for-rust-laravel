//! A recipient may stand for a host model (`recipient_type` / `recipient_id`, indexed together)
//! instead of, or as well as, an address, so `reachable_at` becomes nullable. Additive: every
//! existing row keeps its address and gets no model. The key column follows the crate's
//! `uuid-keys` / `ulid-keys` feature (`CAMPAIGNS_RECIPIENT_KEY_TYPE`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("campaign_recipients", |table| {
            table.string("recipient_type").nullable();
            #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
            table.big_integer("recipient_id").unsigned().nullable();
            #[cfg(feature = "ulid-keys")]
            table.ulid("recipient_id").nullable();
            #[cfg(feature = "uuid-keys")]
            table.uuid("recipient_id").nullable();
            table.index(["recipient_type", "recipient_id"]);
            table.json("meta").nullable();
            table.string("reachable_at").nullable().change();
        })
        .await
}
