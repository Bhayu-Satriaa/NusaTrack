//! Entry point. Logika ada di library (`src/lib.rs`) supaya bisa dites integrasi.

use axum::{
    middleware,
    routing::{get, post},
    Router,
};
use nusatrack::{
    auth, config, db,
    routes::{self, api, archive, importer, letters, master, reports},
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
    db::set_pool(pool.clone());

    // Subcommand ops: `nusatrack set-password <email>` lalu password dari stdin
    if let Some(cmd) = std::env::args().nth(1) {
        match cmd.as_str() {
            "set-password" => {
                let email = std::env::args()
                    .nth(2)
                    .ok_or_else(|| anyhow::anyhow!("pakai: nusatrack set-password <email>"))?;
                let mut pw = String::new();
                std::io::BufRead::read_line(&mut std::io::stdin().lock(), &mut pw)?;
                db::set_password(&pool, &email, pw.trim()).await?;
                println!("password {email} diperbarui");
                return Ok(());
            }
            "api-token" => {
                let nama = std::env::args()
                    .nth(2)
                    .ok_or_else(|| anyhow::anyhow!("pakai: nusatrack api-token <nama>"))?;
                let token = api::buat_token(&pool, &nama).await?;
                println!("token untuk '{nama}' (simpan sekarang, tidak ditampilkan lagi):");
                println!("{token}");
                return Ok(());
            }
            "hash" => {
                let mut pw = String::new();
                std::io::BufRead::read_line(&mut std::io::stdin().lock(), &mut pw)?;
                println!("{}", auth::handlers::hash_password(pw.trim())?);
                return Ok(());
            }
            _ => {}
        }
    }
    db::ensure_admin(&pool).await?;

    let session_store = PostgresStore::new(pool.clone());
    session_store.migrate().await?;
    let session_layer = SessionManagerLayer::new(session_store)
        .with_secure(cfg.cookie_secure)
        .with_expiry(Expiry::OnInactivity(time::Duration::hours(12)));

    let state = AppState {
        pool,
        upload_dir: cfg.upload_dir.clone(),
        base_url: cfg.base_url.clone(),
        asset_base: cfg.asset_base.clone(),
    };

    let protected = Router::new()
        .route("/", get(reports::dashboard))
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
        .route("/surat/{id}/pdf", get(nusatrack::pdf::surat_pdf))
        .route("/surat/{id}/pratinjau", get(nusatrack::pdf::pratinjau))
        .route("/surat/{id}/batal", post(letters::cancel))
        .route("/surat/{id}/kirim", post(letters::kirim))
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
        .route("/log", get(reports::log_page))
        .route("/arsip", get(archive::list).post(archive::unggah))
        .route("/arsip/{id}/unduh", get(archive::unduh))
        .route("/arsip/{id}/hapus", post(archive::hapus))
        .route("/impor", get(importer::form).post(importer::unggah))
        .route("/impor/lihat", get(importer::lihat))
        .route("/impor/{batch}", post(importer::commit))
        .route("/surat/export", get(reports::export_csv))
        .route(
            "/pengaturan",
            get(master::settings).post(master::settings_save),
        )
        // halaman invoice (butuh login): PDF & pratinjau
        .route("/invoice/{id}/pdf", get(nusatrack::pdf::invoice_pdf_web))
        .route("/invoice/{id}/pratinjau", get(nusatrack::pdf::invoice_pratinjau))
        .route_layer(middleware::from_fn(auth::require_login));

    let app = Router::new()
        .route(
            "/login",
            get(auth::handlers::login_form).post(auth::handlers::login_submit),
        )
        .merge(routes::router())
        // API bot: auth lewat Bearer token, bukan session
        .merge(
            Router::new()
                .route("/api/v1/invoices", post(api::buat_invoice))
                .route("/api/v1/invoices/preview", post(api::preview_invoice))
                .route("/api/v1/invoices/{id}/pdf", get(api::pdf_invoice))
                .route_layer(middleware::from_fn_with_state(
                    state.clone(),
                    api::wajib_token,
                )),
        )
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
