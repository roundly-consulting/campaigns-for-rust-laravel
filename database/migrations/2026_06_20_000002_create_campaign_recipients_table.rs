//! The recipients. A recipient uuid is unique within its campaign: the same recipient may be added
//! to several campaigns, and each keeps its own row and delivery state.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("campaign_recipients", |table| {
            table.id();
            table.uuid("uuid");
            table.uuid("campaign_uuid").index();
            table.string("name");
            table.string("reachable_at");
            table.boolean("has_been_processed").default("0");
            table.boolean("error_occured").default("0");
            table.text("error_message").nullable();
            table.timestamps();
            table.soft_deletes();

            table.unique(["campaign_uuid", "uuid"]);
        })
        .await
}
