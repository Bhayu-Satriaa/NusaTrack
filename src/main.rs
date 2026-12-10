//! Entry point. Logika ada di library (`src/lib.rs`) supaya bisa dites integrasi.

use axum::{
    middleware,
    routing::{get, post},
    Router,
};
use nusatrack::{
    auth, config, db,
    routes::{self, dashboard, letters, master},
    AppState,
};
use std::net::SocketAddr;
use tower_http::{compression::CompressionLayer, services::ServeDir, trace::TraceLayer};
use tower_sessions::{Expiry, SessionManagerLayer};
use tower_sessions_sqlx_store::PostgresStore;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "nusatrack=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let cfg = config::Config::from_env()?;
    let pool = db::connect(&cfg.database_url).await?;
    db::migrate(&pool).await?;
    db::ensure_admin(&pool).await?;

    let session_store = PostgresStore::new(pool.clone());
    session_store.migrate().await?;
    let session_layer = SessionManagerLayer::new(session_store)
        .with_secure(cfg.cookie_secure)
        .with_expiry(Expiry::OnInactivity(time::Duration::hours(12)));

    let state = AppState {
        pool,
        upload_dir: cfg.upload_dir.clone(),
    };

    let protected = Router::new()
        .route("/", get(dashboard::dashboard))
        .route("/logout", post(auth::handlers::logout))
        .route(
            "/password",
            get(auth::handlers::password_form).post(auth::handlers::password_submit),
        )
        // surat
        .route(
            "/surat",
            get(letters::list).post(letters::create),
        )
        .route("/surat/baru", get(letters::new_form))
        .route("/surat/{id}", get(letters::detail))
        .route("/surat/{id}/batal", post(letters::cancel))
        .route(
            "/surat/{id}/lampiran",
            post(routes::attachments::upload),
        )
        .route(
            "/surat/{id}/lampiran/{aid}",
            get(routes::attachments::unduh),
        )
        .route(
            "/surat/{id}/lampiran/{aid}/hapus",
            post(routes::attachments::hapus),
        )
        // master
        .route(
            "/jenis-surat",
            get(master::categories).post(master::category_create),
        )
        .route(
            "/jenis-surat/{id}",
            get(master::category_edit).post(master::category_update),
        )
        .route("/mitra", get(master::partners).post(master::partner_create))
        .route("/mitra/{id}/toggle", post(master::partner_toggle))
        .route(
            "/pengaturan",
            get(master::settings).post(master::settings_save),
        )
        .route_layer(middleware::from_fn(auth::require_login));

    let app = Router::new()
        .route(
            "/login",
            get(auth::handlers::login_form).post(auth::handlers::login_submit),
        )
        .merge(routes::router())
        .merge(protected)
        .nest_service("/static", ServeDir::new("static"))
        .layer(session_layer)
        .layer(TraceLayer::new_for_http())
        .layer(CompressionLayer::new())
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&cfg.bind).await?;
    tracing::info!("listening on http://{}", cfg.bind);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("shutting down");
}
