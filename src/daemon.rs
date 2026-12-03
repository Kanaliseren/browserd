//! `bx serve`: owns the browsers. Control API on a unix socket (0600, in a 0700 dir);
//! live view (noVNC) on 127.0.0.1, published tailnet-only with `tailscale serve`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Mutex;

use crate::browser::{Browser, DETECT, data_dir, set_mode};

const LIVE_PAGE: &str = include_str!("../assets/live.html");

struct Handoff {
    token: String,
    reason: String,
    done: bool,
}

struct Entry {
    browser: Browser,
    touched: Instant,
    seen: String,
    handoff: Option<Handoff>,
}

#[derive(Clone)]
struct App {
    browsers: Arc<Mutex<HashMap<String, Entry>>>,
    run_dir: PathBuf,
    live_base: String,
}

pub fn run_dir() -> PathBuf {
    std::env::var("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("browserd")).unwrap_or_else(|_| data_dir().join("run"))
}

pub fn socket_path() -> PathBuf {
    run_dir().join("bx.sock")
}

fn env_num(key: &str, default: u64) -> u64 {
    std::env::var(key).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

pub async fn serve() -> Result<()> {
    let run_dir = run_dir();
    std::fs::create_dir_all(&run_dir)?;
    set_mode(&run_dir, 0o700);
    let app = App { browsers: Arc::default(), run_dir: run_dir.clone(), live_base: live_base().await };

    let control = Router::new()
        .route("/start", post(start))
        .route("/stop", post(stop))
        .route("/list", get(list))
        .route("/check", post(check))
        .route("/handoff", post(handoff))
        .route("/wait", post(wait))
        .with_state(app.clone());
    let live = Router::new()
        .route("/live/{token}", get(live_page))
        .route("/live/{token}/ws", get(live_ws))
        .route("/live/{token}/done", post(live_done))
        .nest_service("/novnc", tower_http::services::ServeDir::new("/usr/share/novnc"))
        .with_state(app.clone());

    let sock = socket_path();
    let _ = std::fs::remove_file(&sock);
    let unix = tokio::net::UnixListener::bind(&sock)?;
    set_mode(&sock, 0o600);
    let live_port = env_num("BX_LIVE_PORT", 7651);
    let tcp = tokio::net::TcpListener::bind(("127.0.0.1", live_port as u16)).await.context("live port in use")?;
    eprintln!("bx: control {}, live {} -> 127.0.0.1:{live_port}", sock.display(), app.live_base);

    tokio::spawn(reaper(app.clone()));
    let shutdown = app.clone();
    tokio::select! {
        r = axum::serve(unix, control) => r?,
        r = axum::serve(tcp, live) => r?,
        _ = tokio::signal::ctrl_c() => {},
        _ = sigterm() => {},
    }
    // Close every Chrome gracefully so profiles are flushed.
    for (_, e) in shutdown.browsers.lock().await.drain() {
        e.browser.close().await;
    }
    Ok(())
}

async fn sigterm() {
    let mut s = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal");
    s.recv().await;
}

/// The tailnet HTTPS address the live view is published on.
async fn live_base() -> String {
    if let Ok(b) = std::env::var("BX_LIVE_URL") {
        return b;
    }
    let port = env_num("BX_LIVE_HTTPS_PORT", 8446);
    let out = tokio::process::Command::new("tailscale").args(["status", "--json"]).output().await;
    let host = out
        .ok()
        .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
        .and_then(|v| v["Self"]["DNSName"].as_str().map(|s| s.trim_end_matches('.').to_string()))
        .unwrap_or_else(|| "localhost".into());
    format!("https://{host}:{port}")
}

/// Closes browsers that died or sat idle (no bx call and no tab change) with no open handoff.
async fn reaper(app: App) {
    let idle = Duration::from_secs(60 * env_num("BX_IDLE_MIN", 30));
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let mut map = app.browsers.lock().await;
        let mut gone = vec![];
        for (name, e) in map.iter_mut() {
            if !e.browser.alive() {
                gone.push(name.clone());
                continue;
            }
            let seen = e.browser.cdp.pages().await.map(|p| format!("{p:?}")).unwrap_or_default();
            if seen != e.seen {
                e.seen = seen;
                e.touched = Instant::now();
            }
            if e.handoff.as_ref().is_none_or(|h| h.done) && e.touched.elapsed() > idle {
                gone.push(name.clone());
            }
        }
        for name in gone {
            if let Some(e) = map.remove(&name) {
                eprintln!("bx: closing {name} (idle or exited)");
                e.browser.close().await;
            }
        }
    }
}

#[derive(Deserialize)]
struct Req {
    #[serde(default = "default_profile")]
    profile: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    timeout: u64,
}

fn default_profile() -> String {
    "default".into()
}

fn err(e: anyhow::Error) -> Response {
    (axum::http::StatusCode::BAD_REQUEST, Json(json!({ "error": format!("{e:#}") }))).into_response()
}

fn valid(profile: &str) -> Result<()> {
    if profile.is_empty() || profile.len() > 40 || !profile.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        bail!("profile names are 1-40 letters, digits, - or _");
    }
    Ok(())
}

