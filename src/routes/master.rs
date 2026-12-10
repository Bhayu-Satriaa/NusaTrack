//! CRUD master: jenis surat, mitra, pengaturan.

use crate::{
    auth::{csrf_token, csrf_valid, render},
    AppState,
};
use askama::Template;
use axum::{
    extract::{Form, Path, State},
    response::{IntoResponse, Redirect, Response},
};
use serde::Deserialize;
use tower_sessions::Session;

#[derive(sqlx::FromRow)]
pub struct Kategori {
    pub id: i64,
    pub kode: String,
    pub nama: String,
    pub pattern: String,
    pub seq_pad: i16,
    pub per_partner: bool,
    pub aktif: bool,
    pub terpakai: i64,
}

#[derive(sqlx::FromRow)]
pub struct Mitra {
    pub id: i64,
    pub kode: String,
    pub nama: String,
    pub aktif: bool,
    pub terpakai: i64,
}

#[derive(sqlx::FromRow)]
pub struct Setelan {
    pub key: String,
    pub value: String,
}

/// Urutan + label yang enak dibaca di halaman pengaturan.
const FIELD_SETELAN: &[(&str, &str)] = &[
    ("nama_pt", "Nama perusahaan"),
    ("kode_pt", "Kode perusahaan di nomor surat"),
    ("tagline", "Tagline di bawah nama"),
    ("alamat", "Alamat kantor"),
    ("telepon", "Telepon"),
    ("website", "Website"),
    ("kota", "Kota penandatanganan"),
    ("penandatangan", "Nama penandatangan"),
    ("jabatan_ttd", "Jabatan penandatangan"),
];

#[derive(Template)]
#[template(path = "categories.html")]
pub struct CategoriesPage<'a> {
    pub nama: &'a str,
    pub csrf: &'a str,
    pub daftar: Vec<Kategori>,
    pub error: Option<String>,
    pub ok: Option<String>,
}

#[derive(Template)]
#[template(path = "category_edit.html")]
pub struct CategoryEditPage<'a> {
    pub nama: &'a str,
    pub csrf: &'a str,
    pub k: Kategori,
}

#[derive(Template)]
#[template(path = "partners.html")]
pub struct PartnersPage<'a> {
    pub nama: &'a str,
    pub csrf: &'a str,
    pub daftar: Vec<Mitra>,
    pub error: Option<String>,
}

#[derive(Template)]
#[template(path = "settings.html")]
pub struct SettingsPage<'a> {
    pub nama: &'a str,
    pub csrf: &'a str,
    pub nama_pt: String,
    pub kode_pt: String,
    pub tagline: String,
    pub alamat: String,
    pub telepon: String,
    pub website: String,
    pub kota: String,
    pub penandatangan: String,
    pub jabatan_ttd: String,
    pub reuse_policy: &'a str,
    pub ok: bool,
}

fn ambil_setelan(rows: &[Setelan], k: &str) -> String {
    rows.iter()
        .find(|r| r.key == k)
        .map(|r| r.value.clone())
        .unwrap_or_default()
}

async fn user_nama(st: &AppState, session: &Session) -> String {
    let uid = crate::auth::current_uid(session).await.unwrap_or(0);
    sqlx::query_scalar("SELECT nama FROM users WHERE id = $1")
        .bind(uid)
        .fetch_one(&st.pool)
        .await
        .unwrap_or_else(|_| "?".into())
}

// ---------- jenis surat ----------

pub async fn categories(State(st): State<AppState>, session: Session) -> Response {
    let csrf = csrf_token(&session).await;
    let nama = user_nama(&st, &session).await;
    let daftar: Vec<Kategori> = sqlx::query_as(
        "SELECT c.id, c.kode, c.nama, c.pattern, c.seq_pad, c.per_partner, c.aktif,
                (SELECT count(*) FROM letters l WHERE l.category_id = c.id) AS terpakai
         FROM letter_categories c ORDER BY c.kode",
    )
    .fetch_all(&st.pool)
    .await
    .unwrap_or_default();

    render(CategoriesPage {
        nama: &nama,
        csrf: &csrf,
        daftar,
        error: None,
        ok: None,
    })
}

#[derive(Deserialize)]
pub struct KategoriForm {
    kode: String,
    nama: String,
    pattern: String,
    seq_pad: i16,
    #[serde(default)]
    per_partner: Option<String>,
    csrf: String,
}

