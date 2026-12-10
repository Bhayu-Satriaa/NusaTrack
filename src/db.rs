use sqlx::{postgres::PgPoolOptions, PgPool};
use std::time::Duration;

pub async fn connect(url: &str) -> anyhow::Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(5))
        .connect(url)
        .await?;
    tracing::info!("terhubung ke PostgreSQL");
    Ok(pool)
}

pub async fn migrate(pool: &PgPool) -> anyhow::Result<()> {
    sqlx::migrate!("./migrations").run(pool).await?;
    tracing::info!("migrasi selesai");
    Ok(())
}

/// Buat akun admin pertama kalau tabel users masih kosong.
/// Password dari env ADMIN_PASSWORD; kalau kosong, dibuat acak dan dicetak SEKALI di log.
pub async fn ensure_admin(pool: &PgPool) -> anyhow::Result<()> {
    let ada: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(pool)
        .await?;
    if ada > 0 {
        return Ok(());
    }

    let email = std::env::var("ADMIN_EMAIL")
        .unwrap_or_else(|_| "admin@mahakamindonusa.co.id".to_string())
        .to_lowercase();
    let (password, dibuat) = match std::env::var("ADMIN_PASSWORD") {
        Ok(p) if p.len() >= 10 => (p, false),
        _ => (crate::auth::new_token()[..16].to_string(), true),
    };

    let hash = crate::auth::handlers::hash_password(&password)?;
    sqlx::query("INSERT INTO users (email, password_hash, nama) VALUES ($1, $2, $3)")
        .bind(&email)
        .bind(&hash)
        .bind("Administrator")
        .execute(pool)
        .await?;

    tracing::warn!(%email, "akun admin dibuat");
    if dibuat {
        tracing::warn!("PASSWORD ADMIN (catat, ganti setelah login): {password}");
    }
    Ok(())
}

/// Ganti password user berdasarkan email. Dipakai subcommand `set-password`.
pub async fn set_password(pool: &PgPool, email: &str, password: &str) -> anyhow::Result<()> {
    let hash = crate::auth::handlers::hash_password(password)?;
    let n = sqlx::query("UPDATE users SET password_hash = $1 WHERE email = $2")
        .bind(&hash)
        .bind(email.trim().to_lowercase())
        .execute(pool)
        .await?
        .rows_affected();
    if n == 0 {
        anyhow::bail!("user dengan email {email} tidak ditemukan");
    }
    Ok(())
}

// Pool global untuk pemakaian di tempat yang tidak membawa AppState (parser impor).
static POOL: std::sync::OnceLock<PgPool> = std::sync::OnceLock::new();

pub fn set_pool(pool: PgPool) {
    let _ = POOL.set(pool);
}

/// Cari id jenis surat dari kodenya. None kalau tidak ada / belum terdaftar.
pub async fn kategori_id(kode: &str) -> Option<i64> {
    let pool = POOL.get()?;
    sqlx::query_scalar::<_, i64>("SELECT id FROM letter_categories WHERE upper(kode) = upper($1)")
        .bind(kode)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
}

/// Sudah ada surat (non-batal) dengan nomor ini?
pub async fn nomor_terpakai(nomor: &str) -> bool {
    let Some(pool) = POOL.get() else { return false };
    sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM letters WHERE nomor = $1 AND status <> 'batal'",
    )
    .bind(nomor)
    .fetch_one(pool)
    .await
    .unwrap_or(0)
        > 0
}
