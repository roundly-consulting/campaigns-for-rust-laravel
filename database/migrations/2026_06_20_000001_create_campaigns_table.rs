//! The campaigns: one row per campaign, its sender, content, status and the counters persisted
//! at each status change.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("campaigns", |table| {
            table.id();
            table.uuid("uuid").unique();
            table.string("subject");
            table.long_text("content");
            table.string("from_name");
            table.string("from_address");
            table.string("status").default("Created").index();
            table.big_integer("sent").unsigned().default("0");
            table.big_integer("failed").unsigned().default("0");
            table.big_integer("pending").unsigned().default("0");
            table.big_integer("total").unsigned().default("0");
            table.string("batch").nullable();
            table.timestamp("started_at").nullable();
            table.timestamp("ended_at").nullable();
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
