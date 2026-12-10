use crate::AppState;
use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};

/// Liveness + readiness dalam satu endpoint: proses hidup DAN DB bisa di-query.
pub async fn health(State(st): State<AppState>) -> impl IntoResponse {
    let db: Option<i32> = sqlx::query_scalar("SELECT 1")
        .fetch_one(&st.pool)
        .await
        .ok();

    let ok = db.is_some();
    let body = Json(serde_json::json!({
        "status": if ok { "ok" } else { "degraded" },
        "db": if ok { "up" } else { "down" },
        "versi": env!("CARGO_PKG_VERSION"),
    }));

    (
        if ok {
            StatusCode::OK
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        },
        body,
    )
}