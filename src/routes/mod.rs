mod health;

pub mod attachments;
pub mod dashboard;
pub mod letters;
pub mod master;

use crate::AppState;
use axum::{routing::get, Router};

pub fn router() -> Router<AppState> {
    Router::new().route("/health", get(health::health))
}