/// Starts the profile's browser if needed; returns its CDP port.
async fn ensure(app: &App, profile: &str) -> Result<Value> {
    valid(profile)?;
    let mut map = app.browsers.lock().await;
    if let Some(e) = map.get_mut(profile) {
        if e.browser.alive() {
            e.touched = Instant::now();
            return Ok(describe(e));
        }
        map.remove(profile);
    }
    let max = env_num("BX_MAX", 4) as usize;
    if map.len() >= max {
        bail!("{max} browsers already open ({}); `bx stop -p <name>` one first", map.keys().cloned().collect::<Vec<_>>().join(", "));
    }
    let browser = Browser::launch(profile, &data_dir().join("profiles").join(profile)).await?;
    let e = Entry { browser, touched: Instant::now(), seen: String::new(), handoff: None };
    let out = describe(&e);
    map.insert(profile.into(), e);
    Ok(out)
}

fn describe(e: &Entry) -> Value {
    json!({
        "profile": e.browser.profile,
        "port": e.browser.port,
        "cdp": format!("http://127.0.0.1:{}", e.browser.port),
        "display": format!(":{}", e.browser.display),
        "idle_s": e.touched.elapsed().as_secs(),
        "handoff": e.handoff.as_ref().map(|h| json!({ "reason": h.reason, "done": h.done })),
    })
}

async fn start(State(app): State<App>, Json(r): Json<Req>) -> Response {
    match ensure(&app, &r.profile).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(e),
    }
}

async fn stop(State(app): State<App>, Json(r): Json<Req>) -> Response {
    let e = app.browsers.lock().await.remove(&r.profile);
    match e {
        Some(e) => {
            e.browser.close().await;
            Json(json!({ "stopped": r.profile })).into_response()
        }
        None => Json(json!({ "stopped": null, "note": "was not running" })).into_response(),
    }
}