pub async fn category_create(
    State(st): State<AppState>,
    session: Session,
    Form(f): Form<KategoriForm>,
) -> Response {
    let csrf = csrf_token(&session).await;
    let nama = user_nama(&st, &session).await;

    let error = if !csrf_valid(&session, &f.csrf).await {
        Some("Sesi kedaluwarsa, ulangi.".to_string())
    } else if f.kode.trim().is_empty() || f.pattern.trim().is_empty() {
        Some("Kode dan pattern wajib diisi.".to_string())
    } else if !f.pattern.contains("{SEQ}") {
        Some("Pattern wajib punya token {SEQ}.".to_string())
    } else {
        let r = sqlx::query(
            "INSERT INTO letter_categories (kode, nama, pattern, seq_pad, per_partner)
             VALUES (upper($1), $2, $3, $4, $5)",
        )
        .bind(f.kode.trim())
        .bind(f.nama.trim())
        .bind(f.pattern.trim())
        .bind(f.seq_pad)
        .bind(f.per_partner.is_some())
        .execute(&st.pool)
        .await;
        r.err().map(|e| {
            if e.to_string().contains("duplicate") {
                "Kode jenis surat sudah dipakai.".to_string()
            } else {
                format!("Gagal menyimpan: {e}")
            }
        })
    };

    let daftar: Vec<Kategori> = sqlx::query_as(
        "SELECT c.id, c.kode, c.nama, c.pattern, c.seq_pad, c.per_partner, c.aktif,
                (SELECT count(*) FROM letters l WHERE l.category_id = c.id) AS terpakai
         FROM letter_categories c ORDER BY c.kode",
    )
    .fetch_all(&st.pool)
    .await
    .unwrap_or_default();

    render(CategoriesPage {
        nama: &nama,
        csrf: &csrf,
        daftar,
        ok: if error.is_none() {
            Some("Jenis surat ditambahkan.".into())
        } else {
            None
        },
        error,
    })
}

pub async fn category_edit(
    State(st): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
) -> Response {
    let csrf = csrf_token(&session).await;
    let nama = user_nama(&st, &session).await;
    let k: Option<Kategori> = sqlx::query_as(
        "SELECT c.id, c.kode, c.nama, c.pattern, c.seq_pad, c.per_partner, c.aktif,
                (SELECT count(*) FROM letters l WHERE l.category_id = c.id) AS terpakai
         FROM letter_categories c WHERE c.id = $1",
    )
    .bind(id)
    .fetch_optional(&st.pool)
    .await
    .unwrap_or(None);

    match k {
        Some(k) => render(CategoryEditPage {
            nama: &nama,
            csrf: &csrf,
            k,
        }),
        None => Redirect::to("/jenis-surat").into_response(),
    }
}

#[derive(Deserialize)]
pub struct KategoriEditForm {
    nama: String,
    pattern: String,
    seq_pad: i16,
    #[serde(default)]
    per_partner: Option<String>,
    #[serde(default)]
    aktif: Option<String>,
    csrf: String,
}

pub async fn category_update(
    State(st): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
    Form(f): Form<KategoriEditForm>,
) -> Response {
    if !csrf_valid(&session, &f.csrf).await {
        return Redirect::to("/jenis-surat").into_response();
    }
    let _ = sqlx::query(
        "UPDATE letter_categories
         SET nama = $2, pattern = $3, seq_pad = $4, per_partner = $5, aktif = $6
         WHERE id = $1",
    )
    .bind(id)
    .bind(f.nama.trim())
    .bind(f.pattern.trim())
    .bind(f.seq_pad)
    .bind(f.per_partner.is_some())
    .bind(f.aktif.is_some())
    .execute(&st.pool)
    .await;
    Redirect::to("/jenis-surat").into_response()
}

// ---------- mitra ----------

pub async fn partners(State(st): State<AppState>, session: Session) -> Response {
    let csrf = csrf_token(&session).await;
    let nama = user_nama(&st, &session).await;
    let daftar: Vec<Mitra> = sqlx::query_as(
        "SELECT p.id, p.kode, p.nama, p.aktif,
                (SELECT count(*) FROM letters l WHERE l.partner_id = p.id) AS terpakai
         FROM partners p ORDER BY p.kode",
    )
    .fetch_all(&st.pool)
    .await
    .unwrap_or_default();

    render(PartnersPage {
        nama: &nama,
        csrf: &csrf,
        daftar,
        error: None,
    })
}

#[derive(Deserialize)]
pub struct MitraForm {
    kode: String,
    nama: String,
    csrf: String,
}

pub async fn partner_create(
    State(st): State<AppState>,
    session: Session,
    Form(f): Form<MitraForm>,
) -> Response {
    let csrf = csrf_token(&session).await;
    let nama = user_nama(&st, &session).await;

    let error = if !csrf_valid(&session, &f.csrf).await {
        Some("Sesi kedaluwarsa.".to_string())
    } else if f.kode.trim().is_empty() || f.nama.trim().is_empty() {
        Some("Kode dan nama mitra wajib diisi.".to_string())
    } else {
        sqlx::query("INSERT INTO partners (kode, nama) VALUES (upper($1), $2)")
            .bind(f.kode.trim())
            .bind(f.nama.trim())
            .execute(&st.pool)
            .await
            .err()
            .map(|e| {
                if e.to_string().contains("duplicate") {
                    "Kode mitra sudah dipakai.".to_string()
                } else {
                    format!("Gagal menyimpan: {e}")
                }
            })
    };

    let daftar: Vec<Mitra> = sqlx::query_as(
        "SELECT p.id, p.kode, p.nama, p.aktif,
                (SELECT count(*) FROM letters l WHERE l.partner_id = p.id) AS terpakai
         FROM partners p ORDER BY p.kode",
    )
    .fetch_all(&st.pool)
    .await
    .unwrap_or_default();

    render(PartnersPage {
        nama: &nama,
        csrf: &csrf,
        daftar,
        error,
    })
}

