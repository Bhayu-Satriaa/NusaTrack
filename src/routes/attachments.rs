//! Lampiran surat: upload (pdf/jpg/png/docx), unduh, hapus.
//! File disimpan di luar webroot; akses selalu lewat handler yang butuh login.

use crate::{
    auth::csrf_valid,
    AppState,
};
use axum::{
    body::Body,
    extract::{Multipart, Path, State},
    http::{header, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use sha2::{Digest, Sha256};
use std::path::{Path as FsPath, PathBuf};
use tower_sessions::Session;

const MAX_BYTES: usize = 10 * 1024 * 1024;

/// (mime tersimpan, ekstensi, label) — dicek dari isi file, bukan nama.
pub fn jenis_diizinkan(byte: &[u8]) -> Option<(&'static str, &'static str)> {
    let k = infer::get(byte)?;
    match k.mime_type() {
        "application/pdf" => Some(("application/pdf", "pdf")),
        "image/jpeg" => Some(("image/jpeg", "jpg")),
        "image/png" => Some(("image/png", "png")),
        // docx = zip container
        "application/zip" => Some((
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "docx",
        )),
        _ => None,
    }
}

pub async fn upload(
    State(st): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
    mut mp: Multipart,
) -> Response {
    let mut csrf = String::new();
    let mut isi: Option<Vec<u8>> = None;
    let mut nama_asli = String::new();

    while let Ok(Some(field)) = mp.next_field().await {
        match field.name() {
            Some("csrf") => csrf = field.text().await.unwrap_or_default(),
            Some("file") => {
                nama_asli = field
                    .file_name()
                    .unwrap_or("lampiran")
                    .to_string()
                    .chars()
                    .take(200)
                    .collect();
                match field.bytes().await {
                    Ok(b) => isi = Some(b.to_vec()),
                    Err(_) => return gagal(&id, "File terlalu besar atau gagal dibaca."),
                }
            }
            _ => {}
        }
    }

    if !csrf_valid(&session, &csrf).await {
        return gagal(&id, "Sesi kedaluwarsa.");
    }

    let Some(bytes) = isi else {
        return gagal(&id, "Tidak ada file yang dikirim.");
    };
    if bytes.len() > MAX_BYTES {
        return gagal(&id, "Ukuran maksimal 10 MB.");
    }
    let Some((mime, ext)) = jenis_diizinkan(&bytes) else {
        return gagal(&id, "Hanya PDF, JPG, PNG, atau DOCX.");
    };

    let now = chrono::Local::now();
    let rel = format!("{}/{:02}", now.format("%Y"), now.format("%m"));
    let dir = FsPath::new(&st.upload_dir).join(&rel);
    if let Err(e) = tokio::fs::create_dir_all(&dir).await {
        tracing::error!("buat folder upload: {e}");
        return gagal(&id, "Gagal menyiapkan folder penyimpanan.");
    }

    let nama_simpan = format!("{}.{ext}", uuid_ringkas());
    let rel_path = format!("{rel}/{nama_simpan}");
    let full = dir.join(&nama_simpan);
    if tokio::fs::write(&full, &bytes).await.is_err() {
        return gagal(&id, "Gagal menulis file.");
    }

    let sha = format!("{:x}", Sha256::digest(&bytes));

    let q = sqlx::query(
        "INSERT INTO attachments (letter_id, original_name, stored_path, mime, size, sha256)
         VALUES ($1,$2,$3,$4,$5,$6)",
    )
    .bind(id)
    .bind(&nama_asli)
    .bind(&rel_path)
    .bind(mime)
    .bind(bytes.len() as i64)
    .bind(&sha)
    .execute(&st.pool)
    .await;

    if let Err(e) = q {
        // jangan tinggalkan file yatim
        let _ = tokio::fs::remove_file(&full).await;
        tracing::error!("simpan lampiran: {e}");
        return gagal(&id, "Gagal menyimpan data lampiran.");
    }

    let uid = crate::auth::current_uid(&session).await.unwrap_or(0);
    let _ = sqlx::query(
        "INSERT INTO activity_log (user_id, aksi, target_tabel, target_id, payload)
         VALUES ($1, 'lampiran_unggah', 'attachments', $2, $3)",
    )
    .bind(uid)
    .bind(id)
    .bind(serde_json::json!({ "nama": nama_asli, "mime": mime, "size": bytes.len() }))
    .execute(&st.pool)
    .await;

    Redirect::to(&format!("/surat/{id}")).into_response()
}

fn gagal(id: &i64, pesan: &str) -> Response {
    Redirect::to(&format!("/surat/{id}?err={}", urlencode(pesan))).into_response()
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

fn uuid_ringkas() -> String {
    use rand::RngCore;
    let mut b = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub async fn unduh(State(st): State<AppState>, Path((id, aid)): Path<(i64, i64)>) -> Response {
    let row: Option<(String, String, String)> = sqlx::query_as(
        "SELECT original_name, stored_path, mime FROM attachments
         WHERE id = $1 AND letter_id = $2",
    )
    .bind(aid)
    .bind(id)
    .fetch_optional(&st.pool)
    .await
    .ok()
    .flatten();

    let Some((nama, rel, mime)) = row else {
        return StatusCode::NOT_FOUND.into_response();
    };

    // cegah path traversal: hanya boleh di dalam upload_dir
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
                    &*format!("attachment; filename=\"{}\"", nama.replace('"', "")),
                ),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            Body::from(isi),
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn hapus(
    State(st): State<AppState>,
    session: Session,
    Path((id, aid)): Path<(i64, i64)>,
    axum::Form(f): axum::Form<CsrfOnly>,
) -> Response {
    if !csrf_valid(&session, &f.csrf).await {
        return Redirect::to(&format!("/surat/{id}")).into_response();
    }

    let row: Option<String> =
        sqlx::query_scalar("SELECT stored_path FROM attachments WHERE id = $1 AND letter_id = $2")
            .bind(aid)
            .bind(id)
            .fetch_optional(&st.pool)
            .await
            .ok()
            .flatten();

    if let Some(rel) = row {
        let full = FsPath::new(&st.upload_dir).join(&rel);
        let _ = tokio::fs::remove_file(&full).await;
        let _ = sqlx::query("DELETE FROM attachments WHERE id = $1")
            .bind(aid)
            .execute(&st.pool)
            .await;
    }
    Redirect::to(&format!("/surat/{id}")).into_response()
}

#[derive(serde::Deserialize)]
pub struct CsrfOnly {
    pub csrf: String,
}

/// Dipakai halaman detail untuk daftar lampiran.
#[derive(sqlx::FromRow)]
pub struct Lampiran {
    pub id: i64,
    pub original_name: String,
    pub mime: String,
    pub size: i64,
}

pub fn ukuran_manusia(b: i64) -> String {
    match b {
        b if b >= 1_048_576 => format!("{:.1} MB", b as f64 / 1_048_576.0),
        b if b >= 1024 => format!("{:.0} KB", b as f64 / 1024.0),
        b => format!("{b} B"),
    }
}