async fn list(State(app): State<App>) -> Json<Value> {
    let map = app.browsers.lock().await;
    let mut profiles: Vec<String> = std::fs::read_dir(data_dir().join("profiles"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.file_name().to_string_lossy().into())
        .collect();
    profiles.sort();
    Json(json!({ "running": map.values().map(describe).collect::<Vec<_>>(), "profiles": profiles }))
}

/// Every tab of the profile with what it shows (ok, challenge, blocked).
async fn tabs(app: &App, profile: &str) -> Result<Value> {
    let cdp = {
        let mut map = app.browsers.lock().await;
        let e = map.get_mut(profile).context("not running; `bx start` first")?;
        e.touched = Instant::now();
        e.browser.cdp.clone()
    };
    let mut out = vec![];
    for p in cdp.pages().await? {
        let id = p["targetId"].as_str().unwrap_or_default();
        let state = cdp.eval(id, DETECT).await.ok().and_then(|v| v.as_str().map(String::from)).unwrap_or("unknown".into());
        out.push(json!({ "url": p["url"], "title": p["title"], "state": state }));
    }
    Ok(json!(out))
}

async fn check(State(app): State<App>, Json(r): Json<Req>) -> Response {
    match tabs(&app, &r.profile).await {
        Ok(t) => Json(json!({ "profile": r.profile, "tabs": t })).into_response(),
        Err(e) => err(e),
    }
}

async fn handoff(State(app): State<App>, Json(r): Json<Req>) -> Response {
    let res: Result<Value> = async {
        ensure(&app, &r.profile).await?;
        let mut map = app.browsers.lock().await;
        let e = map.get_mut(&r.profile).context("not running")?;
        e.browser.vnc_socket(&app.run_dir).await?;
        let h = match &mut e.handoff {
            Some(h) if !h.done => {
                h.reason = r.reason.clone();
                h
            }
            slot => slot.insert(Handoff { token: token(), reason: r.reason.clone(), done: false }),
        };
        Ok(json!({ "profile": r.profile, "url": format!("{}/live/{}", app.live_base, h.token) }))
    }
    .await;
    match res {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(e),
    }
}

/// Waits (up to `timeout` s, max 540 so it fits one agent tool call) for Nand to press Done.
async fn wait(State(app): State<App>, Json(r): Json<Req>) -> Response {
    let until = Instant::now() + Duration::from_secs(r.timeout.clamp(1, 540));
    loop {
        let state = {
            let mut map = app.browsers.lock().await;
            match map.get_mut(&r.profile) {
                None => return err(anyhow::anyhow!("not running")),
                Some(e) => {
                    e.touched = Instant::now();
                    match &e.handoff {
                        None => "none",
                        Some(h) if h.done => "done",
                        Some(_) => "pending",
                    }
                }
            }
        };
        if state != "pending" || Instant::now() >= until {
            let t = tabs(&app, &r.profile).await.unwrap_or(json!([]));
            return Json(json!({ "profile": r.profile, "handoff": state, "tabs": t })).into_response();
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

fn token() -> String {
    let mut b = [0u8; 24];
    getrandom::fill(&mut b).expect("random");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The profile whose open handoff has this token.
async fn by_token(app: &App, token: &str) -> Option<String> {
    let map = app.browsers.lock().await;
    map.iter()
        .find(|(_, e)| e.handoff.as_ref().is_some_and(|h| !h.done && h.token.len() == token.len() && h.token == token))
        .map(|(k, _)| k.clone())
}

async fn live_page(State(app): State<App>, Path(token): Path<String>) -> Response {
    let Some(profile) = by_token(&app, &token).await else {
        return (axum::http::StatusCode::NOT_FOUND, Html("This handoff is finished or the link is wrong.")).into_response();
    };
    let reason = app.browsers.lock().await.get(&profile).and_then(|e| e.handoff.as_ref().map(|h| h.reason.clone())).unwrap_or_default();
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    Html(LIVE_PAGE.replace("{{PROFILE}}", &esc(&profile)).replace("{{REASON}}", &esc(&reason))).into_response()
}

async fn live_done(State(app): State<App>, Path(token): Path<String>) -> Response {
    let Some(profile) = by_token(&app, &token).await else { return axum::http::StatusCode::NOT_FOUND.into_response() };
    let mut map = app.browsers.lock().await;
    if let Some(e) = map.get_mut(&profile) {
        if let Some(h) = &mut e.handoff {
            h.done = true;
        }
        e.browser.stop_vnc();
        e.touched = Instant::now();
    }
    Json(json!({ "done": true })).into_response()
}

async fn live_ws(State(app): State<App>, Path(token): Path<String>, ws: WebSocketUpgrade) -> Response {
    let Some(profile) = by_token(&app, &token).await else { return axum::http::StatusCode::NOT_FOUND.into_response() };
    let sock = {
        let mut map = app.browsers.lock().await;
        let Some(e) = map.get_mut(&profile) else { return axum::http::StatusCode::NOT_FOUND.into_response() };
        match e.browser.vnc_socket(&app.run_dir).await {
            Ok(s) => s,
            Err(e) => return err(e),
        }
    };
    ws.protocols(["binary"]).on_upgrade(move |socket| async move {
        if let Ok(vnc) = tokio::net::UnixStream::connect(&sock).await {
            pump(socket, vnc).await;
        }
    })
}

/// websockify: WebSocket binary frames <-> the VNC byte stream.
async fn pump(ws: WebSocket, vnc: tokio::net::UnixStream) {
    use futures_util::{SinkExt, StreamExt};
    let (mut tx, mut rx) = ws.split();
    let (mut vr, mut vw) = vnc.into_split();
    let up = async {
        while let Some(Ok(m)) = rx.next().await {
            let data = match m {
                Message::Binary(b) => b,
                Message::Close(_) => break,
                _ => continue,
            };
            if vw.write_all(&data).await.is_err() {
                break;
            }
        }
    };
    let down = async {
        let mut buf = vec![0u8; 64 * 1024];
        while let Ok(n) = vr.read(&mut buf).await {
            if n == 0 || tx.send(Message::Binary(buf[..n].to_vec().into())).await.is_err() {
                break;
            }
        }
    };
    tokio::select! { _ = up => {}, _ = down => {} }
}
