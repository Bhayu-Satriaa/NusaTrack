//! Mesin penomoran surat.
//!
//! Aturan yang dikunci klien: nomor batal boleh dipakai ulang. Jadi alokasi BUKAN
//! counter naik, tapi "nomor terkecil yang belum terpakai" dalam lingkup
//! (jenis surat, mitra, tahun). Baris `number_usage` = nomor terpakai.

use anyhow::{bail, Context, Result};
use chrono::{Datelike, NaiveDate};
use sqlx::{Postgres, Transaction};

#[derive(Debug, Clone)]
pub struct Alokasi {
    pub nomor: String,
    pub seq: i32,
    pub tahun: i16,
}

#[derive(sqlx::FromRow)]
struct Kategori {
    kode: String,
    pattern: String,
    seq_pad: i16,
    per_partner: bool,
}

/// Angka Romawi 1..=12. Di luar itu kembalikan angka biasa (bulan tidak valid).
pub fn romawi(bulan: u32) -> String {
    const T: [&str; 12] = [
        "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII",
    ];
    match bulan {
        1..=12 => T[(bulan - 1) as usize].to_string(),
        n => n.to_string(),
    }
}

/// Ganti token pattern dengan nilai sebenarnya.
/// Token: {KODE} {KODE_PT} {KODE_MITRA} {SEQ} {ROM} {MM} {YYYY}
pub fn render(
    pattern: &str,
    kode: &str,
    kode_pt: &str,
    kode_mitra: &str,
    seq: i32,
    seq_pad: i16,
    tanggal: NaiveDate,
) -> String {
    let pad = seq_pad.clamp(1, 6) as usize;
    pattern
        .replace("{KODE}", kode)
        .replace("{KODE_PT}", kode_pt)
        .replace("{KODE_MITRA}", kode_mitra)
        .replace("{SEQ}", &format!("{seq:0pad$}"))
        .replace("{ROM}", &romawi(tanggal.month()))
        .replace("{MM}", &format!("{:02}", tanggal.month()))
        .replace("{YYYY}", &tanggal.year().to_string())
}

/// Ambil nomor berikutnya. Wajib dipanggil di dalam transaksi yang sama dengan
/// insert suratnya, supaya tidak ada nomor bocor kalau insert gagal.
pub async fn alokasi(
    tx: &mut Transaction<'_, Postgres>,
    category_id: i64,
    partner_id: Option<i64>,
    tanggal: NaiveDate,
) -> Result<Alokasi> {
    let kat: Kategori = sqlx::query_as(
        "SELECT kode, pattern, seq_pad, per_partner
         FROM letter_categories WHERE id = $1 AND aktif",
    )
    .bind(category_id)
    .fetch_optional(&mut **tx)
    .await?
    .context("jenis surat tidak ditemukan atau nonaktif")?;

    // Jenis tanpa mitra -> urutan dipakai bersama (partner_id NULL di number_usage).
    let seq_partner = if kat.per_partner {
        match partner_id {
            Some(p) => Some(p),
            None => bail!("jenis surat {} wajib memilih mitra", kat.kode),
        }
    } else {
        None
    };

    let tahun = tanggal.year() as i16;

    // Kunci per (jenis, mitra, tahun): request lain menunggu, tidak ada nomor dobel.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(format!(
            "nomor:{}:{}:{}",
            category_id,
            seq_partner.unwrap_or(0),
            tahun
        ))
        .execute(&mut **tx)
        .await?;

    // Nomor terkecil yang belum terpakai.
    let seq: i32 = sqlx::query_scalar(
        "SELECT g FROM generate_series(
             1,
             COALESCE((SELECT max(seq) FROM number_usage
                       WHERE category_id = $1
                         AND partner_id IS NOT DISTINCT FROM $2
                         AND tahun = $3), 0) + 1
         ) AS g
         WHERE g NOT IN (
             SELECT seq FROM number_usage
             WHERE category_id = $1
               AND partner_id IS NOT DISTINCT FROM $2
               AND tahun = $3
         )
         ORDER BY g LIMIT 1",
    )
    .bind(category_id)
    .bind(seq_partner)
    .bind(tahun)
    .fetch_one(&mut **tx)
    .await?;

    sqlx::query(
        "INSERT INTO number_usage (category_id, partner_id, tahun, seq)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(category_id)
    .bind(seq_partner)
    .bind(tahun)
    .bind(seq)
    .execute(&mut **tx)
    .await?;

    let kode_pt: String = sqlx::query_scalar("SELECT value FROM settings WHERE key = 'kode_pt'")
        .fetch_optional(&mut **tx)
        .await?
        .unwrap_or_else(|| "MI".into());

    let kode_mitra: String = match seq_partner {
        Some(p) => sqlx::query_scalar("SELECT kode FROM partners WHERE id = $1")
            .bind(p)
            .fetch_one(&mut **tx)
            .await?,
        None => String::new(),
    };

    let nomor = render(
        &kat.pattern,
        &kat.kode,
        &kode_pt,
        &kode_mitra,
        seq,
        kat.seq_pad,
        tanggal,
    );

    Ok(Alokasi { nomor, seq, tahun })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tgl(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn romawi_benar() {
        assert_eq!(romawi(1), "I");
        assert_eq!(romawi(9), "IX");
        assert_eq!(romawi(12), "XII");
    }

    #[test]
    fn pola_invoice() {
        let n = render(
            "{KODE}/{KODE_PT}/{SEQ}/{ROM}/{YYYY}",
            "INV",
            "MI",
            "",
            3,
            3,
            tgl(2026, 10, 5),
        );
        assert_eq!(n, "INV/MI/003/X/2026");
    }

    #[test]
    fn pola_spp_dengan_mitra() {
        let n = render(
            "{KODE}-{SEQ}/{KODE_MITRA}-{KODE_PT}/{ROM}/{YYYY}",
            "SPP",
            "MI",
            "MNK",
            1,
            2,
            tgl(2024, 8, 22),
        );
        assert_eq!(n, "SPP-01/MNK-MI/VIII/2024");
    }

    #[test]
    fn pola_surat_jalan() {
        let n = render(
            "{KODE}/{KODE_PT}/{SEQ}/{ROM}/{YYYY}",
            "SJ",
            "MI",
            "",
            1,
            3,
            tgl(2026, 6, 29),
        );
        assert_eq!(n, "SJ/MI/001/VI/2026");
    }
}
