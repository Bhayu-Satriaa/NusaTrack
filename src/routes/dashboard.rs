use crate::{
    templates::{Dashboard, Terakhir},
    AppState,
};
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
         WHERE date_trunc('month', tanggal_surat) = date_trunc('month', now())
           AND status <> 'batal'",
    )
    .fetch_one(&st.pool)
    .await
    .unwrap_or(0);
    let total_batal: i64 =
        sqlx::query_scalar("SELECT count(*) FROM letters WHERE status = 'batal'")
            .fetch_one(&st.pool)
            .await
            .unwrap_or(0);

    let terakhir: Vec<Terakhir> = sqlx::query_as::<_, (String, i16, String)>(
        "SELECT c.nama, n.tahun, l.nomor
         FROM number_usage n
         JOIN letters l ON l.id = n.letter_id
         JOIN letter_categories c ON c.id = n.category_id
         ORDER BY l.created_at DESC LIMIT 6",
    )
    .fetch_all(&st.pool)
    .await
    .unwrap_or_default()
    .into_iter()
    .map(|(nama, tahun, nomor)| Terakhir { nama, tahun, nomor })
    .collect();

    crate::auth::render(Dashboard {
        nama: &nama,
        total_surat,
        total_bulan_ini,
        total_batal,
        terakhir,
    })
}
