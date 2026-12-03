//! One browser: its own Xvfb display, a headful Google Chrome on a persistent profile, and
//! (during a handoff) an x11vnc on that display.
//!
//! The launch is what decides whether bot checks pass (bench/RESULTS.md): headful, no
//! automation flags, and a timezone that matches the exit IP. Agents may then drive it with
//! any CDP client.

use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::json;
use tokio::process::{Child, Command};

use crate::cdp::Cdp;

pub const SCREEN: (u32, u32) = (1920, 1080);

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

pub fn data_dir() -> PathBuf {
    home().join(".local/share/browserd")
}

fn chrome_path() -> String {
    std::env::var("BX_CHROME").unwrap_or_else(|_| {
        let local = home().join(".local/opt/google-chrome/opt/google/chrome/chrome");
        if local.exists() { local.to_string_lossy().into() } else { "google-chrome".into() }
    })
}

/// The timezone Chrome runs in. Must match where the exit IP is (riz-server: home, NL).
pub fn timezone() -> String {
    std::env::var("BX_TZ").unwrap_or_else(|_| "Europe/Amsterdam".into())
}

pub struct Browser {
    pub profile: String,
    pub display: u32,
    pub port: u16,
    pub ws_url: String,
    pub cdp: Arc<Cdp>,
    xvfb: Child,
    chrome: Child,
    vnc: Option<(Child, PathBuf)>,
}

impl Browser {
    /// Starts Xvfb and Chrome on `dir` (created if missing).
    pub async fn launch(profile: &str, dir: &Path) -> Result<Browser> {
        std::fs::create_dir_all(dir.join("Default"))?;
        set_mode(dir, 0o700);
        // New profile: "continue where you left off", so session-only login cookies survive
        // restarts too. (The restored tabs themselves are closed below.)
        let prefs = dir.join("Default/Preferences");
        if !prefs.exists() {
            std::fs::write(&prefs, r#"{"session":{"restore_on_startup":1}}"#)?;
        }
        let (mut xvfb, display) = start_xvfb().await?;
        match start_chrome(profile, dir, display).await {
            Ok((chrome, port, ws_url, cdp)) => {
                let b = Browser { profile: profile.into(), display, port, ws_url, cdp, xvfb, chrome, vnc: None };
                b.close_restored_tabs().await;
                Ok(b)
            }
            Err(e) => {
                terminate(&mut xvfb).await;
                Err(e)
            }
        }
    }

    /// Like `alive`, without reaping: whether Chrome's pid still exists.
    pub fn alive_now(&self) -> bool {
        self.chrome.id().is_some_and(|pid| unsafe { libc::kill(pid as i32, 0) } == 0)
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.chrome.try_wait(), Ok(None)) && matches!(self.xvfb.try_wait(), Ok(None))
    }

    /// Tabs left by earlier sessions would reload under Nand's cookies and pile up: once session
    /// restore settles, keep only one blank tab.
    async fn close_restored_tabs(&self) {
        let blank = |p: &serde_json::Value| matches!(p["url"].as_str(), Some("about:blank" | "chrome://newtab/" | "chrome://new-tab-page/"));
        let mut pages = vec![];
        for _ in 0..10 {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let now = self.cdp.pages().await.unwrap_or_default();
            let settled = now.len() == pages.len();
            pages = now;
            if settled {
                break;
            }
        }
        if pages.len() == 1 && blank(&pages[0]) {
            return;
        }
        let created = self.cdp.call("Target.createTarget", json!({ "url": "about:blank" }), None).await;
        if created.is_err() {
            return; // never close the last tab: Chrome would exit
        }
        for p in pages {
            let _ = self.cdp.call("Target.closeTarget", json!({ "targetId": p["targetId"] }), None).await;
        }
    }