#[derive(Deserialize)]
pub struct CsrfOnly {
    csrf: String,
}

pub async fn partner_toggle(
    State(st): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
    Form(f): Form<CsrfOnly>,
) -> Response {
    if csrf_valid(&session, &f.csrf).await {
        let _ = sqlx::query("UPDATE partners SET aktif = NOT aktif WHERE id = $1")
            .bind(id)
            .execute(&st.pool)
            .await;
    }
    Redirect::to("/mitra").into_response()
}

// ---------- pengaturan ----------

pub async fn settings(State(st): State<AppState>, session: Session) -> Response {
    let csrf = csrf_token(&session).await;
    let nama = user_nama(&st, &session).await;
    let setelan: Vec<Setelan> = sqlx::query_as("SELECT key, value FROM settings ORDER BY key")
        .fetch_all(&st.pool)
        .await
        .unwrap_or_default();
    let reuse_policy = setelan
        .iter()
        .find(|s| s.key == "reuse_policy")
        .map(|s| s.value.clone())
        .unwrap_or_else(|| "draft_only".into());

    render(SettingsPage {
        nama: &nama,
        csrf: &csrf,
        nama_pt: ambil_setelan(&setelan, "nama_pt"),
        kode_pt: ambil_setelan(&setelan, "kode_pt"),
        tagline: ambil_setelan(&setelan, "tagline"),
        alamat: ambil_setelan(&setelan, "alamat"),
        telepon: ambil_setelan(&setelan, "telepon"),
        website: ambil_setelan(&setelan, "website"),
        kota: ambil_setelan(&setelan, "kota"),
        penandatangan: ambil_setelan(&setelan, "penandatangan"),
        jabatan_ttd: ambil_setelan(&setelan, "jabatan_ttd"),
        reuse_policy: &reuse_policy,
        ok: false,
    })
}

pub type SetelanForm = std::collections::HashMap<String, String>;

pub async fn settings_save(
    State(st): State<AppState>,
    session: Session,
    Form(f): Form<SetelanForm>,
) -> Response {
    let csrf = f.get("csrf").cloned().unwrap_or_default();
    let mut tersimpan = false;
    if csrf_valid(&session, &csrf).await {
        // hanya kunci yang dikenal yang boleh ditulis
        let mut kunci: Vec<&str> = FIELD_SETELAN.iter().map(|(k, _)| *k).collect();
        kunci.push("reuse_policy");

        for k in kunci {
            if let Some(v) = f.get(k) {
                let v = if k == "reuse_policy" && v != "always" {
                    "draft_only"
                } else {
                    v.trim()
                };
                let _ = sqlx::query(
                    "INSERT INTO settings (key, value) VALUES ($1, $2)
                     ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
                )
                .bind(k)
                .bind(v)
                .execute(&st.pool)
                .await
                .map(|_| tersimpan = true)
                .ok();
            }
        }
    }

    let csrf = csrf_token(&session).await;
    let nama = user_nama(&st, &session).await;
    let setelan: Vec<Setelan> = sqlx::query_as("SELECT key, value FROM settings ORDER BY key")
        .fetch_all(&st.pool)
        .await
        .unwrap_or_default();
    let reuse_policy = setelan
        .iter()
        .find(|s| s.key == "reuse_policy")
        .map(|s| s.value.clone())
        .unwrap_or_else(|| "draft_only".into());

    render(SettingsPage {
        nama: &nama,
        csrf: &csrf,
        nama_pt: ambil_setelan(&setelan, "nama_pt"),
        kode_pt: ambil_setelan(&setelan, "kode_pt"),
        tagline: ambil_setelan(&setelan, "tagline"),
        alamat: ambil_setelan(&setelan, "alamat"),
        telepon: ambil_setelan(&setelan, "telepon"),
        website: ambil_setelan(&setelan, "website"),
        kota: ambil_setelan(&setelan, "kota"),
        penandatangan: ambil_setelan(&setelan, "penandatangan"),
        jabatan_ttd: ambil_setelan(&setelan, "jabatan_ttd"),
        reuse_policy: &reuse_policy,
        ok: tersimpan,
    })
}
