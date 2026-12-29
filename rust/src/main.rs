use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::sync::watch;

use personal_mcp_hub::app::build_router;
use personal_mcp_hub::config::load_env;
use personal_mcp_hub::mcp::transport::close_all_mcp_sessions;
use personal_mcp_hub::services::db::SupabaseDb;
use personal_mcp_hub::state::AppState;
use personal_mcp_hub::tools::personal::scheduler;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "personal_mcp_hub=info,tower_http=info".into()),
        )
        .init();

    let env = match load_env() {
        Ok(e) => e,
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    };

    let public_dir = std::env::var("PUBLIC_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let local_pub = PathBuf::from("public");
            if local_pub.exists() {
                local_pub
            } else {
                PathBuf::from("../public")
            }
        });

    let http = reqwest::Client::builder()
        .user_agent("PersonalMcpHub/1.0")
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let db = Arc::new(SupabaseDb::new(
        &env.supabase_url,
        &env.supabase_service_role_key,
        http,
    ));

    let port = env.port;
    let public_base_url = env.public_base_url.clone();
    let state = AppState::new(env, db, public_dir);
    let app = build_router(state.clone());

    let (stop_scheduler, scheduler_stop) = watch::channel(false);
    let reminders = tokio::spawn(scheduler::run(state.clone(), scheduler_stop));

    let addr = format!("0.0.0.0:{port}");
    let listener = TcpListener::bind(&addr)
        .await
        .unwrap_or_else(|e| panic!("Failed to bind {addr}: {e}"));

    println!("[Personal MCP Hub] Listening on http://{addr}");
    println!("[Personal MCP Hub] Public Base URL: {public_base_url}");
    println!("[Personal MCP Hub] Mode: Rust Axum Stateless Gateway");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal(state, stop_scheduler))
        .await
        .unwrap();

    // Let an in-flight reminder be recorded; an unfinished one is retried after its lease.
    let _ = tokio::time::timeout(Duration::from_secs(20), reminders).await;
}

async fn shutdown_signal(state: Arc<AppState>, stop_scheduler: watch::Sender<bool>) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut sig) = signal(SignalKind::terminate()) {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }

    println!("\n[Personal MCP Hub] Shutting down...");
    let _ = stop_scheduler.send(true);
    close_all_mcp_sessions(&state).await;
}
