//! Dashboard statistik, export CSV, dan halaman activity log.

use crate::{
    auth::render,
    AppState,
};
use askama::Template;
use axum::{
    extract::{Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use tower_sessions::Session;

#[derive(sqlx::FromRow)]
pub struct BarisStat {
    pub label: String,
    pub jumlah: i64,
    pub persen: f64,
}

#[derive(sqlx::FromRow)]
pub struct LogRow {
    pub waktu: chrono::DateTime<chrono::Utc>,
    pub user: String,
    pub aksi: String,
    pub target: String,
    pub ip: String,
}

pub struct Terakhir {
    pub nama: String,
    pub tahun: i16,
    pub nomor: String,
}

#[derive(Template)]
#[template(path = "dashboard.html")]
pub struct Dashboard<'a> {
    pub nama: &'a str,
    pub total_surat: i64,
    pub total_bulan_ini: i64,
    pub total_batal: i64,
    pub terakhir: Vec<Terakhir>,
    pub per_bulan: Vec<BarisStat>,
    pub per_jenis: Vec<BarisStat>,
    pub tahun: i16,
}

#[derive(Template)]
#[template(path = "log.html")]
pub struct LogPage<'a> {
    pub nama: &'a str,
    pub daftar: Vec<LogRow>,
    pub halaman: i64,
    pub total_halaman: i64,
}

async fn user_nama(st: &AppState, session: &Session) -> String {
    let uid = crate::auth::current_uid(session).await.unwrap_or(0);
    sqlx::query_scalar("SELECT nama FROM users WHERE id = $1")
        .bind(uid)
        .fetch_one(&st.pool)
        .await
        .unwrap_or_else(|_| "?".into())
}

/// Hitung persen relatif terhadap nilai terbesar, untuk lebar bar.
fn dengan_persen(mut v: Vec<(String, i64)>) -> Vec<BarisStat> {
    let maks = v.iter().map(|(_, n)| *n).max().unwrap_or(0).max(1);
    v.drain(..)
        .map(|(label, jumlah)| BarisStat {
            label,
            jumlah,
            persen: (jumlah as f64) * 100.0 / (maks as f64),
        })
        .collect()
}

pub async fn dashboard(State(st): State<AppState>, session: Session) -> Response {
    let nama = user_nama(&st, &session).await;
    let tahun: i16 = chrono::Local::now().format("%Y").to_string().parse().unwrap_or(2026);

    let total_surat: i64 = sqlx::query_scalar("SELECT count(*) FROM letters WHERE status <> 'batal'")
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
    let total_batal: i64 = sqlx::query_scalar("SELECT count(*) FROM letters WHERE status = 'batal'")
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

    let per_bulan_raw: Vec<(String, i64)> = sqlx::query_as(
        "SELECT to_char(m, 'Mon') AS label, COALESCE(x.jumlah, 0) AS jumlah
         FROM generate_series(
                date_trunc('year', now()),
                date_trunc('year', now()) + interval '11 months',
                interval '1 month') AS m
         LEFT JOIN (
             SELECT date_trunc('month', tanggal_surat) AS bln, count(*) AS jumlah
             FROM letters WHERE status <> 'batal'
               AND date_part('year', tanggal_surat) = date_part('year', now())
             GROUP BY 1
         ) x ON x.bln = m
         ORDER BY m",
    )
    .fetch_all(&st.pool)
    .await
    .unwrap_or_default();

    let per_jenis_raw: Vec<(String, i64)> = sqlx::query_as(
        "SELECT c.kode, count(l.id) AS jumlah
         FROM letter_categories c
         LEFT JOIN letters l ON l.category_id = c.id AND l.status <> 'batal'
         GROUP BY c.kode ORDER BY jumlah DESC, c.kode",
    )
    .fetch_all(&st.pool)
    .await
    .unwrap_or_default();

    render(Dashboard {
        nama: &nama,
        total_surat,
        total_bulan_ini,
        total_batal,
        terakhir,
        per_bulan: dengan_persen(per_bulan_raw),
        per_jenis: dengan_persen(per_jenis_raw),
        tahun,
    })
}

#[derive(Deserialize, Default)]
pub struct FilterExport {
    #[serde(default)]
    q: String,
    #[serde(default)]
    status: String,
}

/// Export CSV. Dipilih CSV ketimbang xlsx: tanpa dependensi tambahan, dan
/// langsung terbuka di Excel/LibreOffice. Pakai BOM supaya Excel baca UTF-8.
pub async fn export_csv(
    State(st): State<AppState>,
    Query(f): Query<FilterExport>,
) -> Result<Response, StatusCode> {
    let q = f.q.trim().to_string();
    let rows: Vec<(String, chrono::NaiveDate, String, String, String, String, String, String)> =
        sqlx::query_as(
            "SELECT l.nomor, l.tanggal_surat, c.kode, c.nama, COALESCE(p.nama,''),
                    l.tujuan, l.status::text, COALESCE(l.keterangan,'')
             FROM letters l
             JOIN letter_categories c ON c.id = l.category_id
             LEFT JOIN partners p ON p.id = l.partner_id
             WHERE ($1 = '' OR l.nomor ILIKE '%' || $1 || '%' OR l.tujuan ILIKE '%' || $1 || '%')
               AND ($2 = '' OR l.status::text = $2)
             ORDER BY l.tanggal_surat DESC, l.id DESC",
        )
        .bind(&q)
        .bind(&f.status)
        .fetch_all(&st.pool)
        .await
        .map_err(|e| {
            tracing::error!("export: {e}");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    let mut out = String::from("\u{FEFF}");
    out.push_str("Nomor,Tanggal,Kode Jenis,Jenis Surat,Mitra,Tujuan,Status,Keterangan\n");
    for (nomor, tanggal, kode, jenis, mitra, tujuan, status, ket) in rows {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{}\n",
            csv(&nomor),
            tanggal.format("%Y-%m-%d"),
            csv(&kode),
            csv(&jenis),
            csv(&mitra),
            csv(&tujuan),
            csv(&status),
            csv(&ket)
        ));
    }

    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"surat-mahakam.csv\"",
            ),
        ],
        out,
    )
        .into_response())
}

/// Kutip nilai yang mengandung koma, kutip, atau baris baru.
fn csv(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub async fn log_page(State(st): State<AppState>, session: Session, Query(p): Query<Page>) -> Response {
    let nama = user_nama(&st, &session).await;
    let per = 50i64;
    let page = p.page.max(1);

    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM activity_log")
        .fetch_one(&st.pool)
        .await
        .unwrap_or(0);

    let daftar: Vec<LogRow> = sqlx::query_as(
        "SELECT a.created_at AS waktu, COALESCE(u.nama, '(sistem)') AS user,
                a.aksi, COALESCE(a.target_tabel, '-') || ' #' || COALESCE(a.target_id::text, '-') AS target,
                COALESCE(host(a.ip), '-') AS ip
         FROM activity_log a
         LEFT JOIN users u ON u.id = a.user_id
         ORDER BY a.created_at DESC LIMIT $1 OFFSET $2",
    )
    .bind(per)
    .bind((page - 1) * per)
    .fetch_all(&st.pool)
    .await
    .unwrap_or_default();

    render(LogPage {
        nama: &nama,
        daftar,
        halaman: page,
        total_halaman: ((total + per - 1) / per).max(1),
    })
}

#[derive(Deserialize, Default)]
pub struct Page {
    #[serde(default)]
    page: i64,
}
