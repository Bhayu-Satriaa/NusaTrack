use anyhow::{Context, Result};

pub struct Config {
    pub database_url: String,
    pub bind: String,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        Ok(Self {
            database_url: std::env::var("DATABASE_URL")
                .context("DATABASE_URL belum di-set (lihat .env.example)")?,
            bind: std::env::var("BIND").unwrap_or_else(|_| "0.0.0.0:8080".into()),
        })
    }
}