//! API untuk bot / integrasi. Cakupan sengaja sempit: buat invoice, ambil PDF.
//! Auth: Bearer token yang di-hash SHA-256 di tabel api_tokens.

use crate::{numbering, pdf, uang, AppState};
use axum::{
    body::Body,
    extract::{Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

fn hash_token(t: &str) -> String {
    format!("{:x}", Sha256::digest(t.as_bytes()))
}

/// Middleware untuk semua route /api/v1. Dijalankan sebelum body di-parse,
/// supaya permintaan tanpa token dapat 401 (bukan 422 soal validasi field).
pub async fn wajib_token(
    State(st): State<AppState>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    match cek_token(&st, req.headers()).await {
        Ok(()) => next.run(req).await,
        Err(e) => e,
    }
}

/// Cocokkan header Authorization dengan token aktif. Sekalian catat last_used_at.
async fn cek_token(st: &AppState, headers: &HeaderMap) -> Result<(), Response> {
    let raw = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|s| s.trim().to_string());

    let Some(raw) = raw else {
        return Err(gagal(StatusCode::UNAUTHORIZED, "token tidak ada"));
    };
    if raw.is_empty() {
        return Err(gagal(StatusCode::UNAUTHORIZED, "token kosong"));
    }

    let id: Option<i64> = sqlx::query_scalar(
        "UPDATE api_tokens SET last_used_at = now()
         WHERE token_hash = $1 AND aktif RETURNING id",
    )
    .bind(hash_token(&raw))
    .fetch_optional(&st.pool)
    .await
    .ok()
    .flatten();

    match id {
        Some(_) => Ok(()),
        None => Err(gagal(StatusCode::UNAUTHORIZED, "token tidak dikenal")),
    }
}

fn gagal(code: StatusCode, pesan: &str) -> Response {
    (code, Json(serde_json::json!({ "error": pesan }))).into_response()
}

#[derive(Deserialize)]
pub struct Klien {
    pub nama: String,
    #[serde(default)]
    pub alamat: Option<String>,
    #[serde(default)]
    pub npwp: Option<String>,
}

#[derive(Deserialize)]
pub struct Item {
    pub deskripsi: String,
    pub qty: i64,
    #[serde(default)]
    pub satuan: Option<String>,
    pub harga: i64,
}

#[derive(Deserialize)]
pub struct BuatInvoice {
    /// format YYYY-MM-DD. Kosong = hari ini.
    #[serde(default)]
    pub tanggal: Option<String>,
    pub klien: Klien,
    #[serde(default)]
    pub ref_mitra: Option<String>,
    #[serde(default)]
    pub tempo_hari: Option<i16>,
    #[serde(default)]
    pub ppn_rate: Option<i16>,
    pub items: Vec<Item>,
    #[serde(default)]
    pub keterangan: Option<String>,
    #[serde(default)]
    pub partner_id: Option<i64>,
}

#[derive(Serialize)]
pub struct HasilInvoice {
    pub nomor: String,
    pub invoice_id: i64,
    pub letter_id: i64,
    pub dpp: i64,
    pub ppn: i64,
    pub total: i64,
    pub terbilang: String,
    pub pdf_url: String,
    /// true kalau permintaan ini mengulang idempotency key yang sudah ada
    pub idempotent: bool,
}

/// PPN dibulatkan ke rupiah terdekat.
fn hitung_ppn(dpp: i64, rate: i16) -> i64 {
    if rate <= 0 {
        return 0;
    }
    let rate = rate as i128;
    (((dpp as i128) * rate + 50) / 100) as i64
}

async fn setting(pool: &PgPool, key: &str, default: &str) -> String {
    sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = $1")
        .bind(key)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| default.to_string())
}

