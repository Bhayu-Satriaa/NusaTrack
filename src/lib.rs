pub mod auth;
pub mod config;
pub mod db;
pub mod error;
pub mod numbering;
pub mod pdf;
pub mod routes;
pub mod templates;

use sqlx::PgPool;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub upload_dir: String,
    /// Alamat dasar aplikasi, dipakai Chromium untuk memuat aset statis.
    pub base_url: String,
}
