//! `bx serve`: owns the browsers. Control API on a unix socket (0600, in a 0700 dir);
//! live view (noVNC) on 127.0.0.1, published tailnet-only with `tailscale serve`.
//!
//! Locking: the registry lock is only held to look up or insert a profile's slot. Each slot has
//! its own lock, held for that profile's launch, close and handoff changes, never across another
//! profile's work.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Mutex;

use crate::browser::{Browser, DETECT, data_dir, set_mode};

const LIVE_PAGE: &str = include_str!("../assets/live.html");

#[derive(Clone, Copy, PartialEq)]
enum HandoffState {
    Pending,
    Done,
    Expired,
    Cancelled,
}

struct Handoff {
    /// Short id the agent waits on (`bx wait --id`); the token is only for Nand's link.
    id: String,
    token: String,
    reason: String,
    target: Option<String>,
    created: Instant,
    state: HandoffState,
}

struct Live {
    browser: Browser,
    touched: Instant,
    seen: String,
    handoff: Option<Handoff>,
}

type Slot = Arc<Mutex<Option<Live>>>;

#[derive(Clone)]
struct App {
    slots: Arc<StdMutex<HashMap<String, Slot>>>,
    /// Live-view token -> profile, so a live request never waits on other profiles' slots.
    tokens: Arc<StdMutex<HashMap<String, String>>>,
    /// Final state of handoffs that were replaced or whose browser closed, by id.
    ended: Arc<StdMutex<HashMap<String, &'static str>>>,
    run_dir: PathBuf,
    closing: Arc<AtomicBool>,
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

fn handoff_ttl() -> Duration {
    Duration::from_secs(60 * env_num("BX_HANDOFF_MIN", 30))
}

pub async fn serve() -> Result<()> {
    let run_dir = run_dir();
    std::fs::create_dir_all(&run_dir)?;
    set_mode(&run_dir, 0o700);
    // One service at a time: a second one must not unlink the first one's socket.
    let lock = std::fs::File::create(run_dir.join("bx.lock"))?;
    lock.try_lock().map_err(|_| anyhow!("bx serve is already running"))?;

    let app = App { slots: Arc::default(), tokens: Arc::default(), ended: Arc::default(), run_dir: run_dir.clone(), closing: Arc::default() };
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

    let live_port = env_num("BX_LIVE_PORT", 7651);
    let tcp = tokio::net::TcpListener::bind(("127.0.0.1", live_port as u16)).await.context("live port in use")?;
    let sock = socket_path();
    let _ = std::fs::remove_file(&sock);
    let unix = tokio::net::UnixListener::bind(&sock)?;
    set_mode(&sock, 0o600);
    eprintln!("bx: control {}, live 127.0.0.1:{live_port}", sock.display());

    tokio::spawn(reaper(app.clone()));
    tokio::select! {
        r = axum::serve(unix, control) => r?,
        r = axum::serve(tcp, live) => r?,
        _ = tokio::signal::ctrl_c() => {},
        _ = sigterm() => {},
    }
    // Close every Chrome gracefully and at once, so profiles are flushed within systemd's deadline.
    app.closing.store(true, Ordering::SeqCst);
    let slots: Vec<Slot> = app.slots.lock().unwrap().values().cloned().collect();
    futures_util::future::join_all(slots.into_iter().map(|s| async move {
        if let Some(live) = s.lock().await.take() {
            live.browser.close().await;
        }
    }))
    .await;
    drop(lock);
    Ok(())
}

async fn sigterm() {
    let mut s = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal");
    s.recv().await;
}

/// `tailscale status`, read when needed (at boot, tailscaled may not be up yet).
async fn tailscale_self() -> Option<Value> {
    let out = tokio::process::Command::new("tailscale").args(["status", "--json"]).output().await.ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

/// The tailnet HTTPS address the live view is published on.
async fn live_base() -> String {
    if let Ok(b) = std::env::var("BX_LIVE_URL") {
        return b;
    }
    let port = env_num("BX_LIVE_HTTPS_PORT", 8446);
    let host = tailscale_self()
        .await
        .and_then(|v| v["Self"]["DNSName"].as_str().map(|s| s.trim_end_matches('.').to_string()))
        .unwrap_or_else(|| "localhost".into());
    format!("https://{host}:{port}")
}

/// Who may open live views: the tailnet user who owns this machine (or BX_LIVE_USER).
async fn live_user() -> Option<String> {
    if let Ok(u) = std::env::var("BX_LIVE_USER") {
        return Some(u);
    }
    let v = tailscale_self().await?;
    let id = v["Self"]["UserID"].as_u64()?;
    v["User"][id.to_string()]["LoginName"].as_str().map(String::from)
}

fn state_name(h: &Handoff) -> &'static str {
    match h.state {
        HandoffState::Pending if h.created.elapsed() > handoff_ttl() => "expired",
        HandoffState::Pending => "pending",
        HandoffState::Done => "done",
        HandoffState::Expired => "expired",
        HandoffState::Cancelled => "cancelled",
    }
}

/// Forgets a handoff's link and keeps its final state for `bx wait --id`.
fn retire(app: &App, h: &Handoff) {
    app.tokens.lock().unwrap().remove(&h.token);
    let state = match state_name(h) {
        "pending" => "cancelled", // its browser closed
        s => s,
    };
    let mut ended = app.ended.lock().unwrap();
    if ended.len() > 500 {
        ended.clear();
    }
    ended.insert(h.id.clone(), state);
}

fn slot(app: &App, profile: &str) -> Slot {
    app.slots.lock().unwrap().entry(profile.to_string()).or_default().clone()
}

fn all_slots(app: &App) -> Vec<(String, Slot)> {
    app.slots.lock().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// Closes browsers that died or sat idle, and expires handoffs nobody finished.
/// Activity: a bx call, a tab URL/title change, or a CDP client attached to a tab (an agent).
async fn reaper(app: App) {
    let idle = Duration::from_secs(60 * env_num("BX_IDLE_MIN", 30));
    loop {
        tokio::time::sleep(Duration::from_secs(30)).await;
        for (name, s) in all_slots(&app) {
            let Ok(mut guard) = s.try_lock() else { continue }; // busy: launching, closing, in use
            let Some(live) = guard.as_mut() else { continue };
            if let Some(h) = &mut live.handoff {
                if h.state == HandoffState::Pending && h.created.elapsed() > handoff_ttl() {
                    h.state = HandoffState::Expired;
                    app.tokens.lock().unwrap().remove(&h.token);
                    live.browser.stop_vnc();
                }
            }
            let dead = !live.browser.alive();
            if !dead {
                let pages = live.browser.cdp.pages().await.unwrap_or_default();
                let seen = format!("{pages:?}");
                if seen != live.seen || pages.iter().any(|p| p["attached"] == true) {
                    live.seen = seen;
                    live.touched = Instant::now();
                }
            }
            let pending = live.handoff.as_ref().is_some_and(|h| h.state == HandoffState::Pending);
            if dead || (!pending && live.touched.elapsed() > idle) {
                if let Some(live) = guard.take() {
                    eprintln!("bx: closing {name} ({})", if dead { "exited" } else { "idle" });
                    live.handoff.iter().for_each(|h| retire(&app, h));
                    live.browser.close().await;
                }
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
    url: Option<String>,
    #[serde(default)]
    cancel: bool,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    timeout: u64,
}

fn default_profile() -> String {
    "default".into()
}

fn reply(r: Result<Value>) -> Response {
    match r {
        Ok(v) => Json(v).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": format!("{e:#}") }))).into_response(),
    }
}

fn valid(profile: &str) -> Result<()> {
    if profile.is_empty() || profile.len() > 40 || !profile.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        bail!("profile names are 1-40 letters, digits, - or _");
    }
    Ok(())
}

/// Runs `f` on the profile's running browser, starting it first if needed.
async fn with_live<T>(app: &App, profile: &str, f: impl AsyncFnOnce(&mut Live) -> Result<T>) -> Result<T> {
    valid(profile)?;
    if app.closing.load(Ordering::SeqCst) {
        bail!("service is shutting down; retry in a few seconds");
    }
    let s = slot(app, profile);
    let mut guard = s.lock().await;
    if let Some(live) = guard.as_mut() {
        if !live.browser.alive() {
            if let Some(dead) = guard.take() {
                dead.handoff.iter().for_each(|h| retire(app, h));
                dead.browser.close().await;
            }
        }
    }
    if guard.is_none() {
        // Checked again under the slot lock: shutdown may have snapshotted the slots meanwhile.
        if app.closing.load(Ordering::SeqCst) {
            bail!("service is shutting down; retry in a few seconds");
        }
        let max = env_num("BX_MAX", 4) as usize;
        let running: Vec<String> = all_slots(app)
            .into_iter()
            .filter(|(n, s)| n != profile && s.try_lock().map(|g| g.is_some()).unwrap_or(true))
            .map(|(n, _)| n)
            .collect();
        if running.len() >= max {
            bail!("{max} browsers already open ({}); `bx stop -p <name>` one you own first", running.join(", "));
        }
        let browser = Browser::launch(profile, &data_dir().join("profiles").join(profile)).await?;
        *guard = Some(Live { browser, touched: Instant::now(), seen: String::new(), handoff: None });
    }
    let live = guard.as_mut().expect("just started");
    live.touched = Instant::now();
    f(live).await
}

fn describe(live: &Live) -> Value {
    json!({
        "profile": live.browser.profile,
        "port": live.browser.port,
        "cdp": format!("http://127.0.0.1:{}", live.browser.port),
        "ws": live.browser.ws_url,
        "display": format!(":{}", live.browser.display),
        "idle_s": live.touched.elapsed().as_secs(),
        "handoff": live.handoff.as_ref().filter(|h| h.state == HandoffState::Pending).map(|h| json!({ "reason": h.reason })),
    })
}

async fn start(State(app): State<App>, Json(r): Json<Req>) -> Response {
    reply(with_live(&app, &r.profile, async |live| Ok(describe(live))).await)
}

async fn stop(State(app): State<App>, Json(r): Json<Req>) -> Response {
    if let Err(e) = valid(&r.profile) {
        return reply(Err(e));
    }
    let s = slot(&app, &r.profile);
    let mut guard = s.lock().await;
    // Closed while the slot stays locked, so a start for this profile waits for Chrome to exit.
    let stopped = match guard.take() {
        Some(live) => {
            live.handoff.iter().for_each(|h| retire(&app, h));
            live.browser.close().await;
            json!(r.profile)
        }
        None => Value::Null,
    };
    reply(Ok(json!({ "stopped": stopped })))
}

async fn list(State(app): State<App>) -> Response {
    let mut running = vec![];
    for (name, s) in all_slots(&app) {
        match s.try_lock() {
            Ok(g) => running.extend(g.as_ref().map(describe)),
            Err(_) => running.push(json!({ "profile": name, "state": "busy (starting, stopping or in a handoff change)" })),
        }
    }
    let mut profiles: Vec<String> =
        std::fs::read_dir(data_dir().join("profiles")).into_iter().flatten().flatten().map(|d| d.file_name().to_string_lossy().into()).collect();
    profiles.sort();
    reply(Ok(json!({ "running": running, "profiles": profiles })))
}

/// Every tab of the profile with what it shows (ok, challenge, blocked). Queried outside the slot lock.
async fn tabs(app: &App, profile: &str) -> Result<Value> {
    valid(profile)?;
    let cdp = {
        let s = slot(app, profile);
        let mut g = s.lock().await;
        let live = g.as_mut().filter(|l| l.browser.alive_now()).context("not running; `bx start` first")?;
        live.touched = Instant::now();
        live.browser.cdp.clone()
    };
    let mut out = vec![];
    for p in cdp.pages().await? {
        let id = p["targetId"].as_str().unwrap_or_default();
        // A tab stuck on an alert or a hung renderer must not stall `bx check` / `bx wait`.
        let state = tokio::time::timeout(Duration::from_secs(3), cdp.eval(id, DETECT))
            .await
            .ok()
            .and_then(|r| r.ok())
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or("unknown".into());
        out.push(json!({ "url": p["url"], "title": p["title"], "state": state }));
    }
    Ok(json!(out))
}

async fn check(State(app): State<App>, Json(r): Json<Req>) -> Response {
    reply(tabs(&app, &r.profile).await.map(|t| json!({ "profile": r.profile, "tabs": t })))
}

async fn handoff(State(app): State<App>, Json(r): Json<Req>) -> Response {
    let run_dir = app.run_dir.clone();
    let res = with_live(&app, &r.profile, async |live| {
        if r.cancel {
            if let Some(h) = live.handoff.as_mut().filter(|h| h.state == HandoffState::Pending && r.id.as_ref().is_none_or(|id| *id == h.id)) {
                h.state = HandoffState::Cancelled;
                app.tokens.lock().unwrap().remove(&h.token);
                live.browser.stop_vnc();
            }
            return Ok(json!({ "profile": r.profile, "handoff": "cancelled" }));
        }
        let target = match &r.url {
            Some(url) => {
                let pages = live.browser.cdp.pages().await?;
                let hit = pages.iter().find(|p| p["url"] == url.as_str()).or_else(|| pages.iter().find(|p| p["url"].as_str().is_some_and(|u| u.contains(url.as_str()))));
                Some(hit.and_then(|p| p["targetId"].as_str()).with_context(|| format!("no tab with URL {url} (see `bx check`)"))?.to_string())
            }
            None => None,
        };
        // One handoff per profile (one screen). A repeat call for the same tab gets the same link;
        // anything else is refused before Nand's view changes.
        if let Some(h) = live.handoff.as_mut().filter(|h| state_name(h) == "pending") {
            if h.target.is_none() || h.target != target {
                bail!("Nand is already handling another handoff on this profile ({}); `bx wait --id <yours>` or retry in a minute", h.reason);
            }
            if !r.reason.is_empty() {
                h.reason = r.reason.clone();
            }
        } else {
            if let Some(old) = &live.handoff {
                retire(&app, old);
            }
            let t = token();
            app.tokens.lock().unwrap().insert(t.clone(), r.profile.clone());
            let id = t[..8].to_string();
            live.handoff = Some(Handoff { id, token: t, reason: r.reason.clone(), target: target.clone(), created: Instant::now(), state: HandoffState::Pending });
        }
        // The agent's tab goes to the front, so Nand sees the right page.
        if let Some(id) = &target {
            live.browser.cdp.call("Target.activateTarget", json!({ "targetId": id }), None).await?;
        }
        live.browser.vnc_socket(&run_dir).await?;
        let h = live.handoff.as_ref().expect("set above");
        Ok(json!({ "profile": r.profile, "id": h.id, "url": format!("{}/live/{}", live_base().await, h.token), "expires_min": handoff_ttl().as_secs() / 60 }))
    })
    .await;
    reply(res)
}

/// Waits up to `timeout` s (default 100, so it fits an agent's tool-call limit) for the handoff
/// to end: done, expired, cancelled, or none (no handoff, e.g. after a service restart).
async fn wait(State(app): State<App>, Json(r): Json<Req>) -> Response {
    if let Err(e) = valid(&r.profile) {
        return reply(Err(e));
    }
    let until = Instant::now() + Duration::from_secs(if r.timeout == 0 { 100 } else { r.timeout.min(540) });
    loop {
        let state = {
            let s = slot(&app, &r.profile);
            let mut g = s.lock().await;
            let current = g.as_mut().and_then(|live| {
                live.touched = Instant::now();
                live.handoff.as_ref().filter(|h| r.id.as_ref().is_none_or(|id| *id == h.id)).map(state_name)
            });
            current
                .or_else(|| r.id.as_ref().and_then(|id| app.ended.lock().unwrap().get(id).copied()))
                .unwrap_or("none")
        };
        if state != "pending" || Instant::now() >= until {
            let t = tabs(&app, &r.profile).await.unwrap_or(json!([]));
            return reply(Ok(json!({ "profile": r.profile, "handoff": state, "tabs": t })));
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

fn token() -> String {
    let mut b = [0u8; 24];
    getrandom::fill(&mut b).expect("random");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The slot whose pending, unexpired handoff has this token.
async fn by_token(app: &App, token: &str) -> Option<Slot> {
    let profile = app.tokens.lock().unwrap().get(token).cloned()?;
    let s = app.slots.lock().unwrap().get(&profile).cloned()?;
    let ok = s.lock().await.as_ref().and_then(|l| l.handoff.as_ref()).is_some_and(|h| {
        h.state == HandoffState::Pending && h.created.elapsed() <= handoff_ttl() && h.token == token
    });
    if ok { Some(s) } else { None }
}

/// Live views through Tailscale Serve need the machine owner's login (Serve sets the header for
/// tailnet users; tagged devices and Funnel get none, so they are refused). Direct requests to
/// 127.0.0.1 (no forwarding header) come from this machine, whose users are trusted (README).
async fn allowed(headers: &HeaderMap) -> bool {
    let proxied = headers.contains_key("x-forwarded-for") || headers.contains_key("tailscale-user-login");
    match headers.get("tailscale-user-login").and_then(|v| v.to_str().ok()) {
        Some(who) => live_user().await.is_some_and(|u| u == who),
        None => !proxied,
    }
}

fn denied(msg: &'static str) -> Response {
    (StatusCode::FORBIDDEN, [(header::REFERRER_POLICY, "no-referrer")], Html(msg)).into_response()
}

async fn live_page(State(app): State<App>, headers: HeaderMap, Path(token): Path<String>) -> Response {
    if !allowed(&headers).await {
        return denied("Not allowed: open this from Nand's tailnet login.");
    }
    let Some(s) = by_token(&app, &token).await else {
        return (StatusCode::NOT_FOUND, [(header::REFERRER_POLICY, "no-referrer")], Html("This handoff is finished, expired, or the link is wrong.")).into_response();
    };
    let (profile, reason) = {
        let g = s.lock().await;
        let Some(live) = g.as_ref() else { return StatusCode::NOT_FOUND.into_response() };
        (live.browser.profile.clone(), live.handoff.as_ref().map(|h| h.reason.clone()).unwrap_or_default())
    };
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let page = LIVE_PAGE.replace("{{PROFILE}}", &esc(&profile)).replace("{{REASON}}", &esc(&reason));
    ([(header::REFERRER_POLICY, "no-referrer"), (header::CACHE_CONTROL, "no-store")], Html(page)).into_response()
}

async fn live_done(State(app): State<App>, headers: HeaderMap, Path(token): Path<String>) -> Response {
    if !allowed(&headers).await {
        return denied("Not allowed.");
    }
    let Some(s) = by_token(&app, &token).await else { return StatusCode::NOT_FOUND.into_response() };
    let mut g = s.lock().await;
    let Some(live) = g.as_mut() else { return StatusCode::NOT_FOUND.into_response() };
    match live.handoff.as_mut() {
        Some(h) if h.token == token && h.state == HandoffState::Pending => {
            h.state = HandoffState::Done;
            app.tokens.lock().unwrap().remove(&token);
        }
        _ => return StatusCode::NOT_FOUND.into_response(),
    }
    live.browser.stop_vnc();
    live.touched = Instant::now();
    Json(json!({ "done": true })).into_response()
}

async fn live_ws(State(app): State<App>, headers: HeaderMap, Path(token): Path<String>, ws: WebSocketUpgrade) -> Response {
    if !allowed(&headers).await {
        return denied("Not allowed.");
    }
    let Some(s) = by_token(&app, &token).await else { return StatusCode::NOT_FOUND.into_response() };
    // Validated and connected under the slot lock, so a link can never reach a later handoff's screen.
    let vnc = {
        let mut g = s.lock().await;
        let Some(live) = g.as_mut() else { return StatusCode::NOT_FOUND.into_response() };
        if !live.handoff.as_ref().is_some_and(|h| h.token == token && state_name(h) == "pending") {
            return StatusCode::NOT_FOUND.into_response();
        }
        let sock = match live.browser.vnc_socket(&app.run_dir).await {
            Ok(p) => p,
            Err(e) => return reply(Err(e)),
        };
        match tokio::net::UnixStream::connect(&sock).await {
            Ok(v) => v,
            Err(e) => return reply(Err(e.into())),
        }
    };
    ws.protocols(["binary"]).on_upgrade(move |socket| pump(socket, vnc)) // ends when x11vnc stops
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