pub async fn buat_invoice(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<BuatInvoice>,
) -> Response {
    let _ = &headers; // dipakai untuk Idempotency-Key di bawah
    // --- validasi masukan: uang tidak boleh ditebak ---
    if body.klien.nama.trim().is_empty() {
        return gagal(StatusCode::BAD_REQUEST, "nama klien wajib");
    }
    if body.items.is_empty() {
        return gagal(StatusCode::BAD_REQUEST, "minimal satu item");
    }
    if let Some(it) = body.items.iter().find(|i| i.qty <= 0 || i.harga < 0 || i.deskripsi.trim().is_empty()) {
        return gagal(
            StatusCode::BAD_REQUEST,
            &format!("item tidak valid: {}", it.deskripsi),
        );
    }

    let idem = headers
        .get("Idempotency-Key")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    // --- idempotency: permintaan ulang mengembalikan hasil yang sama ---
    if let Some(k) = &idem {
        if let Some((inv, letter, nomor, dpp, ppn, total, terbilang)) =
            sqlx::query_as::<_, (i64, i64, String, i64, i64, i64, String)>(
                "SELECT i.id, i.letter_id, l.nomor, i.dpp, i.ppn, i.total, i.terbilang
                 FROM invoices i JOIN letters l ON l.id = i.letter_id
                 WHERE i.idempotency_key = $1",
            )
            .bind(k)
            .fetch_optional(&st.pool)
            .await
            .ok()
            .flatten()
        {
            return Json(HasilInvoice {
                nomor,
                invoice_id: inv,
                letter_id: letter,
                dpp,
                ppn,
                total,
                terbilang,
                pdf_url: format!("/api/v1/invoices/{inv}/pdf"),
                idempotent: true,
            })
            .into_response();
        }
    }

    // --- hitung (server yang menentukan, bukan pemanggil) ---
    let dpp: i64 = body.items.iter().map(|i| i.qty * i.harga).sum();
    if dpp <= 0 {
        return gagal(StatusCode::BAD_REQUEST, "total item harus lebih dari 0");
    }
    let rate = match body.ppn_rate {
        Some(r) => r,
        None => setting(&st.pool, "ppn_rate", "11").await.parse().unwrap_or(11),
    };
    let ppn = hitung_ppn(dpp, rate);
    let total = dpp + ppn;
    let terbilang = uang::terbilang_rupiah(total);

    let tanggal = match body.tanggal.as_deref().map(|t| NaiveDate::parse_from_str(t, "%Y-%m-%d")) {
        Some(Ok(d)) => d,
        Some(Err(_)) => return gagal(StatusCode::BAD_REQUEST, "tanggal harus YYYY-MM-DD"),
        None => chrono::Local::now().date_naive(),
    };

    let kategori_id: Option<i64> =
        sqlx::query_scalar("SELECT id FROM letter_categories WHERE upper(kode) = 'INV' AND aktif")
            .fetch_optional(&st.pool)
            .await
            .ok()
            .flatten();
    let Some(kategori_id) = kategori_id else {
        return gagal(StatusCode::INTERNAL_SERVER_ERROR, "jenis surat INV belum ada");
    };

    let pembuat: i64 = sqlx::query_scalar("SELECT min(id) FROM users")
        .fetch_one(&st.pool)
        .await
        .unwrap_or(1);

    let tempo = body
        .tempo_hari
        .unwrap_or_else(|| 0);
    let tempo = if tempo > 0 {
        tempo
    } else {
        setting(&st.pool, "tempo_hari", "3").await.parse().unwrap_or(3)
    };
    let rekening = format!(
        "{} {} A/N {}",
        setting(&st.pool, "bank_nama", "").await,
        setting(&st.pool, "bank_rekening", "").await,
        setting(&st.pool, "bank_atas_nama", "").await
    )
    .trim()
    .to_string();

    // --- satu transaksi: nomor + surat + invoice + item ---
    let mut tx = match st.pool.begin().await {
        Ok(t) => t,
        Err(e) => return gagal(StatusCode::INTERNAL_SERVER_ERROR, &format!("db: {e}")),
    };

    let alokasi = match numbering::alokasi(&mut tx, kategori_id, body.partner_id, tanggal).await {
        Ok(a) => a,
        Err(e) => return gagal(StatusCode::BAD_REQUEST, &format!("{e}")),
    };

    let letter_id: i64 = match sqlx::query_scalar(
        "INSERT INTO letters (nomor, category_id, partner_id, ref_no, tanggal_surat,
                              tujuan, keterangan, status, created_by)
         VALUES ($1,$2,$3,$4,$5,$6,$7,'draft',$8) RETURNING id",
    )
    .bind(&alokasi.nomor)
    .bind(kategori_id)
    .bind(body.partner_id)
    .bind(body.ref_mitra.as_deref())
    .bind(tanggal)
    .bind(body.klien.nama.trim())
    .bind(body.keterangan.as_deref())
    .bind(pembuat)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(id) => id,
        Err(e) => return gagal(StatusCode::INTERNAL_SERVER_ERROR, &format!("simpan surat: {e}")),
    };

    let invoice_id: i64 = match sqlx::query_scalar(
        "INSERT INTO invoices (letter_id, nama_klien, alamat_klien, npwp_klien, ref_mitra,
                               dpp, ppn_rate, ppn, total, terbilang, tempo_hari, rekening,
                               idempotency_key)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13) RETURNING id",
    )
    .bind(letter_id)
    .bind(body.klien.nama.trim())
    .bind(body.klien.alamat.as_deref())
    .bind(body.klien.npwp.as_deref())
    .bind(body.ref_mitra.as_deref())
    .bind(dpp)
    .bind(rate)
    .bind(ppn)
    .bind(total)
    .bind(&terbilang)
    .bind(tempo)
    .bind(&rekening)
    .bind(&idem)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(id) => id,
        Err(e) => {
            let m = e.to_string();
            if m.contains("idempotency") {
                return gagal(StatusCode::CONFLICT, "idempotency key sudah dipakai");
            }
            return gagal(StatusCode::INTERNAL_SERVER_ERROR, &format!("simpan invoice: {m}"));
        }
    };

    for (i, it) in body.items.iter().enumerate() {
        let _ = sqlx::query(
            "INSERT INTO invoice_items (invoice_id, urutan, deskripsi, qty, satuan, harga_satuan, jumlah)
             VALUES ($1,$2,$3,$4,$5,$6,$7)",
        )
        .bind(invoice_id)
        .bind((i + 1) as i16)
        .bind(it.deskripsi.trim())
        .bind(it.qty)
        .bind(it.satuan.as_deref())
        .bind(it.harga)
        .bind(it.qty * it.harga)
        .execute(&mut *tx)
        .await;
    }

    let _ = sqlx::query("UPDATE number_usage SET letter_id = $1 WHERE category_id = $2 AND tahun = $3 AND seq = $4")
        .bind(letter_id)
        .bind(kategori_id)
        .bind(alokasi.tahun)
        .bind(alokasi.seq)
        .execute(&mut *tx)
        .await;

    let _ = sqlx::query(
        "INSERT INTO activity_log (user_id, aksi, target_tabel, target_id, payload)
         VALUES ($1, 'invoice_api', 'invoices', $2, $3)",
    )
    .bind(pembuat)
    .bind(invoice_id)
    .bind(serde_json::json!({ "nomor": alokasi.nomor, "total": total }))
    .execute(&mut *tx)
    .await;

    if let Err(e) = tx.commit().await {
        return gagal(StatusCode::INTERNAL_SERVER_ERROR, &format!("commit: {e}"));
    }

    Json(HasilInvoice {
        nomor: alokasi.nomor,
        invoice_id,
        letter_id,
        dpp,
        ppn,
        total,
        terbilang,
        pdf_url: format!("/api/v1/invoices/{invoice_id}/pdf"),
        idempotent: false,
    })
    .into_response()
}

