//! Surat: ambil nomor, daftar, detail, batal.

use crate::{
    auth::{csrf_token, csrf_valid, render},
    numbering,
    AppState,
};
use askama::Template;
use axum::{
    extract::{Form, Path, Query, State},
    response::{IntoResponse, Redirect, Response},
};
use chrono::NaiveDate;
use serde::Deserialize;
use tower_sessions::Session;

#[derive(sqlx::FromRow)]
pub struct Surat {
    pub id: i64,
    pub nomor: String,
    pub kategori: String,
    pub kategori_kode: String,
    pub mitra: String,
    pub ref_no: String,
    pub tanggal_surat: NaiveDate,
    pub tujuan: String,
    pub keterangan: String,
    pub status: String,
    pub created_by: String,
}

#[derive(sqlx::FromRow)]
pub struct KategoriOpt {
    pub id: i64,
    pub kode: String,
    pub nama: String,
    pub per_partner: bool,
}

#[derive(sqlx::FromRow)]
pub struct MitraOpt {
    pub id: i64,
    pub kode: String,
    pub nama: String,
}

#[derive(Template)]
#[template(path = "letters.html")]
pub struct LettersPage<'a> {
    pub nama: &'a str,
    pub daftar: Vec<Surat>,
    pub q: &'a str,
    pub kategori: &'a str,
    pub status: &'a str,
    pub halaman: i64,
    pub total_halaman: i64,
    pub total: i64,
}

#[derive(Template)]
#[template(path = "letter_new.html")]
pub struct LetterNewPage<'a> {
    pub nama: &'a str,
    pub csrf: &'a str,
    pub kategori: Vec<KategoriOpt>,
    pub mitra: Vec<MitraOpt>,
    pub hari_ini: &'a str,
    pub error: Option<String>,
    pub terbit: Option<String>,
}

#[derive(Template)]
#[template(path = "letter_detail.html")]
pub struct LetterDetailPage<'a> {
    pub nama: &'a str,
    pub csrf: &'a str,
    pub s: Surat,
    pub reuse_policy: &'a str,
    pub error: Option<String>,
    pub lampiran: Vec<LampiranView>,
    /// ada kalau surat ini adalah invoice (terbit via API atau form)
    pub invoice_id: Option<i64>,
}

pub struct LampiranView {
    pub id: i64,
    pub nama: String,
    pub ukuran: String,
    pub mime: String,
}

async fn user_nama(st: &AppState, session: &Session) -> String {
    let uid = crate::auth::current_uid(session).await.unwrap_or(0);
    sqlx::query_scalar("SELECT nama FROM users WHERE id = $1")
        .bind(uid)
        .fetch_one(&st.pool)
        .await
        .unwrap_or_else(|_| "?".into())
}

const SELECT_SURAT: &str = "SELECT l.id, l.nomor, c.nama AS kategori, c.kode AS kategori_kode,
        COALESCE(p.nama, '-') AS mitra, COALESCE(l.ref_no, '-') AS ref_no,
        l.tanggal_surat, l.tujuan, COALESCE(l.keterangan, '-') AS keterangan,
        l.status::text AS status, u.nama AS created_by
 FROM letters l
 JOIN letter_categories c ON c.id = l.category_id
 LEFT JOIN partners p ON p.id = l.partner_id
 JOIN users u ON u.id = l.created_by";

#[derive(Deserialize)]
pub struct FilterSurat {
    #[serde(default)]
    q: String,
    #[serde(default)]
    kategori: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    page: i64,
}

