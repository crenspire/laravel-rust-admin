use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("posts", |table| {
            table.id();
            table.big_integer("user_id");
            table.string("title");
            table.text("body").nullable();
            table.string("status");
            table.boolean("published").default(false);
            table.big_integer("views").default(0);
            table.timestamps();
        })
        .await
}
