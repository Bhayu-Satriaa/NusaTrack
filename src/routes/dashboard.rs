use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Redirect, Response},
};
use tower_sessions::Session;

pub async fn dashboard(State(st): State<AppState>, session: Session) -> Response {
    let uid = match crate::auth::current_uid(&session).await {
        Some(u) => u,
        None => return Redirect::to("/login").into_response(),
    };

    let nama: String = sqlx::query_scalar("SELECT nama FROM users WHERE id = $1")
        .bind(uid)
        .fetch_one(&st.pool)
        .await
        .unwrap_or_else(|_| "?".into());

    let total_surat: i64 = sqlx::query_scalar("SELECT count(*) FROM letters")
        .fetch_one(&st.pool)
        .await
        .unwrap_or(0);
    let total_bulan_ini: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM letters
         WHERE date_trunc('month', tanggal_surat) = date_trunc('month', now())",
    )
    .fetch_one(&st.pool)
    .await
    .unwrap_or(0);
    let total_batal: i64 = sqlx::query_scalar("SELECT count(*) FROM letters WHERE status = 'batal'")
        .fetch_one(&st.pool)
        .await
        .unwrap_or(0);

    crate::auth::render(crate::templates::Dashboard {
        nama: &nama,
        total_surat,
        total_bulan_ini,
        total_batal,
    })
}
