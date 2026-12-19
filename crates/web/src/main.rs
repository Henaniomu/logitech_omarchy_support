//! `hw_customize`: local web UI for the hwd daemon.
//!
//! Separate process: it edits the config file and talks to the running daemon over
//! its unix socket (`reload`, `status`, `play`). It listens on loopback only and
//! guards against other web pages (token cookie, Host and Origin checks).

use anyhow::{bail, Context, Result};
use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use clap::Parser;
use config::Config;
use serde_json::{json, Value};
use std::{net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
};

const INDEX: &str = include_str!("../static/index.html");

#[derive(Parser)]
#[command(
    version,
    about = "Web UI for the hwd daemon (Logitech G515 / MX Master 4)"
)]
struct Cli {
    /// Port to listen on (127.0.0.1 only)
    #[arg(long, default_value_t = 7878)]
    port: u16,
    /// Do not try to open the browser
    #[arg(long)]
    no_open: bool,
}

struct App {
    token: String,
    port: u16,
    config_path: PathBuf,
}

type Shared = Arc<App>;

fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(std::env::temp_dir);
    dir.join("hw_customize.sock")
}

/// One request/reply with the daemon.
async fn daemon(request: &str) -> Result<String> {
    let work = async {
        let mut s = UnixStream::connect(socket_path()).await?;
        s.write_all(request.as_bytes()).await?;
        s.write_all(b"\n").await?;
        let mut reply = String::new();
        s.read_to_string(&mut reply).await?;
        Ok::<_, std::io::Error>(reply.trim().to_owned())
    };
    match tokio::time::timeout(Duration::from_secs(6), work).await {
        Ok(Ok(r)) => Ok(r),
        Ok(Err(e)) => bail!("daemon not reachable: {e}"),
        Err(_) => bail!("daemon did not answer in time"),
    }
}

fn random_token() -> Result<String> {
    use std::io::Read;
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

fn cookie_token(h: &HeaderMap) -> Option<&str> {
    let raw = h.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';')
        .filter_map(|p| p.trim().strip_prefix("hwt="))
        .next()
}

/// Reject foreign hosts (DNS rebinding), foreign origins (CSRF) and missing token.
async fn guard(State(app): State<Shared>, req: Request, next: Next) -> Response {
    let h = req.headers();
    let host = h
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let ok_host =
        host == format!("127.0.0.1:{}", app.port) || host == format!("localhost:{}", app.port);
    if !ok_host {
        return (StatusCode::FORBIDDEN, "bad host").into_response();
    }
    if let Some(origin) = h.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        if origin != format!("http://{host}") {
            return (StatusCode::FORBIDDEN, "bad origin").into_response();
        }
    }
    // The entry link `/?t=<token>` sets the cookie; everything else needs it.
    if let Some(q) = req.uri().query() {
        if req.uri().path() == "/" && q.split('&').any(|p| p == format!("t={}", app.token)) {
            let mut r = Redirect::to("/").into_response();
            let c = format!("hwt={}; HttpOnly; SameSite=Strict; Path=/", app.token);
            r.headers_mut()
                .insert(header::SET_COOKIE, HeaderValue::from_str(&c).unwrap());
            return r;
        }
    }
    if cookie_token(h) != Some(app.token.as_str()) {
        return (
            StatusCode::UNAUTHORIZED,
            "Open the link printed by `hw_customize` in the terminal (it contains the access token).",
        )
            .into_response();
    }
    let mut r = next.run(req).await;
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

fn err(code: StatusCode, msg: impl ToString) -> Response {
    (code, Json(json!({ "error": msg.to_string() }))).into_response()
}

async fn index() -> Html<&'static str> {
    Html(INDEX)
}

async fn state(State(app): State<Shared>) -> Response {
    let cfg = match Config::load(&app.config_path) {
        Ok(c) => c,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let (status, daemon_error) = match daemon("status").await {
        Ok(s) => (serde_json::from_str::<Value>(&s).ok(), None),
        Err(e) => (None, Some(e.to_string())),
    };
    let keys: Vec<Value> = hidpp::keymap::G515_TKL_ISO
        .iter()
        .map(|k| json!({ "name": k.name, "row": k.row }))
        .collect();
    let waveforms: Vec<&str> = hidpp::haptic::WAVEFORMS.iter().map(|(_, n)| *n).collect();
    Json(json!({
        "config": cfg,
        "daemon": status,
        "daemon_error": daemon_error,
        "keys": keys,
        "waveforms": waveforms,
        "buttons": config::BUTTONS,
        "config_path": app.config_path,
    }))
    .into_response()
}

fn require_json(h: &HeaderMap) -> Result<(), Response> {
    let ct = h
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if ct.starts_with("application/json") {
        Ok(())
    } else {
        Err(err(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "expected application/json",
        ))
    }
}

async fn save(State(app): State<Shared>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(r) = require_json(&headers) {
        return r;
    }
    let cfg: Config = match serde_json::from_value(body) {
        Ok(c) => c,
        Err(e) => return err(StatusCode::BAD_REQUEST, e),
    };
    if let Err(e) = cfg.save(&app.config_path) {
        return err(StatusCode::BAD_REQUEST, e);
    }
    match daemon("reload").await {
        Ok(r) if r.starts_with("ok") => {
            Json(json!({ "saved": true, "applied": true })).into_response()
        }
        Ok(r) => Json(json!({ "saved": true, "applied": false, "message": r })).into_response(),
        Err(e) => Json(json!({
            "saved": true,
            "applied": false,
            "message": format!("Saved, but the daemon is not running: {e}"),
        }))
        .into_response(),
    }
}

async fn play(headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(r) = require_json(&headers) {
        return r;
    }
    let wave = body.get("waveform").and_then(Value::as_str).unwrap_or("");
    if hidpp::haptic::waveform_id(wave).is_none() {
        return err(StatusCode::BAD_REQUEST, "unknown waveform");
    }
    match daemon(&format!("play {wave}")).await {
        Ok(r) if r.starts_with("ok") => Json(json!({ "ok": true })).into_response(),
        Ok(r) => err(StatusCode::CONFLICT, r.trim_start_matches("error ")),
        Err(e) => err(StatusCode::BAD_GATEWAY, e),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_target(false)
        .init();

    let app = Arc::new(App {
        token: random_token().context("generating the access token")?,
        port: cli.port,
        config_path: Config::default_path(),
    });
    let router = Router::new()
        .route("/", get(index))
        .route("/api/state", get(state))
        .route("/api/config", axum::routing::put(save))
        .route("/api/play", post(play))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app.clone());

    let addr = SocketAddr::from(([127, 0, 0, 1], cli.port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("cannot listen on {addr} (is hw_customize already running?)"))?;
    let url = format!("http://127.0.0.1:{}/?t={}", cli.port, app.token);
    println!("hw_customize: {url}\nCtrl-C to stop.");
    if !cli.no_open {
        let _ = std::process::Command::new("xdg-open")
            .arg(&url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
    let shutdown = async {
        let mut term =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = async { match term.as_mut() { Some(t) => { t.recv().await; } None => std::future::pending().await } } => {}
        }
    };
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown)
        .await?;
    Ok(())
}