pub async fn pdf_invoice(State(st): State<AppState>, Path(id): Path<i64>) -> Response {
    match pdf::invoice_pdf(&st, id).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "application/pdf"),
                (header::CONTENT_DISPOSITION, "inline; filename=\"invoice.pdf\""),
            ],
            Body::from(bytes),
        )
            .into_response(),
        Err(e) => gagal(StatusCode::NOT_FOUND, &format!("{e}")),
    }
}

/// Buat token baru. Dipanggil dari subcommand `nusatrack api-token <nama>`.
pub async fn buat_token(pool: &PgPool, nama: &str) -> anyhow::Result<String> {
    use rand::RngCore;
    let mut b = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut b);
    let token: String = b.iter().map(|x| format!("{x:02x}")).collect();
    sqlx::query("INSERT INTO api_tokens (nama, token_hash) VALUES ($1, $2)")
        .bind(nama)
        .bind(hash_token(&token))
        .execute(pool)
        .await?;
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ppn_bulat() {
        assert_eq!(hitung_ppn(22_474_620, 11), 2_472_208); // sama dengan invoice asli
        assert_eq!(hitung_ppn(2_087_044, 11), 229_575);
        assert_eq!(hitung_ppn(1000, 0), 0);
        assert_eq!(hitung_ppn(1000, 12), 120);
    }
}

