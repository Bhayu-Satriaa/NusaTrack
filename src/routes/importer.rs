//! Impor data lama dari CSV (hasil "Download > Comma separated values" dari Google Sheet).
//!
//! Alur dua langkah: unggah CSV -> semua baris masuk staging (import_rows) dengan
//! status error per baris -> admin lihat pratinjau -> baru commit.
//! Nomor lama dipakai apa adanya; seq diambil dari nomor, bukan dialokasikan ulang.

use crate::{
    auth::{csrf_valid, render},
    AppState,
};
use askama::Template;
use axum::{
    extract::{Multipart, Path, Query, State},
    response::{IntoResponse, Redirect, Response},
};
use chrono::NaiveDate;
use tower_sessions::Session;

#[derive(sqlx::FromRow)]
pub struct BarisImpor {
    pub baris_ke: i32,
    pub tanggal: Option<NaiveDate>,
    pub nomor: String,
    pub kategori: String,
    pub tujuan: String,
    pub status: String,
    pub pesan: String,
}

#[derive(Template)]
#[template(path = "import.html")]
pub struct ImportPage<'a> {
    pub nama: &'a str,
    pub csrf: &'a str,
    pub batch: Option<i64>,
    pub nama_file: &'a str,
    pub baris: Vec<BarisImpor>,
    pub jumlah_ok: usize,
    pub jumlah_error: usize,
    pub selesai: bool,
    pub pesan: Option<String>,
}

async fn user_nama(st: &AppState, session: &Session) -> String {
    let uid = crate::auth::current_uid(session).await.unwrap_or(0);
    sqlx::query_scalar("SELECT nama FROM users WHERE id = $1")
        .bind(uid)
        .fetch_one(&st.pool)
        .await
        .unwrap_or_else(|_| "?".into())
}

async fn halaman(st: &AppState, session: &Session, batch: Option<i64>, pesan: Option<String>) -> Response {
    let csrf = crate::auth::csrf_token(session).await;
    let nama = user_nama(st, session).await;

    let Some(batch_id) = batch else {
        return render(ImportPage {
            nama: &nama,
            csrf: &csrf,
            batch: None,
            nama_file: "",
            baris: vec![],
            jumlah_ok: 0,
            jumlah_error: 0,
            selesai: false,
            pesan,
        });
    };

    let nama_file: String = sqlx::query_scalar("SELECT nama_file FROM import_batches WHERE id = $1")
        .bind(batch_id)
        .fetch_optional(&st.pool)
        .await
        .ok()
        .flatten()
        .unwrap_or_default();

    let selesai: bool = sqlx::query_scalar("SELECT committed_at IS NOT NULL FROM import_batches WHERE id = $1")
        .bind(batch_id)
        .fetch_optional(&st.pool)
        .await
        .ok()
        .flatten()
        .unwrap_or(false);

    let baris: Vec<BarisImpor> = sqlx::query_as(
        "SELECT r.baris_ke, r.tanggal, COALESCE(r.nomor,'') AS nomor,
                COALESCE(c.kode,'?') AS kategori, COALESCE(r.tujuan,'') AS tujuan,
                CASE WHEN r.error IS NULL THEN 'ok' ELSE 'error' END AS status,
                COALESCE(r.error, '') AS pesan
         FROM import_rows r
         LEFT JOIN letter_categories c ON c.id = r.kategori_id
         WHERE r.batch_id = $1 ORDER BY r.baris_ke LIMIT 500",
    )
    .bind(batch_id)
    .fetch_all(&st.pool)
    .await
    .unwrap_or_default();

    let jumlah_ok = baris.iter().filter(|b| b.status == "ok").count();
    let jumlah_error = baris.len() - jumlah_ok;

    render(ImportPage {
        nama: &nama,
        csrf: &csrf,
        batch: Some(batch_id),
        nama_file: &nama_file,
        baris,
        jumlah_ok,
        jumlah_error,
        selesai,
        pesan,
    })
}

pub async fn form(State(st): State<AppState>, session: Session) -> Response {
    halaman(&st, &session, None, None).await
}

