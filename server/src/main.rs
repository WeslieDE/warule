mod auth; mod config; mod db; mod error; mod routes_auth; mod routes_games; mod routes_screenshots; mod routes_user; mod state; mod wg; mod ws;
use axum::{routing::{get, post}, Router};
use std::sync::Arc;
use tower_http::{services::{ServeDir, ServeFile}, trace::TraceLayer};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into())).init();
    let cfg = config::Config::load();
    let pool = db::init(&cfg.data_dir).await?;
    let wg_pub = match wg::setup(&pool, &cfg).await {
        Ok(k) => k,
        Err(e) => { tracing::error!("WireGuard-Setup fehlgeschlagen: {e}"); String::new() }
    };
    let web_dir = std::env::var("WARULE_WEB_DIR").unwrap_or_else(|_| "web".into());
    let st = state::AppState {
        db: pool, cfg: Arc::new(cfg.clone()), hub: Default::default(), login_fails: Default::default(), wg_pubkey: Arc::new(wg_pub),
    };
    routes_games::migrate_media(&st).await;
    wg::sync_friends(&st).await;
    let index = format!("{web_dir}/index.html");
    let app = Router::new()
        .merge(routes_auth::router())
        .merge(routes_games::router())
        .merge(routes_user::router())
        .merge(routes_screenshots::router())
        .nest_service("/media", ServeDir::new(format!("{}/media", cfg.data_dir)))
        .route("/api/site", get(site_info))
        .route("/api/wg/enroll", post(wg::enroll))
        .route("/api/wg/peers", get(wg::peers))
        .route("/ws", get(ws::handler))
        .fallback_service(ServeDir::new(&web_dir).fallback(ServeFile::new(index)))
        .layer(axum::middleware::from_fn(error::lang_layer))
        .layer(axum::extract::DefaultBodyLimit::disable())
        .layer(TraceLayer::new_for_http())
        .with_state(st);
    let l = tokio::net::TcpListener::bind(&cfg.bind).await?;
    tracing::info!("Warule-Server auf {}", cfg.bind);
    axum::serve(l, app).await?;
    Ok(())
}

/// Öffentliche Angaben für die Startseite (kein Login nötig); nur http(s)-URLs werden ausgeliefert.
async fn site_info(axum::extract::State(st): axum::extract::State<state::AppState>) -> axum::Json<serde_json::Value> {
    let u = st.cfg.releases_url.trim();
    let ok = u.starts_with("https://") || u.starts_with("http://");
    axum::Json(serde_json::json!({ "releases_url": if ok { u } else { "" } }))
}
