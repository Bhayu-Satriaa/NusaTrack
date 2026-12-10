//! Arsip dokumen: tempat menyimpan surat yang sudah ada (scan/PDF lama).
//! Terpisah dari `letters` (nomor yang terbit dari sistem) — di sini nomor dan
//! jenis boleh apa adanya, karena isinya dokumen yang sudah terlanjur beredar.

use crate::{
    auth::{csrf_valid, render},
    routes::attachments::jenis_diizinkan,
    AppState,
};
use askama::Template;
use axum::{
    body::Body,
    extract::{Multipart, Path, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use chrono::NaiveDate;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path as FsPath, PathBuf};
use tower_sessions::Session;

const MAX_BYTES: usize = 10 * 1024 * 1024;

#[derive(sqlx::FromRow)]
pub struct Arsip {
    pub id: i64,
    pub nomor: String,
    pub tanggal: Option<NaiveDate>,
    pub jenis: String,
    pub tujuan: String,
    pub keterangan: String,
    pub original_name: String,
    pub ukuran: String,
    pub mime: String,
}

#[derive(Template)]
#[template(path = "archive.html")]
pub struct ArchivePage<'a> {
    pub nama: &'a str,
    pub csrf: &'a str,
    pub daftar: Vec<Arsip>,
    pub q: &'a str,
    pub halaman: i64,
    pub total_halaman: i64,
    pub total: i64,
    pub pesan: Option<String>,
    pub error: Option<String>,
}

async fn user_nama(st: &AppState, session: &Session) -> String {
    let uid = crate::auth::current_uid(session).await.unwrap_or(0);
    sqlx::query_scalar("SELECT nama FROM users WHERE id = $1")
        .bind(uid)
        .fetch_one(&st.pool)
        .await
        .unwrap_or_else(|_| "?".into())
}

#[derive(Deserialize, Default)]
pub struct Filter {
    #[serde(default)]
    q: String,
    #[serde(default)]
    page: i64,
    #[serde(default)]
    ok: String,
    #[serde(default)]
    err: String,
}

pub async fn list(State(st): State<AppState>, session: Session, Query(f): Query<Filter>) -> Response {
    tampilkan(&st, &session, &f.q, f.page, &f.ok, &f.err).await
}

async fn tampilkan(
    st: &AppState,
    session: &Session,
    q: &str,
    page: i64,
    ok: &str,
    err: &str,
) -> Response {
    let nama = user_nama(st, session).await;
    let csrf = crate::auth::csrf_token(session).await;
    let per = 25i64;
    let page = page.max(1);
    let q = q.trim().to_string();

    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM archive_docs
         WHERE ($1 = '' OR nomor ILIKE '%' || $1 || '%' OR tujuan ILIKE '%' || $1 || '%'
                OR jenis ILIKE '%' || $1 || '%')",
    )
    .bind(&q)
    .fetch_one(&st.pool)
    .await
    .unwrap_or(0);

    let daftar: Vec<Arsip> = sqlx::query_as::<_, (i64, String, Option<NaiveDate>, String, String, String, String, i64, String)>(
        "SELECT id, COALESCE(nomor,'') , tanggal, COALESCE(jenis,''), COALESCE(tujuan,''),
                COALESCE(keterangan,''), original_name, size, mime
         FROM archive_docs
         WHERE ($1 = '' OR nomor ILIKE '%' || $1 || '%' OR tujuan ILIKE '%' || $1 || '%'
                OR jenis ILIKE '%' || $1 || '%')
         ORDER BY tanggal DESC NULLS LAST, id DESC
         LIMIT $2 OFFSET $3",
    )
    .bind(&q)
    .bind(per)
    .bind((page - 1) * per)
    .fetch_all(&st.pool)
    .await
    .unwrap_or_default()
    .into_iter()
    .map(|(id, nomor, tanggal, jenis, tujuan, keterangan, original_name, size, mime)| Arsip {
        id,
        nomor,
        tanggal,
        jenis,
        tujuan,
        keterangan,
        original_name,
        ukuran: crate::routes::attachments::ukuran_manusia(size),
        mime,
    })
    .collect();

    render(ArchivePage {
        nama: &nama,
        csrf: &csrf,
        daftar,
        q: &q,
        halaman: page,
        total_halaman: ((total + per - 1) / per).max(1),
        total,
        pesan: if ok.is_empty() { None } else { Some(ok.to_string()) },
        error: if err.is_empty() { None } else { Some(err.to_string()) },
    })
}

fn urlencode(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => c.to_string(),
            ' ' => "%20".into(),
            _ => format!("%{:02X}", c as u32 & 0xff),
        })
        .collect()
}

