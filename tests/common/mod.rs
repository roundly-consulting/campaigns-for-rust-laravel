//! The test application: the contacts, options and campaigns providers on an in-memory
//! database (or the CI leg's PostgreSQL), a sync queue, and a `User` host model.

#![allow(dead_code)]

use std::sync::Arc;

use campaigns_for_rust_laravel::{CampaignOwner, CampaignsApi, CampaignsFake, CampaignsServiceProvider, SoftDeletable};
use contacts_for_rust_laravel::{ContactsServiceProvider, HasContacts};
use laravel::foundation::ApplicationBuilder;
use laravel::model::model;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use options_for_rust_laravel::OptionsServiceProvider;

laravel::db::migrations!(fn fixture_migrations = "tests/migrations");

pub const DIR: &str = env!("CARGO_MANIFEST_DIR");

#[model(morph = "user")]
pub struct User {
    pub id: i64,
    #[default]
    pub name: String,
    pub deleted_at: Option<Timestamp>,
}

impl HasContacts for User {}

impl SoftDeletable for User {
    const DELETED_AT: Option<&'static str> = Some("deleted_at");
}

impl CampaignOwner for User {
    fn campaign_name(&self) -> Option<String> {
        Some(self.name.clone())
    }
}

fn base(provider: CampaignsServiceProvider) -> ApplicationBuilder {
    Application::configure()
        .for_testing(DIR)
        .with_providers(move |providers| {
            providers.add(ContactsServiceProvider);
            providers.add(OptionsServiceProvider::new());
            providers.add(provider.clone());
        })
        .with_envs([
            (
                "DB_CONNECTION",
                std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned()),
            ),
            (
                "DATABASE_URL",
                std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".to_owned()),
            ),
        ])
        .with_env("BCRYPT_ROUNDS", "4")
        .with_env(
            "CAMPAIGNS_RECIPIENT_KEY_TYPE",
            campaigns_for_rust_laravel::recipient_key_type(),
        )
        .with_env("QUEUE_CONNECTION", "sync")
        .with_migrations(fixture_migrations())
}

pub fn configure_with(provider: CampaignsServiceProvider) -> ApplicationBuilder {
    base(provider).refresh_database()
}

pub fn is_sqlite() -> bool {
    std::env::var("DB_CONNECTION").map_or(true, |connection| connection == "sqlite")
}

/// A real database the tasks share (no per-test transaction): a file on SQLite, a database of
/// its own on PostgreSQL. Run `migrate:fresh --force` first.
pub fn create_shared(name: &str) -> Application {
    configure_shared(name).create()
}

/// [`create_shared`]'s builder.
pub fn configure_shared(name: &str) -> ApplicationBuilder {
    let url = if is_sqlite() {
        let path = std::env::temp_dir().join(format!("campaigns-{name}-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        format!("sqlite://{}?mode=rwc&busy_timeout=5000", path.display())
    } else {
        let url = std::env::var("DATABASE_URL").unwrap_or_default();
        match url.rfind('/') {
            Some(slash) => format!("{}/campaigns_{name}", &url[..slash]),
            None => url,
        }
    };
    base(CampaignsServiceProvider::new())
        .with_env("DATABASE_URL", url)
        .with_env("CAMPAIGNS_STORE", "database")
}

pub fn configure() -> ApplicationBuilder {
    configure_with(CampaignsServiceProvider::new().owner::<User>())
}

pub fn create() -> Application {
    configure().create()
}

/// With the database store.
pub fn create_database() -> Application {
    configure().with_env("CAMPAIGNS_STORE", "database").create()
}

pub fn faked(app: &Application) -> Arc<CampaignsFake> {
    let fake = Arc::new(CampaignsFake::new());
    app.swap_as(Arc::clone(&fake) as Arc<dyn CampaignsApi>);
    fake
}

pub async fn user(name: &str) -> User {
    laravel::model::create!(User { name: name.to_owned() })
        .await
        .unwrap_or_else(|error| panic!("user: {error}"))
}

/// `user`, soft-deleted.
pub async fn trash(mut user: User) -> User {
    laravel::model::update!(user {
        deleted_at: Some(laravel::now().timestamp())
    })
    .await
    .unwrap_or_else(|error| panic!("trash: {error}"));
    user
}