pub async fn unggah(
    State(st): State<AppState>,
    session: Session,
    mut mp: Multipart,
) -> Response {
    let mut csrf = String::new();
    let mut isi = String::new();
    let mut nama_file = String::from("data.csv");

    while let Ok(Some(f)) = mp.next_field().await {
        match f.name() {
            Some("csrf") => csrf = f.text().await.unwrap_or_default(),
            Some("file") => {
                nama_file = f.file_name().unwrap_or("data.csv").to_string();
                isi = f.text().await.unwrap_or_default();
            }
            _ => {}
        }
    }

    if !csrf_valid(&session, &csrf).await {
        return halaman(&st, &session, None, Some("Sesi kedaluwarsa.".into())).await;
    }
    if isi.trim().is_empty() {
        return halaman(&st, &session, None, Some("File kosong atau bukan CSV.".into())).await;
    }

    let uid = crate::auth::current_uid(&session).await.unwrap_or(0);
    let batch: i64 = match sqlx::query_scalar(
        "INSERT INTO import_batches (user_id, nama_file) VALUES ($1, $2) RETURNING id",
    )
    .bind(uid)
    .bind(&nama_file)
    .fetch_one(&st.pool)
    .await
    {
        Ok(id) => id,
        Err(e) => {
            tracing::error!("batch impor: {e}");
            return halaman(&st, &session, None, Some("Gagal membuat sesi impor.".into())).await;
        }
    };

    let (header, data) = urai_csv(&isi);
    let kolom = Kolom::deteksi(&header);

    for (i, sel) in data.iter().enumerate() {
        let baris_ke = (i + 2) as i32; // +2: baris 1 = header, baris pertama data = 2
        let hasil = kolom.petakan(sel).await;
        let _ = sqlx::query(
            "INSERT INTO import_rows
                (batch_id, baris_ke, tanggal, kategori_id, nomor, seq, tahun,
                 tujuan, keterangan, arsip_url, error)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
        )
        .bind(batch)
        .bind(baris_ke)
        .bind(hasil.tanggal)
        .bind(hasil.kategori_id)
        .bind(&hasil.nomor)
        .bind(hasil.seq)
        .bind(hasil.tahun)
        .bind(&hasil.tujuan)
        .bind(&hasil.keterangan)
        .bind(&hasil.arsip_url)
        .bind(&hasil.error)
        .execute(&st.pool)
        .await;
    }

    let total = data.len() as i32;
    let _ = sqlx::query("UPDATE import_batches SET total_baris = $1 WHERE id = $2")
        .bind(total)
        .bind(batch)
        .execute(&st.pool)
        .await;

    halaman(&st, &session, Some(batch), None).await
}

#[derive(Default)]
struct Petakan {
    tanggal: Option<NaiveDate>,
    kategori_id: Option<i64>,
    nomor: Option<String>,
    seq: Option<i32>,
    tahun: Option<i16>,
    tujuan: Option<String>,
    keterangan: Option<String>,
    arsip_url: Option<String>,
    error: Option<String>,
}

struct Kolom {
    tanggal: Option<usize>,
    jenis: Option<usize>,
    nomor: Option<usize>,
    tujuan: Option<usize>,
    keterangan: Option<usize>,
    arsip: Option<usize>,
}

impl Kolom {
    /// Cari indeks kolom berdasarkan judul, toleran terhadap variasi penamaan.
    fn deteksi(header: &[String]) -> Self {
        let cari = |kata: &[&str]| {
            header.iter().position(|h| {
                let h = h.to_lowercase();
                kata.iter().any(|k| h.contains(k))
            })
        };
        Self {
            tanggal: cari(&["tanggal"]),
            jenis: cari(&["jenis"]),
            nomor: cari(&["nomor"]),
            tujuan: cari(&["tujuan", "klien", "kepada"]),
            keterangan: cari(&["keterangan", "perihal", "catatan"]),
            arsip: cari(&["arsip", "link", "drive"]),
        }
    }