pub async fn list(State(st): State<AppState>, session: Session, Query(f): Query<FilterSurat>) -> Response {
    let nama = user_nama(&st, &session).await;
    let per_page = 25i64;
    let page = f.page.max(1);
    let q = f.q.trim().to_string();

    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM letters l
         JOIN letter_categories c ON c.id = l.category_id
         WHERE ($1 = '' OR l.nomor ILIKE '%' || $1 || '%' OR l.tujuan ILIKE '%' || $1 || '%')
           AND ($2 = '' OR c.kode = $2)
           AND ($3 = '' OR l.status::text = $3)",
    )
    .bind(&q)
    .bind(&f.kategori)
    .bind(&f.status)
    .fetch_one(&st.pool)
    .await
    .unwrap_or(0);

    let daftar: Vec<Surat> = sqlx::query_as(&format!(
        "{SELECT_SURAT}
         WHERE ($1 = '' OR l.nomor ILIKE '%' || $1 || '%' OR l.tujuan ILIKE '%' || $1 || '%')
           AND ($2 = '' OR c.kode = $2)
           AND ($3 = '' OR l.status::text = $3)
         ORDER BY l.tanggal_surat DESC, l.id DESC
         LIMIT $4 OFFSET $5"
    ))
    .bind(&q)
    .bind(&f.kategori)
    .bind(&f.status)
    .bind(per_page)
    .bind((page - 1) * per_page)
    .fetch_all(&st.pool)
    .await
    .unwrap_or_default();

    render(LettersPage {
        nama: &nama,
        daftar,
        q: &q,
        kategori: &f.kategori,
        status: &f.status,
        halaman: page,
        total_halaman: ((total + per_page - 1) / per_page).max(1),
        total,
    })
}

pub async fn new_form(State(st): State<AppState>, session: Session) -> Response {
    let csrf = csrf_token(&session).await;
    let nama = user_nama(&st, &session).await;
    let kategori: Vec<KategoriOpt> = sqlx::query_as(
        "SELECT id, kode, nama, per_partner FROM letter_categories WHERE aktif ORDER BY kode",
    )
    .fetch_all(&st.pool)
    .await
    .unwrap_or_default();
    let mitra: Vec<MitraOpt> =
        sqlx::query_as("SELECT id, kode, nama FROM partners WHERE aktif ORDER BY kode")
            .fetch_all(&st.pool)
            .await
            .unwrap_or_default();

    render(LetterNewPage {
        nama: &nama,
        csrf: &csrf,
        kategori,
        mitra,
        hari_ini: &chrono::Local::now().format("%Y-%m-%d").to_string(),
        error: None,
        terbit: None,
    })
}

#[derive(Deserialize)]
pub struct SuratForm {
    category_id: i64,
    #[serde(default)]
    partner_id: Option<i64>,
    tanggal_surat: String,
    tujuan: String,
    #[serde(default)]
    keterangan: String,
    #[serde(default)]
    ref_no: String,
    csrf: String,
}

