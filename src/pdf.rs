//! Render surat ke PDF lewat headless Chromium.
//! HTML dulu, PDF kemudian — kop dan tata letak sama persis dengan yang tampil di browser.

use crate::{uang, AppState};
use anyhow::{bail, Context, Result};
use askama::Template;
use axum::{
    body::Body,
    extract::{Path, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
};
use std::path::PathBuf;

#[derive(Template)]
#[template(path = "letter_pdf.html")]
pub struct SuratPdf<'a> {
    pub kop_src: &'a str,
    pub judul: &'a str,
    pub nomor: &'a str,
    pub tujuan: &'a str,
    pub mitra: &'a str,
    pub tanggal: &'a str,
    pub tanggal_panjang: &'a str,
    pub ref_no: &'a str,
    pub paragraf: Vec<String>,
    pub kota: &'a str,
    pub penandatangan: &'a str,
    pub jabatan: &'a str,
    pub nama_pt: &'a str,
    pub alamat: &'a str,
    pub telepon: &'a str,
    pub website: &'a str,
}

fn bulan_panjang(b: u32) -> &'static str {
    const N: [&str; 12] = [
        "Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September",
        "Oktober", "November", "Desember",
    ];
    N.get((b as usize).saturating_sub(1)).copied().unwrap_or("")
}

#[derive(sqlx::FromRow)]
struct Baris {
    nomor: String,
    kategori: String,
    mitra: String,
    ref_no: String,
    tanggal: chrono::NaiveDate,
    tujuan: String,
    keterangan: String,
}

pub async fn surat_pdf(State(st): State<AppState>, Path(id): Path<i64>) -> Response {
    let html = match html_surat(&st, id).await {
        Ok(h) => h,
        Err(e) => return (StatusCode::NOT_FOUND, format!("{e}")).into_response(),
    };

    match render_html_ke_pdf(&html).await {
            Ok(pdf) => (
                [
                    (header::CONTENT_TYPE, "application/pdf"),
                    (header::CONTENT_DISPOSITION, "inline; filename=\"surat.pdf\""),
                ],
                Body::from(pdf),
            )
                .into_response(),
            Err(e) => {
                tracing::error!("pdf surat {id}: {e:#}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Gagal membuat PDF: {e}"),
                )
                    .into_response()
            }
    }
}

/// Pratinjau HTML di browser — untuk cek tata letak tanpa menunggu Chromium.
pub async fn pratinjau(State(st): State<AppState>, Path(id): Path<i64>) -> Response {
    match html_surat(&st, id).await {
        Ok(html) => ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, format!("{e}")).into_response(),
    }
}

async fn setting(st: &AppState, key: &'static str, default: &'static str) -> String {
    sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = $1")
        .bind(key)
        .fetch_optional(&st.pool)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| default.to_string())
}

async fn html_surat(st: &AppState, id: i64) -> Result<String> {
    let r: Baris = sqlx::query_as(
        "SELECT l.nomor, c.nama AS kategori, COALESCE(p.nama,'') AS mitra,
                COALESCE(l.ref_no,'') AS ref_no, l.tanggal_surat AS tanggal,
                l.tujuan, COALESCE(l.keterangan,'') AS keterangan
         FROM letters l
         JOIN letter_categories c ON c.id = l.category_id
         LEFT JOIN partners p ON p.id = l.partner_id
         WHERE l.id = $1",
    )
    .bind(id)
    .fetch_optional(&st.pool)
    .await?
    .context("surat tidak ditemukan")?;

    let nama_pt = setting(st, "nama_pt", "PT Mahakam Indonusa").await;
    let alamat = setting(st, "alamat", "").await;
    let telepon = setting(st, "telepon", "").await;
    let website = setting(st, "website", "").await;
    let kota = setting(st, "kota", "Samarinda").await;
    let penandatangan = setting(st, "penandatangan", "").await;
    let jabatan = setting(st, "jabatan_ttd", "Direktur").await;

    let paragraf: Vec<String> = if r.keterangan.trim().is_empty() {
        vec![format!(
            "Bersama surat ini kami sampaikan {}. Nomor surat {} mohon dijadikan acuan dalam korespondensi.",
            r.kategori, r.nomor
        )]
    } else {
        r.keterangan
            .split("\n\n")
            .map(|p| p.trim().replace('\n', " "))
            .filter(|p| !p.is_empty())
            .collect()
    };

    // Dua cara memuat kop, tergantung Chromium-nya:
    // - Chromium Linux (produksi, satu container dengan app) -> file:// langsung
    // - Chromium Windows (dev di WSL) -> http:// internal, karena Chrome Windows
    //   tidak bisa membaca path /home/... milik WSL
    let kop_path = std::fs::canonicalize("static/kop/kop-invoice.png")
        .unwrap_or_else(|_| PathBuf::from("static/kop/kop-invoice.png"));
    let chrome = std::env::var("CHROME_BIN").unwrap_or_else(|_| "chromium".into());
    let kop_src = if chrome.to_lowercase().ends_with(".exe") {
        format!("{}/static/kop/kop-invoice.png", st.asset_base)
    } else {
        url_file(&kop_path)
    };

    let hari = r.tanggal.format("%d").to_string();
    let bulan = bulan_panjang(r.tanggal.format("%m").to_string().parse().unwrap_or(1));
    let tahun = r.tanggal.format("%Y").to_string();
    let tanggal_panjang = format!("{hari} {bulan} {tahun}");
    let tanggal_ringkas = format!("{hari}-{bulan}-{tahun}");

    Ok(SuratPdf {
        kop_src: &kop_src,
        judul: &r.kategori,
        nomor: &r.nomor,
        tujuan: &r.tujuan,
        mitra: &r.mitra,
        tanggal: &tanggal_ringkas,
        tanggal_panjang: &tanggal_panjang,
        ref_no: &r.ref_no,
        paragraf,
        kota: &kota,
        penandatangan: &penandatangan,
        jabatan: &jabatan,
        nama_pt: &nama_pt,
        alamat: &alamat,
        telepon: &telepon,
        website: &website,
    }
    .render()
    .context("render template PDF")?)
}

