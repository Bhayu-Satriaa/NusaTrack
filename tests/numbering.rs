//! Tes integrasi mesin penomoran. Butuh DATABASE_URL yang bisa ditulis.
//! Jalankan: cargo test --test numbering -- --test-threads=1

use chrono::NaiveDate;
use nusatrack::numbering::alokasi;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;

fn tgl(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

async fn pool() -> PgPool {
    dotenvy::dotenv().ok();
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL wajib di-set untuk tes integrasi");
    let pool = PgPoolOptions::new()
        .max_connections(40)
        .connect(&url)
        .await
        .expect("gagal konek DB");
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    pool
}

fn kode_unik(prefix: &str) -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("{prefix}{}", n % 1_000_000)
}

async fn buat_kategori(pool: &PgPool, kode: &str, pattern: &str, pad: i16, per_partner: bool) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO letter_categories (kode, nama, pattern, seq_pad, per_partner)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(kode)
    .bind(format!("tes {kode}"))
    .bind(pattern)
    .bind(pad)
    .bind(per_partner)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn bersihkan(pool: &PgPool, category_id: i64) {
    let _ = sqlx::query("DELETE FROM number_usage WHERE category_id = $1")
        .bind(category_id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM letter_categories WHERE id = $1")
        .bind(category_id)
        .execute(pool)
        .await;
}

#[tokio::test]
async fn nomor_berurutan_dan_format_benar() {
    let pool = pool().await;
    let kode = kode_unik("TA");
    let cat = buat_kategori(&pool, &kode, "{KODE}/{KODE_PT}/{SEQ}/{ROM}/{YYYY}", 3, false).await;

    let mut hasil = Vec::new();
    for _ in 0..3 {
        let mut tx = pool.begin().await.unwrap();
        let a = alokasi(&mut tx, cat, None, tgl(2026, 10, 5)).await.unwrap();
        tx.commit().await.unwrap();
        hasil.push(a);
    }

    assert_eq!(hasil.iter().map(|a| a.seq).collect::<Vec<_>>(), vec![1, 2, 3]);
    assert_eq!(hasil[0].nomor, format!("{kode}/MI/001/X/2026"));
    assert_eq!(hasil[2].nomor, format!("{kode}/MI/003/X/2026"));
    bersihkan(&pool, cat).await;
}

#[tokio::test]
async fn nomor_batal_dipakai_ulang() {
    let pool = pool().await;
    let kode = kode_unik("TB");
    let cat = buat_kategori(&pool, &kode, "{KODE}/{KODE_PT}/{SEQ}/{ROM}/{YYYY}", 3, false).await;

    for _ in 0..3 {
        let mut tx = pool.begin().await.unwrap();
        alokasi(&mut tx, cat, None, tgl(2026, 3, 1)).await.unwrap();
        tx.commit().await.unwrap();
    }

    // Surat nomor 002 dibatalkan -> barisnya dihapus -> nomornya kembali bebas
    sqlx::query("DELETE FROM number_usage WHERE category_id = $1 AND seq = 2")
        .bind(cat)
        .execute(&pool)
        .await
        .unwrap();

    let mut tx = pool.begin().await.unwrap();
    let a = alokasi(&mut tx, cat, None, tgl(2026, 3, 20)).await.unwrap();
    tx.commit().await.unwrap();

    assert_eq!(a.seq, 2, "nomor 002 harus dipakai ulang, bukan 004");
    assert_eq!(a.nomor, format!("{kode}/MI/002/III/2026"));
    bersihkan(&pool, cat).await;
}

#[tokio::test]
async fn reset_per_tahun() {
    let pool = pool().await;
    let kode = kode_unik("TC");
    let cat = buat_kategori(&pool, &kode, "{KODE}/{KODE_PT}/{SEQ}/{ROM}/{YYYY}", 3, false).await;

    for (t, harap) in [(tgl(2025, 12, 31), 1), (tgl(2026, 1, 2), 1), (tgl(2026, 2, 3), 2)] {
        let mut tx = pool.begin().await.unwrap();
        let a = alokasi(&mut tx, cat, None, t).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(a.seq, harap);
    }
    bersihkan(&pool, cat).await;
}

#[tokio::test]
async fn urutan_terpisah_per_mitra() {
    let pool = pool().await;
    let kode = kode_unik("TD");
    let cat = buat_kategori(
        &pool,
        &kode,
        "{KODE}-{SEQ}/{KODE_MITRA}-{KODE_PT}/{ROM}/{YYYY}",
        2,
        true,
    )
    .await;

    let mitra: Vec<i64> = sqlx::query_scalar("SELECT id FROM partners ORDER BY id LIMIT 2")
        .fetch_all(&pool)
        .await
        .unwrap();

    let mut tx = pool.begin().await.unwrap();
    let a = alokasi(&mut tx, cat, Some(mitra[0]), tgl(2024, 8, 22)).await.unwrap();
    let b = alokasi(&mut tx, cat, Some(mitra[1]), tgl(2024, 8, 22)).await.unwrap();
    tx.commit().await.unwrap();

    assert_eq!(a.seq, 1);
    assert_eq!(b.seq, 1, "mitra lain mulai dari 1 lagi");
    assert!(a.nomor.contains("-MI/VIII/2024"), "{}", a.nomor);
    bersihkan(&pool, cat).await;
}

#[tokio::test]
async fn mitra_wajib_untuk_jenis_per_mitra() {
    let pool = pool().await;
    let kode = kode_unik("TE");
    let cat = buat_kategori(&pool, &kode, "{KODE}-{SEQ}/{KODE_MITRA}-{KODE_PT}/{ROM}/{YYYY}", 2, true).await;

    let mut tx = pool.begin().await.unwrap();
    let hasil = alokasi(&mut tx, cat, None, tgl(2026, 1, 1)).await;
    assert!(hasil.is_err(), "harus menolak jenis per-mitra tanpa mitra");
    drop(tx);
    bersihkan(&pool, cat).await;
}

#[tokio::test]
async fn dua_ratus_paralel_tidak_dobel() {
    let pool = pool().await;
    let kode = kode_unik("TF");
    let cat = buat_kategori(&pool, &kode, "{KODE}/{KODE_PT}/{SEQ}/{ROM}/{YYYY}", 3, false).await;

    let mut tasks = Vec::new();
    for _ in 0..200 {
        let pool = pool.clone();
        tasks.push(tokio::spawn(async move {
            let mut tx = pool.begin().await.unwrap();
            let a = alokasi(&mut tx, cat, None, tgl(2026, 5, 1)).await.unwrap();
            tx.commit().await.unwrap();
            a.seq
        }));
    }

    let mut seqs = Vec::new();
    for t in tasks {
        seqs.push(t.await.unwrap());
    }
    seqs.sort_unstable();
    let unik: std::collections::HashSet<_> = seqs.iter().collect();

    assert_eq!(seqs.len(), 200);
    assert_eq!(unik.len(), 200, "ada nomor dobel");
    assert_eq!(seqs, (1..=200).collect::<Vec<_>>(), "harus 1..200 tanpa gap");
    bersihkan(&pool, cat).await;
}