pub async fn create(State(st): State<AppState>, session: Session, Form(f): Form<SuratForm>) -> Response {
    let csrf = csrf_token(&session).await;
    let nama = user_nama(&st, &session).await;

    let mut error: Option<String> = None;
    let mut terbit: Option<String> = None;

    let tanggal = NaiveDate::parse_from_str(f.tanggal_surat.trim(), "%Y-%m-%d");
    if !csrf_valid(&session, &f.csrf).await {
        error = Some("Sesi kedaluwarsa, ulangi.".into());
    } else if f.tujuan.trim().is_empty() {
        error = Some("Tujuan wajib diisi.".into());
    } else if tanggal.is_err() {
        error = Some("Tanggal tidak valid.".into());
    }

    if error.is_none() {
        let tanggal = tanggal.unwrap();
        let uid = crate::auth::current_uid(&session).await.unwrap_or(0);
        let partner_id = f.partner_id.filter(|p| *p > 0);

        let mut tx = match st.pool.begin().await {
            Ok(t) => t,
            Err(e) => {
                return render(LetterNewPage {
                    nama: &nama,
                    csrf: &csrf,
                    kategori: vec![],
                    mitra: vec![],
                    hari_ini: &chrono::Local::now().format("%Y-%m-%d").to_string(),
                    error: Some(format!("DB: {e}")),
                    terbit: None,
                })
            }
        };

        match numbering::alokasi(&mut tx, f.category_id, partner_id, tanggal).await {
            Ok(a) => {
                let id: Result<i64, sqlx::Error> = sqlx::query_scalar(
                    "INSERT INTO letters (nomor, category_id, partner_id, ref_no, tanggal_surat,
                                          tujuan, keterangan, created_by)
                     VALUES ($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id",
                )
                .bind(&a.nomor)
                .bind(f.category_id)
                .bind(partner_id)
                .bind(if f.ref_no.trim().is_empty() { None } else { Some(f.ref_no.trim()) })
                .bind(tanggal)
                .bind(f.tujuan.trim())
                .bind(if f.keterangan.trim().is_empty() { None } else { Some(f.keterangan.trim()) })
                .bind(uid)
                .fetch_one(&mut *tx)
                .await;

                match id {
                    Err(e) => error = Some(format!("Gagal menyimpan surat: {e}")),
                    Ok(id) => {
                    let _ = sqlx::query("UPDATE number_usage SET letter_id = $1 WHERE category_id = $2 AND tahun = $3 AND seq = $4")
                        .bind(id)
                        .bind(f.category_id)
                        .bind(a.tahun)
                        .bind(a.seq)
                        .execute(&mut *tx)
                        .await;
                    let _ = sqlx::query(
                        "INSERT INTO activity_log (user_id, aksi, target_tabel, target_id, payload)
                         VALUES ($1, 'surat_terbit', 'letters', $2, $3)",
                    )
                    .bind(uid)
                    .bind(id)
                    .bind(serde_json::json!({ "nomor": a.nomor }))
                    .execute(&mut *tx)
                    .await;
                    match tx.commit().await {
                        Ok(_) => terbit = Some(a.nomor),
                        Err(e) => error = Some(format!("Commit gagal: {e}")),
                    }
                    }
                }
            }
            Err(e) => error = Some(format!("{e}")),
        }
    }

    if let Some(nomor) = terbit {
        return Redirect::to(&format!("/surat?q={}", urlencode(&nomor))).into_response();
    }

    let kategori: Vec<KategoriOpt> = sqlx::query_as(
        "SELECT id, kode, nama, per_partner FROM letter_categories WHERE aktif ORDER BY kode",
    )
    .fetch_all(&st.pool)
    .await
    .unwrap_or_default();
    let mitra: Vec<MitraOpt> =
        sqlx::query_as("SELECT id, kode, nama FROM partners WHERE aktif ORDER BY kode")
            .fetch_all(&st.pool)
            .await
            .unwrap_or_default();

    render(LetterNewPage {
        nama: &nama,
        csrf: &csrf,
        kategori,
        mitra,
        hari_ini: &chrono::Local::now().format("%Y-%m-%d").to_string(),
        error,
        terbit: None,
    })
}

fn urlencode(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => c.to_string(),
            _ => format!("%{:02X}", c as u32 & 0xff),
        })
        .collect()
}

#[derive(Deserialize, Default)]
pub struct DetailQuery {
    #[serde(default)]
    err: String,
}

pub async fn detail(
    State(st): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
    Query(dq): Query<DetailQuery>,
) -> Response {
    let csrf = csrf_token(&session).await;
    let nama = user_nama(&st, &session).await;
    let s: Option<Surat> = sqlx::query_as(&format!("{SELECT_SURAT} WHERE l.id = $1"))
        .bind(id)
        .fetch_optional(&st.pool)
        .await
        .unwrap_or(None);

    let policy: String = sqlx::query_scalar("SELECT value FROM settings WHERE key = 'reuse_policy'")
        .fetch_optional(&st.pool)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| "draft_only".into());

    let lampiran: Vec<LampiranView> =
        sqlx::query_as::<_, (i64, String, i64, String)>(
            "SELECT id, original_name, size, mime FROM attachments
             WHERE letter_id = $1 ORDER BY id",
        )
        .bind(id)
        .fetch_all(&st.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|(id, nama, size, mime)| LampiranView {
            id,
            nama,
            ukuran: super::attachments::ukuran_manusia(size),
            mime,
        })
        .collect();

    let invoice_id: Option<i64> =
        sqlx::query_scalar("SELECT id FROM invoices WHERE letter_id = $1")
            .bind(id)
            .fetch_optional(&st.pool)
            .await
            .ok()
            .flatten();

    match s {
        Some(s) => render(LetterDetailPage {
            nama: &nama,
            csrf: &csrf,
            s,
            reuse_policy: &policy,
            lampiran,
            invoice_id,
            error: if dq.err == "nomor_hangus" {
                Some(
                    "Surat ini sudah terkirim, jadi nomornya hangus dan tidak bisa dipakai ulang. \
                     Ubah kebijakan di Pengaturan kalau memang ingin dipakai ulang."
                        .to_string(),
                )
            } else if !dq.err.is_empty() {
                Some(dq.err.clone())
            } else {
                None
            },
        }),
        None => Redirect::to("/surat").into_response(),
    }
}

