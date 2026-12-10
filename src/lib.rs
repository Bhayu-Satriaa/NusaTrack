pub mod auth;
pub mod config;
pub mod db;
pub mod error;
pub mod numbering;
pub mod routes;
pub mod templates;

use sqlx::PgPool;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub upload_dir: String,
}
