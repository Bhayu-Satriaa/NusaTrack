pub mod handlers;

use askama::Template;
use axum::{
    extract::Request,
    middleware::Next,
    response::{Html, IntoResponse, Redirect, Response},
};
use tower_sessions::Session;

pub const UID: &str = "uid";
pub const CSRF: &str = "csrf";

pub fn render<T: Template>(t: T) -> Response {
    match t.render() {
        Ok(html) => Html(html).into_response(),
        Err(e) => crate::error::AppError(anyhow::Error::new(e)).into_response(),
    }
}

/// Ambil user id dari session. None = belum login.
pub async fn current_uid(session: &Session) -> Option<i64> {
    session.get::<i64>(UID).await.ok().flatten()
}

/// Middleware: semua route di bawahnya wajib login.
pub async fn require_login(
    session: Session,
    req: Request,
    next: Next,
) -> Result<Response, Redirect> {
    match current_uid(&session).await {
        Some(_) => Ok(next.run(req).await),
        None => Err(Redirect::to("/login")),
    }
}

/// Token CSRF per session, dibuat sekali saat dibutuhkan.
pub async fn csrf_token(session: &Session) -> String {
    if let Ok(Some(t)) = session.get::<String>(CSRF).await {
        return t;
    }
    let t = new_token();
    let _ = session.insert(CSRF, &t).await;
    t
}

/// Bandingkan token dari form dengan token di session. Constant-time-ish.
pub async fn csrf_valid(session: &Session, form_token: &str) -> bool {
    match session.get::<String>(CSRF).await.ok().flatten() {
        Some(t) => {
            t.len() == form_token.len()
                && t.bytes()
                    .zip(form_token.bytes())
                    .fold(0u8, |acc, (a, b)| acc | (a ^ b))
                    == 0
        }
        None => false,
    }
}

pub fn new_token() -> String {
    use rand::RngCore;
    let mut buf = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut buf);
    buf.iter().map(|b| format!("{b:02x}")).collect()
}
