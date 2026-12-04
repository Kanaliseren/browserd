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
    /// Cleared the moment it ends, so its focus task never moves the screen afterwards.
    active: Arc<AtomicBool>,
}

impl Handoff {
    fn end(&mut self, state: HandoffState) {
        self.state = state;
        self.active.store(false, Ordering::SeqCst);
    }
}

struct Live {
    browser: Browser,
    touched: Instant,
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

/// `$XDG_RUNTIME_DIR/browserd`; without the variable (a cron job, `sudo -u`), systemd's per-user
/// runtime dir it would name, so every client finds the service.
pub fn run_dir() -> PathBuf {
    use std::os::unix::fs::MetadataExt;
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).or_else(|| {
        let uid = std::fs::metadata("/proc/self").ok()?.uid();
        Some(PathBuf::from(format!("/run/user/{uid}"))).filter(|d| d.is_dir())
    });
    runtime.map(|d| d.join("browserd")).unwrap_or_else(|| data_dir().join("run"))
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
    // Logs name each profile's DevTools URL; profiles hold Nand's sessions.
    std::fs::create_dir_all(data_dir())?;
    set_mode(&data_dir(), 0o700);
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
    eprintln!("bx: control {}, live 127.0.0.1:{}", sock.display(), tcp.local_addr()?.port());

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

/// `tailscale status`, read on first need and kept once it answers (at boot, tailscaled may not
/// be up yet). Bounded, since handoffs call it.
async fn tailscale_self() -> Option<Value> {
    static STATUS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    if let Some(v) = STATUS.get() {
        return Some(v.clone());
    }
    let cmd = tokio::process::Command::new("tailscale").args(["status", "--json"]).kill_on_drop(true).output();
    let out = tokio::time::timeout(Duration::from_secs(5), cmd).await.ok()?.ok()?;
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    // Empty until tailscaled has its network map: not worth keeping.
    v["Self"]["DNSName"].as_str().is_some_and(|n| !n.trim_end_matches('.').is_empty()).then(|| STATUS.get_or_init(|| v).clone())
}

/// The tailnet HTTPS address the live view is published on. None while tailscale doesn't answer:
/// a link Nand can't open would leave the agent waiting on nothing.
async fn live_base() -> Option<String> {
    if let Ok(b) = std::env::var("BX_LIVE_URL") {
        return Some(b.trim_end_matches('/').to_string()); // links append `/live/...`
    }
    let port = env_num("BX_LIVE_HTTPS_PORT", 8446);
    let host = tailscale_self().await?["Self"]["DNSName"].as_str()?.trim_end_matches('.').to_string();
    Some(format!("https://{host}:{port}"))
}

/// Who may open live views: the tailnet user who owns this machine (or BX_LIVE_USER).
async fn live_user() -> Option<String> {
    if let Ok(u) = std::env::var("BX_LIVE_USER") {
        return Some(u);
    }
    let v = tailscale_self().await?;
    // A tagged node is owned by its tag, not a person: there's no owner to infer (set BX_LIVE_USER).
    if v["Self"]["Tags"].as_array().is_some_and(|t| !t.is_empty()) {
        return None;
    }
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
    h.active.store(false, Ordering::SeqCst);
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

/// The slot of a profile that has been started; never creates one (only `with_live` does).
fn existing(app: &App, profile: &str) -> Option<Slot> {
    app.slots.lock().unwrap().get(profile).cloned()
}

fn all_slots(app: &App) -> Vec<(String, Slot)> {
    app.slots.lock().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// Closes browsers that died or sat idle, and expires handoffs nobody finished.
/// Activity: a bx call or a CDP client attached to a tab (an agent-browser session stays attached
/// until it idles out). A forgotten tab with a ticking title doesn't count.
async fn reaper(app: App) {
    let idle = Duration::from_secs(60 * env_num("BX_IDLE_MIN", 30));
    loop {
        tokio::time::sleep(Duration::from_secs(30)).await;
        for (name, s) in all_slots(&app) {
            let Ok(mut guard) = s.try_lock() else { continue }; // busy: launching, closing, in use
            let Some(live) = guard.as_mut() else { continue };
            if let Some(h) = &mut live.handoff {
                if h.state == HandoffState::Pending && h.created.elapsed() > handoff_ttl() {
                    h.end(HandoffState::Expired);
                    app.tokens.lock().unwrap().remove(&h.token);
                    live.browser.stop_vnc();
                }
            }
            let dead = !live.browser.alive();
            if !dead && live.browser.cdp.pages().await.unwrap_or_default().iter().any(|p| p["attached"] == true) {
                live.touched = Instant::now();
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
    /// The agent's tab (CDP target id), resolved by `bx handoff -s <session>`.
    #[serde(default)]
    target: Option<String>,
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
    // In its own task: if the client disconnects, this handler is dropped, and a Browser dropped
    // mid-launch or mid-close would be SIGKILLed (kill_on_drop) while holding the profile.
    let (a, p) = (app.clone(), profile.to_string());
    let s = tokio::spawn(async move { ensure(&a, &p).await }).await.map_err(|e| anyhow!("launch task failed: {e}"))??;
    let mut guard = s.lock().await;
    let live = guard.as_mut().context("the browser was stopped meanwhile; retry")?;
    live.touched = Instant::now();
    f(live).await
}

/// Like `with_live`, for a browser that must already be running (a handoff shows a page an agent
/// opened; starting Chrome for it would only leave a browser behind).
async fn with_running<T>(app: &App, profile: &str, f: impl AsyncFnOnce(&mut Live) -> Result<T>) -> Result<T> {
    valid(profile)?;
    let stopped = || anyhow!("profile `{profile}` isn't running, so it has no page to hand off; open one first (`bx ab -p {profile} -s <session> -- open <url>`)");
    let s = existing(app, profile).ok_or_else(stopped)?;
    let mut guard = s.lock().await;
    let live = guard.as_mut().ok_or_else(stopped)?;
    if !live.browser.alive() {
        return Err(stopped()); // the reaper replaces it; nothing of the agent's survived
    }
    live.touched = Instant::now();
    f(live).await
}

/// Starts the profile's browser unless it is running (replacing a dead one); returns its slot.
async fn ensure(app: &App, profile: &str) -> Result<Slot> {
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
        *guard = Some(Live { browser, touched: Instant::now(), handoff: None });
    }
    if let Some(live) = guard.as_mut() {
        live.touched = Instant::now();
    }
    drop(guard);
    Ok(s)
}

fn describe(live: &Live) -> Value {
    json!({
        "profile": live.browser.profile,
        "port": live.browser.port,
        "cdp": format!("http://127.0.0.1:{}", live.browser.port),
        "ws": live.browser.ws_url,
        "agent_ws": live.browser.relay.ws_url,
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
    let Some(s) = existing(&app, &r.profile) else { return reply(Ok(json!({ "stopped": null }))) };
    // In its own task, so a client that disconnects can't cut the graceful close short.
    let stopped = tokio::spawn(async move {
        let mut guard = s.lock().await;
        // Closed while the slot stays locked, so a start for this profile waits for Chrome to exit.
        match guard.take() {
            Some(live) => {
                live.handoff.iter().for_each(|h| retire(&app, h));
                live.browser.close().await;
                json!(r.profile)
            }
            None => Value::Null,
        }
    })
    .await
    .unwrap_or(Value::Null);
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
    reply(Ok(json!({ "running": running, "profiles": profiles, "chrome": chrome_info() })))
}

/// The Chrome build new launches use and when the updater last moved to it: a stale date means
/// the weekly update keeps failing (`journalctl --user -u update-chrome`).
fn chrome_info() -> Value {
    let link = crate::browser::home().join(".local/opt/google-chrome");
    let version = std::fs::read_link(&link).ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()));
    let days = std::fs::symlink_metadata(&link).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).map(|d| d.as_secs() / 86400);
    json!({ "version": version, "days_since_update": days })
}

/// Every tab of the profile with what it shows (ok, challenge, blocked). Queried outside the slot
/// lock, finished by `deadline` (tabs not reached read "unknown").
/// Runs in its own task, so a disconnecting client never drops an eval between attach and detach.
async fn tabs(app: &App, profile: &str, deadline: Instant, only: Option<String>) -> Result<Value> {
    valid(profile)?;
    let cdp = {
        let s = existing(app, profile).context("not running; `bx start` first")?;
        let mut g = s.lock().await;
        // alive() reaps: a Chrome that just exited must not read as running (its CDP would hang).
        let live = g.as_mut().context("not running; `bx start` first")?;
        if !live.browser.alive() {
            bail!("the browser exited; `bx start` restarts it");
        }
        live.touched = Instant::now();
        live.browser.cdp.clone()
    };
    tokio::spawn(scan(cdp, deadline, only)).await?
}

/// Tab states with only each URL's origin: other agents' tabs may hold tokens or private pages.
async fn scan(cdp: Arc<crate::cdp::Cdp>, deadline: Instant, only: Option<String>) -> Result<Value> {
    let mut out = vec![];
    for p in cdp.pages().await? {
        let id = p["targetId"].as_str().unwrap_or_default();
        if only.as_ref().is_some_and(|o| o != id) {
            continue;
        }
        // A tab stuck on an alert or a hung renderer must not stall `bx check` / `bx wait`.
        let left = deadline.saturating_duration_since(Instant::now()).min(Duration::from_secs(3));
        let state = if left.is_zero() { None } else { cdp.eval(id, DETECT, left).await.ok() }
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or("unknown".into());
        out.push(json!({ "origin": origin(p["url"].as_str().unwrap_or_default()), "state": state }));
    }
    Ok(json!(out))
}

/// `https://host:port` for web URLs, else just the scheme (`data:`, `about:`, `chrome:`).
fn origin(url: &str) -> String {
    for scheme in ["https", "http"] {
        if let Some(rest) = url.strip_prefix(scheme).and_then(|r| r.strip_prefix("://")) {
            // The host only: `user:password@` in the authority stays out.
            let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
            return format!("{scheme}://{}", authority.rsplit('@').next().unwrap_or_default());
        }
    }
    let scheme = url.split(':').next().unwrap_or_default();
    if !scheme.is_empty() && scheme.len() < url.len() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)) {
        format!("{scheme}:")
    } else {
        "?".into()
    }
}

async fn check(State(app): State<App>, Json(r): Json<Req>) -> Response {
    reply(tabs(&app, &r.profile, Instant::now() + Duration::from_secs(20), r.target.clone()).await.map(|t| json!({ "profile": r.profile, "tabs": t })))
}

async fn handoff(State(app): State<App>, Json(r): Json<Req>) -> Response {
    if r.cancel {
        return reply(cancel(&app, &r).await);
    }
    if r.target.is_none() && r.url.is_none() {
        // Checked before starting anything: without a tab there's nothing to keep in front for Nand.
        return reply(Err(anyhow!("name your tab: `bx handoff -s <session>` (or --url)")));
    }
    // Before the slot lock (it may call tailscale) and before anything changes on Nand's screen.
    let Some(base) = live_base().await else {
        return reply(Err(anyhow!("no live-view address: tailscale isn't answering; retry in a minute (or set BX_LIVE_URL)")));
    };
    let run_dir = app.run_dir.clone();
    let res = with_running(&app, &r.profile, async |live| {
        let pages = live.browser.cdp.pages().await?;
        let target = match (&r.target, &r.url) {
            (Some(t), _) if pages.iter().any(|p| p["targetId"] == t.as_str()) => Some(t.clone()),
            (Some(_), _) => bail!("your session's tab is gone; `bx ab -s <session> -- tab new <url>` first"),
            (None, Some(url)) => Some(find_tab(&pages, url)?),
            (None, None) => unreachable!("checked above"),
        };
        // One handoff per profile (one screen). A repeat call for the same tab gets the same link;
        // anything else is refused before Nand's view changes.
        let current = live.handoff.as_ref().filter(|h| state_name(h) == "pending");
        let repeat = current.is_some();
        if let Some(h) = current {
            if h.target.is_none() || h.target != target {
                bail!("Nand is already handling another handoff on this profile ({}); retry in a minute", h.reason);
            }
        } else {
            // A fresh x11vnc, so no viewer of an earlier handoff stays connected to this screen.
            live.browser.stop_vnc();
        }
        // The agent's tab (or a sign-in popup it opened) goes to the front, so Nand sees the right
        // page. A repeat call leaves the screen alone: Nand may be in a popup of that tab by now.
        let start = match (&target, repeat) {
            (Some(t), false) => {
                let family = lineage(&live.browser.cdp, &pages, t).await;
                let first = bring_front(&live.browser.cdp, &family, live.browser.display).await?;
                Some((family, first))
            }
            _ => None,
        };
        live.browser.vnc_socket(&run_dir).await?;
        // Recorded only once the screen is ready, so a failed setup never blocks other handoffs.
        if repeat {
            let h = live.handoff.as_mut().expect("pending");
            if !r.reason.is_empty() {
                h.reason = r.reason.clone();
            }
        } else {
            if let Some(old) = &live.handoff {
                retire(&app, old);
            }
            let t = hex(24);
            app.tokens.lock().unwrap().insert(t.clone(), r.profile.clone());
            let id = hex(4); // the agent's handle; independent of the secret link token
            let active = Arc::new(AtomicBool::new(true));
            if let Some((family, last)) = start {
                let known = pages.iter().filter_map(|p| p["targetId"].as_str().map(String::from)).collect();
                let front = Front { start: family.clone(), family, last, known, his_x: HashMap::new(), seen: None, guessed: Default::default(), dialog: None };
                let (cdp, display) = (live.browser.cdp.clone(), live.browser.display);
                tokio::spawn(keep_front(app.clone(), r.profile.clone(), id.clone(), front, cdp, display, active.clone()));
            }
            live.handoff = Some(Handoff { id, token: t, reason: r.reason.clone(), target, created: Instant::now(), state: HandoffState::Pending, active });
        }
        let h = live.handoff.as_ref().expect("set above");
        Ok(json!({ "profile": r.profile, "id": h.id, "url": format!("{base}/live/{}", h.token), "expires_s": handoff_ttl().saturating_sub(h.created.elapsed()).as_secs() }))
    })
    .await;
    reply(res)
}

/// The handoff tab and the popups it opened (and theirs). A popup (`window.open` with features,
/// as sign-in flows use) gets a window of its own; a link opened in a new tab shares its opener's
/// window and is left out, so Nand starts on the agent's page, not its Terms tab.
async fn lineage(cdp: &crate::cdp::Cdp, pages: &[Value], root: &str) -> Vec<String> {
    let window = async |t: &str| cdp.call("Browser.getWindowForTarget", json!({ "targetId": t }), None).await.ok().map(|w| w["windowId"].clone());
    let mut family = vec![(root.to_string(), window(root).await)];
    let mut i = 0;
    while i < family.len() {
        let (parent, parent_window) = family[i].clone();
        for p in pages.iter().filter(|p| p["openerId"] == parent.as_str()) {
            let Some(t) = p["targetId"].as_str() else { continue };
            let w = window(t).await;
            if w.is_some() && w != parent_window && !family.iter().any(|(f, _)| f == t) {
                family.push((t.to_string(), w));
            }
        }
        i += 1;
    }
    family.into_iter().map(|(t, _)| t).collect()
}

const IN_FRONT: &str = "document.visibilityState === 'visible' && document.hasFocus()";

/// Leaves the screen alone if one of `family` is already in front (an agent's sign-in popup must
/// stay above its opener); otherwise raises the tab, then its popups above it, and then a Chrome
/// dialog of theirs that had the keyboard (a file picker the agent opened). Returns the one Nand
/// starts on.
async fn bring_front(cdp: &Arc<crate::cdp::Cdp>, family: &[String], display: u32) -> Result<String> {
    let fronts = futures_util::future::join_all(family.iter().map(|t| cdp.eval(t, IN_FRONT, Duration::from_millis(300)))).await;
    if let Some((t, _)) = family.iter().zip(&fronts).find(|(_, r)| r.as_ref().is_ok_and(|v| *v == true)) {
        return Ok(t.clone());
    }
    let before = crate::browser::x_focus(display).await;
    for t in family {
        cdp.call("Target.activateTarget", json!({ "targetId": t }), None).await?;
    }
    // Chrome moves the keyboard to the raised window shortly after; a dialog of that window (a
    // file picker the agent opened) goes back on top of it, with the keyboard.
    for _ in 0..10 {
        match crate::browser::x_focus(display).await {
            Some((top, owner)) if top != owner => {
                crate::browser::x_raise(display, top).await;
                break;
            }
            Some((top, _)) if Some((top, top)) != before => {
                if let Some(d) = crate::browser::x_dialog_of(display, top).await {
                    crate::browser::x_raise(display, d).await;
                }
                break;
            }
            _ => tokio::time::sleep(Duration::from_millis(30)).await,
        }
    }
    Ok(family.last().cloned().unwrap_or_default())
}

/// Nand's tabs during a handoff: the handoff tab, tabs he opens himself, and what they open.
struct Front {
    family: Vec<String>,
    /// The one of his he was last on; it comes back when another agent takes the screen.
    last: String,
    known: std::collections::HashSet<String>,
    /// His windows: the X window that holds the keyboard -> Chrome's window id. Tells which of his
    /// windows he is in when no page has the keyboard (his address bar), and that a window of
    /// another agent's took it (its dialog).
    his_x: HashMap<u32, i64>,
    /// A pair seen once: learned only if the next tick sees it too, since an agent's new window
    /// holds the keyboard for a few ms while his page still reports focus.
    seen: Option<(u32, i64)>,
    /// `his_x` entries only guessed (an unknown X window holding a new window of his): page focus
    /// overrides them.
    guessed: std::collections::HashSet<u32>,
    /// The family the handoff started with: its windows are never guessed (an agent's sign-in
    /// popup covers its opener, so another agent's window would be the only candidate).
    start: Vec<String>,
    /// His dialog of Chrome's own (file picker) holding the keyboard: it comes back on top too.
    dialog: Option<u32>,
}

impl Front {
    /// A new tab is his if one of his opened it, or it starts on one of Chrome's own pages (ctrl+T,
    /// +, history, passwords; agents' tabs start on about:blank or a URL).
    fn is_his(&self, page: &Value) -> bool {
        page["openerId"].as_str().is_some_and(|o| self.family.iter().any(|f| f == o))
            || page["url"].as_str().is_some_and(|u| u.starts_with("chrome://"))
    }

    /// A new tab of his becomes the one he's on: ctrl+T puts the keyboard in the address bar, so
    /// the page never reports focus until another of his has it.
    fn adopt(&mut self, tid: String) {
        self.family.push(tid.clone());
        self.last = tid;
    }

    fn back(&self) -> String {
        if self.family.contains(&self.last) { self.last.clone() } else { self.family.last().cloned().unwrap_or_default() }
    }
}

/// While handoff `id` is pending, keeps Nand's tabs in front of tabs other agents open or select
/// (his view is the whole screen). Two loops share his tabs: one answers Chrome's `targetCreated`
/// events at once (ctrl+T starts on the new-tab page; agents' tabs start on about:blank or a URL),
/// one checks every 0.15 s that one of his tabs is in front (visible and holding the keyboard) and
/// cancels the handoff when his last tab is closed.
async fn keep_front(app: App, profile: String, id: String, front: Front, cdp: Arc<crate::cdp::Cdp>, display: u32, active: Arc<AtomicBool>) {
    let deadline = Instant::now() + handoff_ttl();
    let on = |a: &AtomicBool| a.load(Ordering::SeqCst) && Instant::now() < deadline;
    let front = Arc::new(StdMutex::new(front));
    let mut events = cdp.events();
    let _ = cdp.call("Target.setDiscoverTargets", json!({ "discover": true }), None).await;
    let (f, c, a) = (front.clone(), cdp.clone(), active.clone());
    let on_events = async move {
        loop {
            let v = match events.recv().await {
                Ok(v) => v,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                Err(_) => continue,
            };
            let info = &v["params"]["targetInfo"];
            if v["method"] != "Target.targetCreated" || info["type"] != "page" {
                continue;
            }
            let tid = info["targetId"].as_str().unwrap_or_default().to_string();
            let back = {
                let mut f = f.lock().unwrap();
                if !f.known.insert(tid.clone()) {
                    continue;
                }
                if f.is_his(info) {
                    f.adopt(tid);
                    continue;
                }
                (f.back(), f.dialog)
            };
            if on(&a) {
                let _ = c.call("Target.activateTarget", json!({ "targetId": back.0 }), None).await;
                if let Some(d) = back.1 {
                    crate::browser::x_raise(display, d).await;
                }
            }
        }
    };
    let (f, c, a) = (front, cdp, active.clone());
    let sweep = async move {
        let window = async |t: &str| c.call("Browser.getWindowForTarget", json!({ "targetId": t }), None).await.ok().and_then(|w| w["windowId"].as_i64());
        // No CDP event says "another tab was selected", so this poll is the bound for that case.
        let mut tick = tokio::time::interval(Duration::from_millis(150));
        loop {
            tick.tick().await;
            // Pruned below only if they were his before this snapshot: one the event loop adopts
            // meanwhile isn't in `pages` yet and must stay.
            let before = f.lock().unwrap().family.clone();
            let Ok(pages) = c.pages().await else { return };
            let (family, mut intruder) = {
                let mut f = f.lock().unwrap();
                let mut intruder = false;
                // Tabs the event stream missed (it can lag) count as another agent's.
                for p in &pages {
                    let tid = p["targetId"].as_str().unwrap_or_default().to_string();
                    // Only tabs created since the handoff began: older ones were sorted by
                    // `lineage` (an agent's new-tab link stays out).
                    if f.known.insert(tid.clone()) {
                        if f.is_his(p) {
                            f.adopt(tid);
                        } else {
                            intruder = true;
                        }
                    }
                }
                f.family.retain(|t| !before.contains(t) || pages.iter().any(|p| p["targetId"] == t.as_str()));
                (f.family.clone(), intruder)
            };
            if family.is_empty() {
                return; // his last tab closed: the handoff ends below
            }
            if !intruder {
                // Visible isn't enough: another window can be visible beside his and hold the keyboard.
                // (tab, visible, has the keyboard) per tab. One that doesn't answer (busy) counts as
                // showing without the keyboard, so neither his nor another's hang moves the screen.
                let states = async |tabs: Vec<String>| {
                    let expr = "[document.visibilityState === 'visible', document.hasFocus()]";
                    let checks = tabs.iter().map(|t| c.eval(t, expr, Duration::from_millis(300)));
                    let got = futures_util::future::join_all(checks).await;
                    tabs.into_iter().zip(got).map(|(t, r)| match r {
                        Ok(v) => (t, v[0] == true, v[1] == true),
                        Err(_) => (t, true, false),
                    })
                    .collect::<Vec<_>>()
                };
                let his = states(family.clone()).await;
                match his.iter().find(|(_, visible, focus)| *visible && *focus) {
                    Some((t, ..)) => {
                        let (x, w) = (crate::browser::x_focus(display).await, window(t).await);
                        let x = x.map(|(_, owner)| owner);
                        let mut guard = f.lock().unwrap();
                        let f = &mut *guard;
                        f.last = t.clone();
                        f.dialog = None;
                        // A Chrome window keeps its X window for life: the first one learned stays,
                        // replacing any guess.
                        if let (Some(x), Some(w)) = (x, w) {
                            if f.seen == Some((x, w)) && !f.his_x.iter().any(|(k, v)| *v == w && !f.guessed.contains(k)) {
                                f.his_x.retain(|_, v| *v != w);
                                f.his_x.insert(x, w);
                                f.guessed.remove(&x);
                            }
                            f.seen = Some((x, w));
                        }
                    }
                    // No page of his has the keyboard: another tab took it, or he is in Chrome's own
                    // UI (the address bar, a menu), where no page has it. Only the first is a takeover.
                    None => {
                        // (tab, window) of his showing: a window shows only its selected tab.
                        let mut shown = vec![];
                        for (t, visible, _) in &his {
                            if *visible {
                                shown.push((t.clone(), window(t).await));
                            }
                        }
                        // The window holding the keyboard: one of his, or a new one with a tab of his
                        // (ctrl+N), else another agent's (its dialog). Unknown if X can't tell.
                        let here = match crate::browser::x_focus(display).await {
                            Some((top, x)) => {
                                let mut f = f.lock().unwrap();
                                // Forgotten only once he is back in one of his windows: another
                                // agent's window taking the keyboard must not erase it before the snap-back.
                                if f.his_x.contains_key(&x) {
                                    f.dialog = (top != x).then_some(top);
                                }
                                let new = shown
                                    .iter()
                                    // Until one window of his is known (a start tab whose page never had
                                    // focus: a passkey or auth prompt), the tab he starts on may claim one
                                    // too (`bring_front` raised it last); never its covered opener.
                                    .filter(|(t, _)| (f.his_x.is_empty() && *t == f.last) || !f.start.contains(t))
                                    .filter_map(|(_, w)| *w)
                                    .find(|w| !f.his_x.values().any(|v| v == w));
                                match (f.his_x.get(&x).copied(), new) {
                                    (Some(w), _) => Some(Some(w)),
                                    (None, Some(w)) => {
                                        f.his_x.insert(x, w);
                                        f.guessed.insert(x);
                                        Some(Some(w))
                                    }
                                    (None, None) => Some(None),
                                }
                            }
                            None => None,
                        };
                        // He may have switched tabs or windows on the way (ctrl+Tab or a click, then
                        // the address bar): his tab is the one showing in the window he is in.
                        let in_window = match here {
                            Some(w) => w,
                            None => {
                                let last = f.lock().unwrap().last.clone();
                                window(&last).await
                            }
                        };
                        if let Some((t, _)) = shown.iter().find(|(_, w)| w.is_some() && *w == in_window) {
                            f.lock().unwrap().last = t.clone();
                        }
                        // A takeover shows as another tab holding the keyboard or, when that tab's
                        // dialog holds it (no page has it, as with his address bar), as another
                        // window holding the keyboard or none of his tabs showing.
                        let others = pages.iter().filter_map(|p| p["targetId"].as_str()).filter(|t| !family.iter().any(|f| f == t));
                        intruder = here == Some(None) || shown.is_empty() || states(others.map(String::from).collect()).await.iter().any(|(_, _, focus)| *focus);
                    }
                }
            }
            if intruder && on(&a) {
                let (back, dialog) = {
                    let f = f.lock().unwrap();
                    (f.back(), f.dialog)
                };
                let _ = c.call("Target.activateTarget", json!({ "targetId": back }), None).await;
                if let Some(d) = dialog {
                    crate::browser::x_raise(display, d).await;
                }
            }
        }
    };
    let still_pending = async {
        while on(&active) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::select! {
        _ = on_events => {}
        _ = still_pending => return,
        _ = sweep => {
            // Every tab of his is gone: nothing left for Nand to do, and the screen shows others' tabs.
            if let Some(s) = existing(&app, &profile) {
                let mut g = s.lock().await;
                if let Some(live) = g.as_mut() {
                    if let Some(h) = live.handoff.as_mut().filter(|h| h.id == id && state_name(h) == "pending") {
                        h.end(HandoffState::Cancelled);
                        app.tokens.lock().unwrap().remove(&h.token);
                        live.browser.stop_vnc();
                    }
                }
            }
        }
    }
}

/// The tab showing `url`: an exact match, else the only tab whose URL contains it. Ambiguity is an
/// error, so a handoff never brings another agent's tab to the front.
fn find_tab(pages: &[Value], url: &str) -> Result<String> {
    let exact: Vec<&Value> = pages.iter().filter(|p| p["url"] == url).collect();
    let hits = if exact.is_empty() { pages.iter().filter(|p| p["url"].as_str().is_some_and(|u| u.contains(url))).collect() } else { exact };
    match hits.as_slice() {
        [one] => Ok(one["targetId"].as_str().context("tab without id")?.to_string()),
        [] => bail!("no tab with URL {url} (see `bx check`)"),
        _ => bail!("{} tabs show {url}; use `bx handoff -s <session>` to name your own tab", hits.len()),
    }
}

/// Cancels the agent's own pending handoff (by id) without starting a browser.
async fn cancel(app: &App, r: &Req) -> Result<Value> {
    valid(&r.profile)?;
    let id = r.id.as_deref().context("--cancel needs --id (the id `bx handoff` printed), so it never ends another agent's handoff")?;
    let none = json!({ "profile": r.profile, "handoff": "none" });
    let Some(s) = existing(app, &r.profile) else { return Ok(none) };
    let mut g = s.lock().await;
    let Some(live) = g.as_mut() else { return Ok(none) };
    let Some(h) = live.handoff.as_mut().filter(|h| state_name(h) == "pending" && h.id == id) else {
        return Ok(none);
    };
    h.end(HandoffState::Cancelled);
    app.tokens.lock().unwrap().remove(&h.token);
    live.browser.stop_vnc();
    Ok(json!({ "profile": r.profile, "handoff": "cancelled" }))
}

/// Waits up to `timeout` s (default 100, so it fits an agent's tool-call limit) for the handoff
/// to end: done, expired, cancelled, or none (no handoff, e.g. after a service restart).
async fn wait(State(app): State<App>, Json(r): Json<Req>) -> Response {
    if let Err(e) = valid(&r.profile) {
        return reply(Err(e));
    }
    let until = Instant::now() + Duration::from_secs(if r.timeout == 0 { 100 } else { r.timeout.min(540) });
    // The final tab scan fits inside the timeout, so an agent's tool call never overruns.
    let scan = Duration::from_secs(10).min((until - Instant::now()) / 4);
    loop {
        let (state, target) = {
            let s = existing(&app, &r.profile);
            let mut g = match &s {
                // A launch or close can hold the lock for a while; the timeout still holds.
                Some(s) => match tokio::time::timeout_at(until.into(), s.lock()).await {
                    Ok(g) => Some(g),
                    Err(_) => return reply(Ok(json!({ "profile": r.profile, "handoff": "pending" }))),
                },
                None => None,
            };
            let current = g.as_mut().and_then(|g| g.as_mut()).and_then(|live| {
                live.touched = Instant::now();
                live.handoff.as_ref().filter(|h| r.id.as_ref().is_none_or(|id| *id == h.id)).map(|h| (state_name(h), h.target.clone()))
            });
            current
                .or_else(|| r.id.as_ref().and_then(|id| app.ended.lock().unwrap().get(id).map(|s| (*s, None))))
                .unwrap_or(("none", None))
        };
        if state != "pending" || Instant::now() + scan >= until {
            // Only the handoff's own tab: the agent needs its state, not other agents' URLs.
            let tab = match target {
                // The whole scan, lock included, ends by the deadline (the scan task detaches cleanly).
                Some(t) => tokio::time::timeout_at(until.into(), tabs(&app, &r.profile, Instant::now() + scan, Some(t)))
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .and_then(|v| v.get(0).cloned()),
                None => None,
            };
            return reply(Ok(json!({ "profile": r.profile, "handoff": state, "tab": tab })));
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// `n` random bytes as hex.
fn hex(n: usize) -> String {
    let mut b = vec![0u8; n];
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
        return denied("Not allowed: this tailnet login isn't the one set in BX_LIVE_USER on the server.");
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
            h.end(HandoffState::Done);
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
    let (vnc, deadline, watched) = {
        let mut g = s.lock().await;
        let Some(live) = g.as_mut() else { return StatusCode::NOT_FOUND.into_response() };
        let Some(h) = live.handoff.as_ref().filter(|h| h.token == token && state_name(h) == "pending") else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let deadline = h.created + handoff_ttl();
        let sock = match live.browser.vnc_socket(&app.run_dir).await {
            Ok(p) => p,
            Err(e) => return reply(Err(e)),
        };
        match tokio::net::UnixStream::connect(&sock).await {
            Ok(v) => (v, deadline, live.browser.relay.watched.clone()),
            Err(e) => return reply(Err(e.into())),
        }
    };
    // Ends when x11vnc stops (Done, cancel, a new handoff) or the handoff's TTL runs out.
    ws.protocols(["binary"]).on_upgrade(move |socket| pump(socket, vnc, deadline, watched))
}

/// websockify: WebSocket binary frames <-> the VNC byte stream, until `deadline`. While it runs,
/// the relay holds back agents' clicks (`watched`).
async fn pump(ws: WebSocket, vnc: tokio::net::UnixStream, deadline: Instant, watched: Arc<std::sync::atomic::AtomicUsize>) {
    use futures_util::{SinkExt, StreamExt};
    struct Watching(Arc<std::sync::atomic::AtomicUsize>);
    impl Drop for Watching {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }
    watched.fetch_add(1, Ordering::SeqCst);
    let _watching = Watching(watched);
    let (mut tx, mut rx) = ws.split();
    let (mut vr, mut vw) = vnc.into_split();
    // A viewer that goes silent (a laptop asleep, a dropped network) would hold agents' clicks back
    // until the deadline: pings every 20 s, and 60 s without a message (a pong counts) ends it.
    let up = async {
        while let Ok(Some(Ok(m))) = tokio::time::timeout(Duration::from_secs(60), rx.next()).await {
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
        let mut ping = tokio::time::interval(Duration::from_secs(20));
        loop {
            let m = tokio::select! {
                r = vr.read(&mut buf) => match r {
                    Ok(n) if n > 0 => Message::Binary(buf[..n].to_vec().into()),
                    _ => break,
                },
                _ = ping.tick() => Message::Ping(Default::default()),
            };
            if tx.send(m).await.is_err() {
                break;
            }
        }
    };
    tokio::select! { _ = up => {}, _ = down => {}, _ = tokio::time::sleep_until(deadline.into()) => {} }
}