pub async fn unggah(State(st): State<AppState>, session: Session, mut mp: Multipart) -> Response {
    let mut csrf = String::new();
    let mut nomor = String::new();
    let mut tanggal = String::new();
    let mut jenis = String::new();
    let mut tujuan = String::new();
    let mut keterangan = String::new();
    let mut isi: Option<Vec<u8>> = None;
    let mut nama_asli = String::new();

    while let Ok(Some(f)) = mp.next_field().await {
        match f.name() {
            Some("csrf") => csrf = f.text().await.unwrap_or_default(),
            Some("nomor") => nomor = f.text().await.unwrap_or_default(),
            Some("tanggal") => tanggal = f.text().await.unwrap_or_default(),
            Some("jenis") => jenis = f.text().await.unwrap_or_default(),
            Some("tujuan") => tujuan = f.text().await.unwrap_or_default(),
            Some("keterangan") => keterangan = f.text().await.unwrap_or_default(),
            Some("file") => {
                nama_asli = f
                    .file_name()
                    .unwrap_or("dokumen")
                    .to_string()
                    .chars()
                    .take(200)
                    .collect();
                match f.bytes().await {
                    Ok(b) => isi = Some(b.to_vec()),
                    Err(_) => return gagal("Berkas gagal dibaca."),
                }
            }
            _ => {}
        }
    }

    if !csrf_valid(&session, &csrf).await {
        return gagal("Sesi kedaluwarsa.");
    }

    let Some(bytes) = isi else {
        return gagal("Belum ada berkas dipilih.");
    };
    if bytes.len() > MAX_BYTES {
        return gagal("Ukuran maksimal 10 MB.");
    }
    let Some((mime, ext)) = jenis_diizinkan(&bytes) else {
        return gagal("Hanya PDF, JPG, PNG, atau DOCX.");
    };

    let tgl = NaiveDate::parse_from_str(tanggal.trim(), "%Y-%m-%d").ok();

    let now = chrono::Local::now();
    let rel_dir = format!("arsip/{}/{:02}", now.format("%Y"), now.format("%m"));
    let dir = FsPath::new(&st.upload_dir).join(&rel_dir);
    if tokio::fs::create_dir_all(&dir).await.is_err() {
        return gagal("Gagal menyiapkan folder penyimpanan.");
    }

    let nama_simpan = format!("{}.{ext}", ringkas());
    let rel_path = format!("{rel_dir}/{nama_simpan}");
    let full = dir.join(&nama_simpan);
    if tokio::fs::write(&full, &bytes).await.is_err() {
        return gagal("Gagal menulis berkas.");
    }

    let uid = crate::auth::current_uid(&session).await.unwrap_or(0);
    let sha = format!("{:x}", Sha256::digest(&bytes));
    let q = sqlx::query(
        "INSERT INTO archive_docs
            (nomor, tanggal, jenis, tujuan, keterangan, original_name, stored_path, mime, size, sha256, created_by)
         VALUES (NULLIF($1,''), $2, NULLIF($3,''), NULLIF($4,''), NULLIF($5,''), $6, $7, $8, $9, $10, $11)",
    )
    .bind(nomor.trim())
    .bind(tgl)
    .bind(jenis.trim())
    .bind(tujuan.trim())
    .bind(keterangan.trim())
    .bind(&nama_asli)
    .bind(&rel_path)
    .bind(mime)
    .bind(bytes.len() as i64)
    .bind(&sha)
    .bind(uid)
    .execute(&st.pool)
    .await;

    if let Err(e) = q {
        let _ = tokio::fs::remove_file(&full).await;
        tracing::error!("simpan arsip: {e}");
        return gagal("Gagal menyimpan data arsip.");
    }

    let _ = sqlx::query(
        "INSERT INTO activity_log (user_id, aksi, target_tabel, payload)
         VALUES ($1, 'arsip_unggah', 'archive_docs', $2)",
    )
    .bind(uid)
    .bind(serde_json::json!({ "berkas": nama_asli, "nomor": nomor.trim() }))
    .execute(&st.pool)
    .await;

    Redirect::to("/arsip?ok=Dokumen+tersimpan").into_response()
}

fn gagal(pesan: &str) -> Response {
    Redirect::to(&format!("/arsip?err={}", urlencode(pesan))).into_response()
}

pub async fn unduh(State(st): State<AppState>, Path(id): Path<i64>) -> Response {
    let row: Option<(String, String, String)> = sqlx::query_as(
        "SELECT original_name, stored_path, mime FROM archive_docs WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&st.pool)
    .await
    .ok()
    .flatten();

    let Some((nama, rel, mime)) = row else {
        return StatusCode::NOT_FOUND.into_response();
    };

    let full: PathBuf = FsPath::new(&st.upload_dir).join(&rel);
    let kanon = match tokio::fs::canonicalize(&full).await {
        Ok(p) => p,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    let dasar = match tokio::fs::canonicalize(&st.upload_dir).await {
        Ok(p) => p,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    if !kanon.starts_with(&dasar) {
        return StatusCode::FORBIDDEN.into_response();
    }

    match tokio::fs::read(&kanon).await {
        Ok(isi) => (
            [
                (header::CONTENT_TYPE, mime.as_str()),
                (
                    header::CONTENT_DISPOSITION,
                    &*format!("inline; filename=\"{}\"", nama.replace('"', "")),
                ),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            Body::from(isi),
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
pub struct CsrfOnly {
    csrf: String,
}

pub async fn hapus(
    State(st): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
    axum::Form(f): axum::Form<CsrfOnly>,
) -> Response {
    if !csrf_valid(&session, &f.csrf).await {
        return Redirect::to("/arsip").into_response();
    }

    let rel: Option<String> = sqlx::query_scalar("SELECT stored_path FROM archive_docs WHERE id = $1")
        .bind(id)
        .fetch_optional(&st.pool)
        .await
        .ok()
        .flatten();

    if let Some(rel) = rel {
        let _ = tokio::fs::remove_file(FsPath::new(&st.upload_dir).join(&rel)).await;
        let _ = sqlx::query("DELETE FROM archive_docs WHERE id = $1")
            .bind(id)
            .execute(&st.pool)
            .await;
        let uid = crate::auth::current_uid(&session).await.unwrap_or(0);
        let _ = sqlx::query(
            "INSERT INTO activity_log (user_id, aksi, target_tabel, target_id)
             VALUES ($1, 'arsip_hapus', 'archive_docs', $2)",
        )
        .bind(uid)
        .bind(id)
        .execute(&st.pool)
        .await;
    }

    Redirect::to("/arsip?ok=Dokumen+dihapus").into_response()
}

fn ringkas() -> String {
    use rand::RngCore;
    let mut b = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}