pub async fn render_html_ke_pdf(html: &str) -> Result<Vec<u8>> {
    let chrome = std::env::var("CHROME_BIN").unwrap_or_else(|_| "chromium".into());
    let tmp_dir = PathBuf::from(
        std::env::var("CHROME_TMP")
            .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().to_string()),
    );
    let win = chrome.to_lowercase().ends_with(".exe");

    let tag = {
        use rand::RngCore;
        let mut b = [0u8; 8];
        rand::thread_rng().fill_bytes(&mut b);
        b.iter().map(|x| format!("{x:02x}")).collect::<String>()
    };
    let html_path = tmp_dir.join(format!("nusatrack-{tag}.html"));
    let pdf_path = tmp_dir.join(format!("nusatrack-{tag}.pdf"));

    tokio::fs::write(&html_path, html)
        .await
        .context("tulis HTML sementara")?;

    // Chrome Windows butuh file:///C:/... (garis miring depan), bukan file://C:\...
    let url = if win {
        format!("file:///{}", jalur_chrome(&html_path, win).replace('\\', "/"))
    } else {
        format!("file://{}", jalur_chrome(&html_path, win))
    };
    let out = format!("--print-to-pdf={}", jalur_chrome(&pdf_path, win));

    let hasil = tokio::process::Command::new(&chrome)
        .args([
            "--headless=new",
            "--disable-gpu",
            "--no-sandbox",
            "--no-first-run",
            "--disable-extensions",
            "--virtual-time-budget=5000",
            "--no-pdf-header-footer",
            &out,
            &url,
        ])
        .output()
        .await;

    tracing::debug!(%chrome, html = %html_path.display(), pdf = %pdf_path.display(), url = %url, "chromium");

    let hasil = match hasil {
        Ok(h) => h,
        Err(e) => {
            let _ = tokio::fs::remove_file(&html_path).await;
            bail!("tidak bisa menjalankan Chromium ({chrome}): {e}");
        }
    };

    let pdf = tokio::fs::read(&pdf_path).await;
    let _ = tokio::fs::remove_file(&html_path).await;
    let _ = tokio::fs::remove_file(&pdf_path).await;

    // Jangan diam-diam menghasilkan PDF tanpa kop: Chromium menulis ERR_FILE_NOT_FOUND
    // ke stderr kalau aset gagal dimuat (mis. PDF_ASSET_BASE salah).
    let err = String::from_utf8_lossy(&hasil.stderr);
    if err.contains("ERR_FILE_NOT_FOUND")
        || err.contains("ERR_CONNECTION")
        || err.contains("ERR_NAME_NOT_RESOLVED")
        || err.contains("ERR_EMPTY_RESPONSE")
    {
        bail!(
            "aset surat gagal dimuat Chromium (cek PDF_ASSET_BASE): {}",
            err.chars().take(200).collect::<String>()
        );
    }

    if !hasil.status.success() {
        bail!(
            "Chromium keluar dengan kode {:?}: {}",
            hasil.status.code(),
            String::from_utf8_lossy(&hasil.stderr)
                .chars()
                .take(300)
                .collect::<String>()
        );
    }

    if pdf.is_err() {
        tracing::error!(
            exit = ?hasil.status.code(),
            stderr = %String::from_utf8_lossy(&hasil.stderr).chars().take(400).collect::<String>(),
            "pdf tidak dibuat; cek path"
        );
    }
    let pdf = pdf.context("PDF tidak dihasilkan Chromium")?;
    if !pdf.starts_with(b"%PDF") {
        bail!("hasil Chromium bukan PDF");
    }
    Ok(pdf)
}