#[derive(Deserialize)]
pub struct BatalForm {
    csrf: String,
}

pub async fn cancel(
    State(st): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
    Form(f): Form<BatalForm>,
) -> Response {
    if !csrf_valid(&session, &f.csrf).await {
        return Redirect::to(&format!("/surat/{id}")).into_response();
    }

    let policy: String = sqlx::query_scalar("SELECT value FROM settings WHERE key = 'reuse_policy'")
        .fetch_optional(&st.pool)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| "draft_only".into());

    let mut tx = match st.pool.begin().await {
        Ok(t) => t,
        Err(_) => return Redirect::to(&format!("/surat/{id}")).into_response(),
    };

    let status: Option<String> =
        sqlx::query_scalar("SELECT status::text FROM letters WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .ok()
            .flatten();

    let Some(status) = status else {
        return Redirect::to("/surat").into_response();
    };

    if status == "batal" {
        return Redirect::to(&format!("/surat/{id}")).into_response();
    }
    // draft_only: nomor yang sudah keluar tidak boleh dipakai ulang
    if policy == "draft_only" && status != "draft" {
        return Redirect::to(&format!("/surat/{id}?err=nomor_hangus")).into_response();
    }

    let _ = sqlx::query("UPDATE letters SET status = 'batal', updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await;
    let _ = sqlx::query("DELETE FROM number_usage WHERE letter_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await;
    let uid = crate::auth::current_uid(&session).await.unwrap_or(0);
    let _ = sqlx::query(
        "INSERT INTO activity_log (user_id, aksi, target_tabel, target_id)
         VALUES ($1, 'surat_batal', 'letters', $2)",
    )
    .bind(uid)
    .bind(id)
    .execute(&mut *tx)
    .await;

    let _ = tx.commit().await;
    Redirect::to(&format!("/surat/{id}")).into_response()
}

/// Tandai surat sudah diserahkan ke mitra. Setelah ini nomor tidak boleh
/// dipakai ulang kalau reuse_policy = draft_only.
pub async fn kirim(
    State(st): State<AppState>,
    session: Session,
    Path(id): Path<i64>,
    Form(f): Form<BatalForm>,
) -> Response {
    if !csrf_valid(&session, &f.csrf).await {
        return Redirect::to(&format!("/surat/{id}")).into_response();
    }

    let status: Option<String> = sqlx::query_scalar("SELECT status::text FROM letters WHERE id = $1")
        .bind(id)
        .fetch_optional(&st.pool)
        .await
        .ok()
        .flatten();

    if status.as_deref() == Some("draft") {
        let _ = sqlx::query("UPDATE letters SET status = 'terkirim', updated_at = now() WHERE id = $1")
            .bind(id)
            .execute(&st.pool)
            .await;
        let uid = crate::auth::current_uid(&session).await.unwrap_or(0);
        let _ = sqlx::query(
            "INSERT INTO activity_log (user_id, aksi, target_tabel, target_id)
             VALUES ($1, 'surat_terkirim', 'letters', $2)",
        )
        .bind(uid)
        .bind(id)
        .execute(&st.pool)
        .await;
    }
    Redirect::to(&format!("/surat/{id}")).into_response()
}