    async fn petakan(&self, sel: &[String]) -> Petakan {
        let ambil = |i: Option<usize>| {
            i.and_then(|i| sel.get(i))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        let mut p = Petakan {
            tujuan: ambil(self.tujuan),
            keterangan: ambil(self.keterangan),
            arsip_url: ambil(self.arsip),
            nomor: ambil(self.nomor),
            ..Default::default()
        };

        // tanggal
        match ambil(self.tanggal) {
            Some(t) => match urai_tanggal(&t) {
                Some(d) => p.tanggal = Some(d),
                None => p.error = Some(format!("tanggal tidak dikenali: {t}")),
            },
            None => p.error = Some("tanggal kosong".into()),
        }

        // nomor -> seq, tahun, kategori
        match p.nomor.clone() {
            Some(n) => match urai_nomor(&n) {
                Some((kode, seq, tahun)) => {
                    p.seq = Some(seq);
                    p.tahun = Some(tahun);
                    match crate::db::kategori_id(&kode).await {
                        Some(id) => p.kategori_id = Some(id),
                        None => p.error = Some(format!("jenis surat '{kode}' belum ada di master")),
                    }
                    if p.error.is_none() && crate::db::nomor_terpakai(&n).await {
                        p.error = Some("nomor sudah ada di daftar surat".into());
                    }
                }
                None => p.error = Some(format!("nomor tidak bisa diurai: {n}")),
            },
            None => p.error = Some("nomor kosong (baris tanpa nomor dilewati)".into()),
        }

        if p.tujuan.is_none() {
            p.error = p.error.or(Some("tujuan kosong".into()));
        }

        p
    }
}

/// "10-Jan-2026", "10/01/2026", "2026-01-10"
fn urai_tanggal(s: &str) -> Option<NaiveDate> {
    for f in ["%d-%b-%Y", "%d-%B-%Y", "%d/%m/%Y", "%Y-%m-%d", "%d-%m-%Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(s, f) {
            return Some(d);
        }
    }
    None
}

/// "SPH/MI/001/I/2026" -> ("SPH", 1, 2026)
/// "SPP-01/PT. MNK-MI/VIII/2024" -> ("SPP", 1, 2024)
pub fn urai_nomor(nomor: &str) -> Option<(String, i32, i16)> {
    let bagian: Vec<&str> = nomor.split('/').map(|s| s.trim()).collect();
    if bagian.len() < 2 {
        return None;
    }
    let tahun: i16 = bagian
        .iter()
        .rev()
        .find_map(|s| s.trim().parse::<i16>().ok().filter(|t| (1900..2100).contains(t)))?;

    let kode = bagian[0]
        .split('-')
        .next()
        .unwrap_or("")
        .trim()
        .to_uppercase();

    // nomor urut: potongan numerik pertama yang bukan tahun
    let seq = bagian
        .iter()
        .flat_map(|s| s.split('-'))
        .filter_map(|s| s.trim().parse::<i32>().ok())
        .find(|n| *n > 0 && *n < 1900)?;

    if kode.is_empty() {
        return None;
    }
    Some((kode, seq, tahun))
}

/// Parser CSV sederhana: dukung tanda kutip dan koma di dalamnya.
fn urai_csv(isi: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let mut baris: Vec<Vec<String>> = Vec::new();
    let mut sel = String::new();
    let mut dalam_kutip = false;
    let mut baris_ini: Vec<String> = Vec::new();
    let teks = isi.replace("\r\n", "\n").replace('\r', "\n");

    for c in teks.chars() {
        match c {
            '"' => {
                if dalam_kutip {
                    dalam_kutip = false;
                } else {
                    dalam_kutip = true;
                }
            }
            ',' if !dalam_kutip => baris_ini.push(std::mem::take(&mut sel)),
            '\n' if !dalam_kutip => {
                baris_ini.push(std::mem::take(&mut sel));
                if baris_ini.iter().any(|s| !s.trim().is_empty()) {
                    baris.push(std::mem::take(&mut baris_ini));
                } else {
                    baris_ini.clear();
                }
            }
            c => sel.push(c),
        }
    }
    if !sel.is_empty() || !baris_ini.is_empty() {
        baris_ini.push(sel);
        baris.push(baris_ini);
    }

    if baris.is_empty() {
        return (vec![], vec![]);
    }
    let header = baris.remove(0);
    (header, baris)
}

#[derive(serde::Deserialize)]
pub struct CommitForm {
    csrf: String,
}