/// URL file:// yang benar untuk Chromium (Windows: file:///C:/..., Linux: file:///path).
fn url_file(p: &std::path::Path) -> String {
    let chrome = std::env::var("CHROME_BIN").unwrap_or_else(|_| "chromium".into());
    let win = chrome.to_lowercase().ends_with(".exe");
    if win {
        format!("file:///{}", jalur_chrome(p, true).replace('\\', "/"))
    } else {
        format!("file://{}", p.to_string_lossy())
    }
}

/// Chromium Windows butuh path gaya Windows (`C:\...`), Chromium Linux cukup apa adanya.
fn jalur_chrome(p: &std::path::Path, win: bool) -> String {
    let s = p.to_string_lossy().to_string();
    if !win {
        return s;
    }
    if let Some(rest) = s.strip_prefix("/mnt/") {
        let mut it = rest.splitn(2, '/');
        if let (Some(drive), Some(sisa)) = (it.next(), it.next()) {
            if drive.len() == 1 {
                let akar = format!("{}:", drive.to_uppercase());
                return format!("{akar}\\{}", sisa.replace('/', "\\"));
            }
        }
    }
    s.replace('/', "\\")
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_windows_dari_wsl() {
        let p = std::path::Path::new("/mnt/c/Users/ACER/AppData/Local/Temp/x.html");
        assert_eq!(
            jalur_chrome(p, true),
            "C:\\Users\\ACER\\AppData\\Local\\Temp\\x.html"
        );
    }

    #[test]
    fn path_linux_apa_adanya() {
        let p = std::path::Path::new("/tmp/x.html");
        assert_eq!(jalur_chrome(p, false), "/tmp/x.html");
    }

    #[test]
    fn bulan_indonesia() {
        assert_eq!(bulan_panjang(1), "Januari");
        assert_eq!(bulan_panjang(10), "Oktober");
        assert_eq!(bulan_panjang(13), "");
    }
}

// ---------------- Invoice ----------------

#[derive(sqlx::FromRow)]
struct ItemInvoice {
    urutan: i16,
    deskripsi: String,
    qty: i64,
    satuan: String,
    harga: String,
    jumlah: String,
}

#[derive(Template)]
#[template(path = "invoice_pdf.html")]
pub struct InvoicePdf<'a> {
    pub kop_src: &'a str,
    pub nomor: &'a str,
    pub tanggal: &'a str,
    pub tanggal_panjang: &'a str,
    pub ref_mitra: &'a str,
    pub tempo: i16,
    pub klien: &'a str,
    pub alamat: &'a str,
    pub npwp: &'a str,
    pub items: Vec<ItemInvoice>,
    pub dpp: String,
    pub ppn: String,
    pub ppn_rate: i16,
    pub total: String,
    pub terbilang: &'a str,
    pub rekening: &'a str,
    pub kota: &'a str,
    pub penandatangan: &'a str,
    pub jabatan: &'a str,
    pub nama_pt: &'a str,
    pub alamat_pt: &'a str,
    pub telepon: &'a str,
    pub website: &'a str,
}

fn kop_src(st: &AppState) -> String {
    // dua jalur sama seperti surat: Chromium Linux baca file, Chrome Windows baca http
    let chrome = std::env::var("CHROME_BIN").unwrap_or_else(|_| "chromium".into());
    if chrome.to_lowercase().ends_with(".exe") {
        return format!("{}/static/kop/kop-invoice.png", st.asset_base);
    }
    let p = std::fs::canonicalize("static/kop/kop-invoice.png")
        .unwrap_or_else(|_| PathBuf::from("static/kop/kop-invoice.png"));
    url_file(&p)
}