    /// Unix socket of an x11vnc on this display, started on first use.
    pub async fn vnc_socket(&mut self, run_dir: &Path) -> Result<PathBuf> {
        if let Some((child, sock)) = &mut self.vnc {
            if matches!(child.try_wait(), Ok(None)) {
                return Ok(sock.clone());
            }
        }
        let sock = run_dir.join(format!("vnc-{}.sock", self.profile));
        let _ = std::fs::remove_file(&sock);
        let child = Command::new("x11vnc")
            .args(["-display", &format!(":{}", self.display), "-unixsock"])
            .arg(&sock)
            // No TCP port (IPv4: -rfbport 0, IPv6: -rfbportv6 -1): the only way in is the socket in
            // our 0700 run dir. Otherwise x11vnc 0.9.17 listens on [::]:5900 with no password
            // (-no6 and -noipv6 don't stop it).
            .args(["-rfbport", "0", "-rfbportv6", "-1", "-forever", "-shared", "-nopw", "-quiet", "-noxdamage", "-nossl"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .context("x11vnc did not start")?;
        wait_for(|| sock.exists(), "x11vnc socket").await?;
        self.vnc = Some((child, sock.clone()));
        Ok(sock)
    }

    pub fn stop_vnc(&mut self) {
        if let Some((_, sock)) = self.vnc.take() {
            let _ = std::fs::remove_file(sock); // the child is killed on drop
        }
    }

    /// Closes Chrome gracefully so the profile (cookies, sessions) is flushed, then Xvfb.
    /// Bounded to ~20 s so a service stop fits systemd's deadline.
    pub async fn close(mut self) {
        self.stop_vnc();
        let _ = tokio::time::timeout(Duration::from_secs(5), self.cdp.call("Browser.close", json!({}), None)).await;
        if tokio::time::timeout(Duration::from_secs(12), self.chrome.wait()).await.is_err() {
            terminate(&mut self.chrome).await;
        }
        terminate(&mut self.xvfb).await;
    }
}

/// Xvfb on a display it picks itself (`-displayfd`), so concurrent launches never collide.
async fn start_xvfb() -> Result<(Child, u32)> {
    let (mut reader, writer) = std::io::pipe()?;
    let wfd = writer.as_raw_fd();
    let mut cmd = Command::new("Xvfb");
    cmd.args(["-displayfd", "3", "-screen", "0", &format!("{}x{}x24", SCREEN.0, SCREEN.1), "-nolisten", "tcp", "-dpi", "96"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    // SAFETY: dup2 is async-signal-safe; it puts the pipe's write end at fd 3 for Xvfb.
    unsafe {
        cmd.pre_exec(move || {
            // dup2 onto itself keeps CLOEXEC, so clear it explicitly in that case.
            let ok = if wfd == 3 { libc::fcntl(3, libc::F_SETFD, 0) } else { libc::dup2(wfd, 3) };
            if ok < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
        });
    }
    let mut child = cmd.spawn().context("Xvfb did not start")?;
    drop(writer);
    let display = tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let mut s = String::new();
        let mut byte = [0u8; 1];
        while reader.read(&mut byte).map(|n| n == 1).unwrap_or(false) && byte[0] != b'\n' {
            s.push(byte[0] as char);
        }
        s.trim().parse::<u32>()
    });
    match tokio::time::timeout(Duration::from_secs(10), display).await {
        Ok(Ok(Ok(n))) => Ok((child, n)),
        _ => {
            terminate(&mut child).await;
            bail!("Xvfb did not report a display")
        }
    }
}

async fn start_chrome(profile: &str, dir: &Path, display: u32) -> Result<(Child, u16, String, Arc<Cdp>)> {
    let port = profile_port(dir)?;
    let logs = data_dir().join("logs");
    std::fs::create_dir_all(&logs)?;
    let log_path = logs.join(format!("{profile}.log"));
    // Appended, so the previous run's crash reason survives a relaunch.
    let log = std::fs::OpenOptions::new().create(true).append(true).open(&log_path)?;
    let start = log.metadata()?.len();
    let mut chrome = Command::new(chrome_path())
        .args([
            format!("--user-data-dir={}", dir.display()),
            format!("--remote-debugging-port={port}"),
            format!("--window-size={},{}", SCREEN.0, SCREEN.1),
        ])
        .args([
            "--window-position=0,0",
            "--no-first-run",
            "--no-default-browser-check",
            // navigator.webdriver stays false. Never add --enable-automation.
            "--disable-blink-features=AutomationControlled",
            // No keyring on a headless server; without this Chrome waits on one.
            "--password-store=basic",
            "--hide-crash-restore-bubble",
            // Agents share one window: background tabs must keep running (timers, checks).
            "--disable-renderer-backgrounding",
            "--disable-background-timer-throttling",
            "--disable-backgrounding-occluded-windows",
            // WebGL in software; without a GPU, Chrome would otherwise expose none.
            "--enable-unsafe-swiftshader",
        ])
        .env_clear()
        .envs(["HOME", "PATH", "LANG", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"].into_iter().filter_map(|k| std::env::var(k).ok().map(|v| (k, v))))
        .env("DISPLAY", format!(":{display}"))
        .env("TZ", timezone())
        .stdout(Stdio::null())
        .stderr(log)
        .kill_on_drop(true)
        .spawn()
        .context("Chrome did not start (set BX_CHROME to its path)")?;

    // The child announces its own DevTools address; reading it (not probing the port) means we
    // never attach to some other process that grabbed the port first.
    let mut ws = None;
    for _ in 0..300 {
        if let Ok(Some(status)) = chrome.try_wait() {
            bail!("Chrome exited ({status}) before DevTools came up; see {}", log_path.display());
        }
        let new = std::fs::read(&log_path).ok().map(|b| String::from_utf8_lossy(&b[(start as usize).min(b.len())..]).into_owned()).unwrap_or_default();
        if let Some(url) = new.lines().find_map(|l| l.strip_prefix("DevTools listening on ")) {
            ws = Some(url.trim().to_string());
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let Some(ws_url) = ws else {
        terminate(&mut chrome).await;
        bail!("Chrome's DevTools did not come up in 30 s (port {port} taken?); see {}", log_path.display());
    };
    let cdp = match Cdp::connect(&ws_url).await {
        Ok(c) => c,
        Err(e) => {
            terminate(&mut chrome).await;
            return Err(e);
        }
    };
    Ok((chrome, port, ws_url, cdp))
}

/// The profile keeps its CDP port across launches, so an agent's `bx port` stays valid after a
/// restart or idle close. A new one is picked only if the saved one is taken.
fn profile_port(dir: &Path) -> Result<u16> {
    let file = dir.join("bx-port");
    if let Some(p) = std::fs::read_to_string(&file).ok().and_then(|s| s.trim().parse::<u16>().ok()) {
        if std::net::TcpListener::bind(("127.0.0.1", p)).is_ok() {
            return Ok(p);
        }
    }
    let p = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    std::fs::write(&file, p.to_string())?;
    Ok(p)
}

/// SIGTERM, then SIGKILL after 3 s. Xvfb removes its lock and socket on SIGTERM.
async fn terminate(child: &mut Child) {
    if let Some(pid) = child.id() {
        // SAFETY: plain kill(2) on our own child's pid.
        unsafe { libc::kill(pid as i32, libc::SIGTERM) };
        if tokio::time::timeout(Duration::from_secs(3), child.wait()).await.is_ok() {
            return;
        }
    }
    let _ = child.kill().await;
}

/// What a page shows: "challenge" (a human/bot check), "blocked", or "ok". Text-based, so a page
/// that merely mentions these phrases also reads as a challenge: confirm with a snapshot.
pub const DETECT: &str = r#"(() => {
  const t = document.title || '', b = (document.body && document.body.innerText) || '';
  if (/just a moment|even geduld|attention required|een moment/i.test(t) ||
      /verify you are human|controleer of u een mens|performing security verification|beveiligingsverificatie|i'm not a robot|ik ben geen robot|press (and|&) hold/i.test(b) ||
      [...document.querySelectorAll('iframe[src*="challenges.cloudflare.com"], iframe[src*="recaptcha"], iframe[src*="hcaptcha"], #px-captcha, iframe[src*="captcha-delivery"]')]
        .some(f => !/size=invisible/.test(f.src || '') && f.getBoundingClientRect().width > 60 && f.getBoundingClientRect().height > 40))
    return 'challenge';
  if (/access denied|403 forbidden|you have been blocked|unusual traffic|ongebruikelijk verkeer/i.test(t + ' ' + b.slice(0, 1000))) return 'blocked';
  return 'ok';
})()"#;

async fn wait_for(ready: impl Fn() -> bool, what: &str) -> Result<()> {
    for _ in 0..100 {
        if ready() {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    bail!("{what} did not appear in 10 s")
}

pub fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
}