pub async fn commit(
    State(st): State<AppState>,
    session: Session,
    Path(batch): Path<i64>,
    axum::Form(f): axum::Form<CommitForm>,
) -> Response {
    if !csrf_valid(&session, &f.csrf).await {
        return Redirect::to(&format!("/impor/{batch}")).into_response();
    }

    let ada: Option<bool> = sqlx::query_scalar("SELECT committed_at IS NOT NULL FROM import_batches WHERE id = $1")
        .bind(batch)
        .fetch_optional(&st.pool)
        .await
        .ok()
        .flatten();
    if ada != Some(false) {
        return Redirect::to(&format!("/impor/{batch}")).into_response();
    }

    let uid = crate::auth::current_uid(&session).await.unwrap_or(0);
    let mut masuk = 0;

    let baris: Vec<(i64, Option<NaiveDate>, Option<i64>, Option<String>, Option<i32>, Option<i16>, Option<String>, Option<String>, Option<String>)> =
        sqlx::query_as(
            "SELECT id, tanggal, kategori_id, nomor, seq, tahun, tujuan, keterangan, arsip_url
             FROM import_rows WHERE batch_id = $1 AND error IS NULL ORDER BY baris_ke",
        )
        .bind(batch)
        .fetch_all(&st.pool)
        .await
        .unwrap_or_default();

    for (row_id, tanggal, kategori_id, nomor, seq, tahun, tujuan, keterangan, arsip) in baris {
        let (Some(tanggal), Some(kategori_id), Some(nomor), Some(seq), Some(tahun)) =
            (tanggal, kategori_id, nomor, seq, tahun)
        else {
            continue;
        };
        let Some(tujuan) = tujuan else { continue };

        let mut tx = match st.pool.begin().await {
            Ok(t) => t,
            Err(_) => break,
        };

        let id: Result<i64, sqlx::Error> = sqlx::query_scalar(
            "INSERT INTO letters (nomor, category_id, tanggal_surat, tujuan, keterangan,
                                  status, arsip_url, created_by)
             VALUES ($1,$2,$3,$4,$5,'terkirim',$6,$7) RETURNING id",
        )
        .bind(&nomor)
        .bind(kategori_id)
        .bind(tanggal)
        .bind(&tujuan)
        .bind(&keterangan)
        .bind(&arsip)
        .bind(uid)
        .fetch_one(&mut *tx)
        .await;

        match id {
            Ok(letter_id) => {
                // nomor lama dipakai apa adanya
                let _ = sqlx::query(
                    "INSERT INTO number_usage (category_id, tahun, seq, letter_id)
                     VALUES ($1,$2,$3,$4) ON CONFLICT DO NOTHING",
                )
                .bind(kategori_id)
                .bind(tahun)
                .bind(seq)
                .bind(letter_id)
                .execute(&mut *tx)
                .await;

                if tx.commit().await.is_ok() {
                    masuk += 1;
                    let _ = sqlx::query("UPDATE import_rows SET letter_id = $1 WHERE id = $2")
                        .bind(letter_id)
                        .bind(row_id)
                        .execute(&st.pool)
                        .await;
                }
            }
            Err(e) => {
                let pesan = if e.to_string().contains("letters_nomor_aktif") {
                    "nomor sudah dipakai surat lain".to_string()
                } else {
                    format!("gagal simpan: {e}")
                };
                let _ = sqlx::query("UPDATE import_rows SET error = $1 WHERE id = $2")
                    .bind(&pesan)
                    .bind(row_id)
                    .execute(&st.pool)
                    .await;
            }
        }
    }

    let _ = sqlx::query("UPDATE import_batches SET committed_at = now() WHERE id = $1")
        .bind(batch)
        .execute(&st.pool)
        .await;
    let _ = sqlx::query(
        "INSERT INTO activity_log (user_id, aksi, target_tabel, target_id, payload)
         VALUES ($1, 'impor_data', 'import_batches', $2, $3)",
    )
    .bind(uid)
    .bind(batch)
    .bind(serde_json::json!({ "masuk": masuk }))
    .execute(&st.pool)
    .await;

    halaman(&st, &session, Some(batch), Some(format!("{masuk} surat berhasil diimpor."))).await
}

#[derive(serde::Deserialize, Default)]
pub struct BatchQuery {
    #[serde(default)]
    batch: Option<i64>,
}

pub async fn lihat(State(st): State<AppState>, session: Session, Query(q): Query<BatchQuery>) -> Response {
    halaman(&st, &session, q.batch, None).await
}