/// HTML invoice. Dipakai untuk PDF dan untuk pratinjau.
pub async fn html_invoice(st: &AppState, id: i64) -> Result<String> {
    #[derive(sqlx::FromRow)]
    struct I {
        nomor: String,
        tanggal: chrono::NaiveDate,
        nama_klien: String,
        alamat_klien: String,
        npwp_klien: String,
        ref_mitra: String,
        dpp: i64,
        ppn_rate: i16,
        ppn: i64,
        total: i64,
        terbilang: String,
        tempo_hari: i16,
        rekening: String,
    }

    let inv: I = sqlx::query_as(
        "SELECT l.nomor, l.tanggal_surat AS tanggal, i.nama_klien,
                COALESCE(i.alamat_klien,'') AS alamat_klien,
                COALESCE(i.npwp_klien,'') AS npwp_klien,
                COALESCE(i.ref_mitra,'') AS ref_mitra,
                i.dpp, i.ppn_rate, i.ppn, i.total, i.terbilang, i.tempo_hari,
                COALESCE(i.rekening,'') AS rekening
         FROM invoices i JOIN letters l ON l.id = i.letter_id
         WHERE i.id = $1",
    )
    .bind(id)
    .fetch_optional(&st.pool)
    .await?
    .context("invoice tidak ditemukan")?;

    let items: Vec<ItemInvoice> = sqlx::query_as::<_, (i16, String, i64, String, i64, i64)>(
        "SELECT urutan, deskripsi, qty, COALESCE(satuan,''), harga_satuan, jumlah
         FROM invoice_items WHERE invoice_id = $1 ORDER BY urutan",
    )
    .bind(id)
    .fetch_all(&st.pool)
    .await?
    .into_iter()
    .map(|(urutan, deskripsi, qty, satuan, harga_satuan, jumlah)| ItemInvoice {
        urutan,
        deskripsi,
        qty,
        satuan,
        harga: uang::rupiah(harga_satuan),
        jumlah: uang::rupiah(jumlah),
    })
    .collect();

    let nama_pt = setting(st, "nama_pt", "PT Mahakam Indonusa").await;
    let alamat_pt = setting(st, "alamat", "").await;
    let telepon = setting(st, "telepon", "").await;
    let website = setting(st, "website", "").await;
    let kota = setting(st, "kota", "Samarinda").await;
    let penandatangan = setting(st, "penandatangan", "").await;
    let jabatan = setting(st, "jabatan_ttd", "Direktur").await;

    let hari = inv.tanggal.format("%d").to_string();
    let bulan = bulan_panjang(inv.tanggal.format("%m").to_string().parse().unwrap_or(1));
    let tahun = inv.tanggal.format("%Y").to_string();
    let tanggal_panjang = format!("{hari} {bulan} {tahun}");
    let tanggal_ringkas = format!("{hari}-{bulan}-{tahun}");

    let kop = kop_src(st);
    Ok(InvoicePdf {
        kop_src: &kop,
        nomor: &inv.nomor,
        tanggal: &tanggal_ringkas,
        tanggal_panjang: &tanggal_panjang,
        ref_mitra: &inv.ref_mitra,
        tempo: inv.tempo_hari,
        klien: &inv.nama_klien,
        alamat: &inv.alamat_klien,
        npwp: &inv.npwp_klien,
        items,
        dpp: uang::rupiah(inv.dpp),
        ppn: uang::rupiah(inv.ppn),
        ppn_rate: inv.ppn_rate,
        total: uang::rupiah(inv.total),
        terbilang: &inv.terbilang,
        rekening: &inv.rekening,
        kota: &kota,
        penandatangan: &penandatangan,
        jabatan: &jabatan,
        nama_pt: &nama_pt,
        alamat_pt: &alamat_pt,
        telepon: &telepon,
        website: &website,
    }
    .render()
    .context("render template invoice")?)
}

pub async fn invoice_pdf(st: &AppState, id: i64) -> Result<Vec<u8>> {
    let html = html_invoice(st, id).await?;
    render_html_ke_pdf(&html).await
}

/// Pratinjau HTML invoice di browser.
pub async fn invoice_pratinjau(State(st): State<AppState>, Path(id): Path<i64>) -> Response {
    match html_invoice(&st, id).await {
        Ok(h) => ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], h).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, format!("{e}")).into_response(),
    }
}

/// PDF invoice dari web (sudah di belakang login).
pub async fn invoice_pdf_web(State(st): State<AppState>, Path(id): Path<i64>) -> Response {
    match invoice_pdf(&st, id).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "application/pdf"),
                (header::CONTENT_DISPOSITION, "inline; filename=\"invoice.pdf\""),
            ],
            Body::from(bytes),
        )
            .into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("Gagal membuat PDF: {e}")).into_response(),
    }
}
