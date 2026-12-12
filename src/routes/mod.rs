mod health;

pub mod api;
pub mod archive;
pub mod attachments;
pub mod importer;
pub mod reports;
pub mod letters;
pub mod master;

use crate::AppState;
use axum::{routing::get, Router};

pub fn router() -> Router<AppState> {
    Router::new().route("/health", get(health::health))
}
