use super::{csrf_token, csrf_valid, render, UID};
use crate::{templates, AppState};
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::{
    extract::{ConnectInfo, Form, State},
    response::{IntoResponse, Redirect, Response},
};
use serde::Deserialize;
use std::net::SocketAddr;
use tower_sessions::Session;

const MAX_GAGAL: i64 = 5;
const JEDA_MENIT: i32 = 15;

#[derive(Deserialize)]
pub struct LoginForm {
    email: String,
    password: String,
    csrf: String,
}

pub async fn login_form(State(_st): State<AppState>, session: Session) -> Response {
    let csrf = csrf_token(&session).await;
    render(templates::Login {
        csrf: &csrf,
        error: None,
    })
}

pub async fn login_submit(
    State(st): State<AppState>,
    session: Session,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(f): Form<LoginForm>,
) -> Response {
    let csrf = csrf_token(&session).await;
    let err = |msg: &'static str| {
        render(templates::Login {
            csrf: &csrf,
            error: Some(msg),
        })
    };

    if !csrf_valid(&session, &f.csrf).await {
        return (axum::http::StatusCode::FORBIDDEN, err("Sesi kedaluwarsa, coba lagi."))
            .into_response();
    }

    let email = f.email.trim().to_lowercase();
    let ip: Option<String> = Some(addr.ip().to_string());

    // Rate limit: hitung kegagalan terakhir
    let gagal: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM login_attempts
         WHERE email = $1 AND sukses = FALSE AND created_at > now() - ($2 || ' minutes')::interval",
    )
    .bind(&email)
    .bind(JEDA_MENIT.to_string())
    .fetch_one(&st.pool)
    .await
    .unwrap_or(0);

    if gagal >= MAX_GAGAL {
        return (
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            err("Terlalu banyak percobaan gagal. Tunggu 15 menit."),
        )
            .into_response();
    }

    let row: Option<(i64, String, String, bool)> = sqlx::query_as(
        "SELECT id, nama, password_hash, aktif FROM users WHERE email = $1",
    )
    .bind(&email)
    .fetch_optional(&st.pool)
    .await
    .ok()
    .flatten();

    let ok = match &row {
        Some((_, _, hash, aktif)) if *aktif => verify_password(&f.password, hash),
        _ => false,
    };

    let _ = sqlx::query("INSERT INTO login_attempts (email, ip, sukses) VALUES ($1, $2::inet, $3)")
        .bind(&email)
        .bind(ip.as_deref())
        .bind(ok)
        .execute(&st.pool)
        .await;

    if !ok {
        return (axum::http::StatusCode::UNAUTHORIZED, err("Email atau password salah."))
            .into_response();
    }

    let (uid, nama, _, _) = row.unwrap();
    session.cycle_id().await.ok();
    session.insert(UID, uid).await.ok();
    session.remove::<String>(super::CSRF).await.ok();
    tracing::info!(user = %nama, "login sukses");
    Redirect::to("/").into_response()
}

#[derive(Deserialize)]
pub struct PasswordForm {
    lama: String,
    baru: String,
    ulangi: String,
    csrf: String,
}

pub async fn password_form(State(_st): State<AppState>, session: Session) -> Response {
    let csrf = csrf_token(&session).await;
    render(templates::Password {
        csrf: &csrf,
        error: None,
        sukses: false,
    })
}

pub async fn password_submit(
    State(st): State<AppState>,
    session: Session,
    Form(f): Form<PasswordForm>,
) -> Response {
    let csrf = csrf_token(&session).await;
    let page = |error: Option<&'static str>, sukses: bool| {
        render(templates::Password {
            csrf: &csrf,
            error,
            sukses,
        })
    };

    if !csrf_valid(&session, &f.csrf).await {
        return page(Some("Sesi kedaluwarsa."), false);
    }
    if f.baru.len() < 10 {
        return page(Some("Password baru minimal 10 karakter."), false);
    }
    if f.baru != f.ulangi {
        return page(Some("Password baru dan ulangi tidak sama."), false);
    }

    let uid = match super::current_uid(&session).await {
        Some(u) => u,
        None => return Redirect::to("/login").into_response(),
    };

    let hash: String = match sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(uid)
        .fetch_one(&st.pool)
        .await
    {
        Ok(h) => h,
        Err(_) => return page(Some("User tidak ditemukan."), false),
    };

    if !verify_password(&f.lama, &hash) {
        return page(Some("Password lama salah."), false);
    }

    let baru = match hash_password(&f.baru) {
        Ok(h) => h,
        Err(_) => return page(Some("Gagal memproses password."), false),
    };

    let _ = sqlx::query("UPDATE users SET password_hash = $1 WHERE id = $2")
        .bind(&baru)
        .bind(uid)
        .execute(&st.pool)
        .await;

    page(None, true)
}

pub async fn logout(session: Session) -> Response {
    session.flush().await.ok();
    Redirect::to("/login").into_response()
}

pub fn hash_password(plain: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(plain.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| anyhow::anyhow!("hash: {e}"))
}

fn verify_password(plain: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|h| {
            Argon2::default()
                .verify_password(plain.as_bytes(), &h)
                .is_ok()
        })
        .unwrap_or(false)
}