/// Hitung tanpa menyimpan. Dipakai bot untuk menampilkan ringkasan sebelum
/// user menekan "kirim" — angka tetap dari server, bukan dari model.
pub async fn preview_invoice(
    State(st): State<AppState>,
    Json(body): Json<BuatInvoice>,
) -> Response {
    if body.klien.nama.trim().is_empty() {
        return gagal(StatusCode::BAD_REQUEST, "nama klien wajib");
    }
    if body.items.is_empty() {
        return gagal(StatusCode::BAD_REQUEST, "minimal satu item");
    }
    if let Some(it) = body.items.iter().find(|i| i.qty <= 0 || i.harga < 0 || i.deskripsi.trim().is_empty()) {
        return gagal(StatusCode::BAD_REQUEST, &format!("item tidak valid: {}", it.deskripsi));
    }

    let dpp: i64 = body.items.iter().map(|i| i.qty * i.harga).sum();
    if dpp <= 0 {
        return gagal(StatusCode::BAD_REQUEST, "total item harus lebih dari 0");
    }
    let rate = match body.ppn_rate {
        Some(r) => r,
        None => setting(&st.pool, "ppn_rate", "11").await.parse().unwrap_or(11),
    };
    let ppn = hitung_ppn(dpp, rate);
    let total = dpp + ppn;
    let tempo = match body.tempo_hari.filter(|t| *t > 0) {
        Some(t) => t,
        None => setting(&st.pool, "tempo_hari", "3").await.parse().unwrap_or(3),
    };

    let rincian: Vec<serde_json::Value> = body
        .items
        .iter()
        .map(|i| {
            serde_json::json!({
                "deskripsi": i.deskripsi.trim(),
                "qty": i.qty,
                "satuan": i.satuan.clone().unwrap_or_default(),
                "harga": i.harga,
                "harga_teks": uang::rupiah(i.harga),
                "jumlah": i.qty * i.harga,
                "jumlah_teks": uang::rupiah(i.qty * i.harga),
            })
        })
        .collect();

    Json(serde_json::json!({
        "klien": body.klien.nama.trim(),
        "tanggal": body.tanggal.clone().unwrap_or_else(|| chrono::Local::now().date_naive().to_string()),
        "tempo_hari": tempo,
        "ppn_rate": rate,
        "items": rincian,
        "dpp": dpp,
        "dpp_teks": uang::rupiah(dpp),
        "ppn": ppn,
        "ppn_teks": uang::rupiah(ppn),
        "total": total,
        "total_teks": uang::rupiah(total),
        "terbilang": uang::terbilang_rupiah(total),
    }))
    .into_response()
}
