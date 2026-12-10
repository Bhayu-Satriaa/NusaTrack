use anyhow::{Context, Result};

pub struct Config {
    pub database_url: String,
    pub bind: String,
    /// true di produksi (HTTPS). false saat dev di http://localhost.
    pub cookie_secure: bool,
    /// Folder lampiran, di luar webroot.
    pub upload_dir: String,
    pub base_url: String,
    /// Alamat yang dipakai Chromium untuk memuat aset (kop) saat mencetak PDF.
    /// Di produksi isi http://127.0.0.1:8080 supaya tidak lewat HTTPS publik.
    pub asset_base: String,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        Ok(Self {
            database_url: std::env::var("DATABASE_URL")
                .context("DATABASE_URL belum di-set (lihat .env.example)")?,
            bind: std::env::var("BIND").unwrap_or_else(|_| "0.0.0.0:8080".into()),
            cookie_secure: std::env::var("COOKIE_SECURE")
                .map(|v| v != "false")
                .unwrap_or(true),
            upload_dir: std::env::var("UPLOAD_DIR").unwrap_or_else(|_| "./storage/uploads".into()),
            asset_base: std::env::var("PDF_ASSET_BASE").unwrap_or_default(),
            base_url: std::env::var("BASE_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:8080".into())
                .trim_end_matches('/')
                .to_string(),
        })
        .map(|mut c: Config| {
            if c.asset_base.is_empty() {
                c.asset_base = c.base_url.clone();
            }
            c.asset_base = c.asset_base.trim_end_matches('/').to_string();
            c
        })
    }
}