pub mod auth;
pub mod config;
pub mod db;
pub mod error;
pub mod numbering;
pub mod pdf;
pub mod routes;
pub mod templates;
pub mod uang;

use sqlx::PgPool;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub upload_dir: String,
    /// Alamat dasar aplikasi.
    pub base_url: String,
    /// Alamat yang dipakai Chromium untuk memuat aset statis (kop).
    pub asset_base: String,
}
