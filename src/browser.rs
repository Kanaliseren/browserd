//! One browser: its own Xvfb display, a headful Google Chrome on a persistent profile, and
//! (during a handoff) an x11vnc on that display.
//!
//! The launch is what decides whether bot checks pass (bench/RESULTS.md): headful, no
//! automation flags, and a timezone that matches the exit IP. Agents may then drive it with
//! any CDP client.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

use crate::cdp::Cdp;

pub const SCREEN: (u32, u32) = (1920, 1080);

pub fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/share/browserd")
}

fn chrome_path() -> String {
    std::env::var("BX_CHROME").unwrap_or_else(|_| {
        let local = PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/opt/google-chrome/opt/google/chrome/chrome");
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
        // restarts too.
        let prefs = dir.join("Default/Preferences");
        if !prefs.exists() {
            std::fs::write(&prefs, r#"{"session":{"restore_on_startup":1}}"#)?;
        }
        let display = free_display()?;
        let xvfb = Command::new("Xvfb")
            .args([format!(":{display}"), "-screen".into(), "0".into(), format!("{}x{}x24", SCREEN.0, SCREEN.1)])
            .args(["-nolisten", "tcp", "-dpi", "96"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .context("Xvfb did not start")?;
        let socket = PathBuf::from(format!("/tmp/.X11-unix/X{display}"));
        wait_for(|| socket.exists(), "Xvfb socket").await?;

        let port = free_port()?;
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
            ])
            .env_clear()
            .envs(["HOME", "PATH", "LANG", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"].into_iter().filter_map(|k| std::env::var(k).ok().map(|v| (k, v))))
            .env("DISPLAY", format!(":{display}"))
            .env("TZ", timezone())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .context("Chrome did not start (set BX_CHROME to its path)")?;

        let mut lines = BufReader::new(chrome.stderr.take().context("no stderr")?).lines();
        let ws_url = tokio::time::timeout(Duration::from_secs(30), async {
            while let Some(line) = lines.next_line().await? {
                if let Some(url) = line.strip_prefix("DevTools listening on ") {
                    return Ok(url.to_string());
                }
            }
            bail!("Chrome exited before DevTools came up (profile in use by another Chrome?)")
        })
        .await
        .context("Chrome's DevTools did not come up in 30 s")??;
        tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
        let cdp = Cdp::connect(&ws_url).await?;
        Ok(Browser { profile: profile.into(), display, port, cdp, xvfb, chrome, vnc: None })
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.chrome.try_wait(), Ok(None)) && matches!(self.xvfb.try_wait(), Ok(None))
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
            // No TCP port: the only way in is the socket in our 0700 run dir.
            .args(["-rfbport", "0", "-forever", "-shared", "-nopw", "-quiet", "-noxdamage", "-nossl"])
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
        self.vnc = None; // kill_on_drop
    }

    /// Closes Chrome gracefully so the profile (cookies, sessions) is flushed to disk.
    pub async fn close(mut self) {
        let _ = self.cdp.call("Browser.close", serde_json::json!({}), None).await;
        let _ = tokio::time::timeout(Duration::from_secs(10), self.chrome.wait()).await;
        let _ = self.chrome.kill().await;
        let _ = self.xvfb.kill().await;
    }
}

/// What a page shows: "challenge" (a human/bot check), "blocked", or "ok".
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

fn free_display() -> Result<u32> {
    (100..300)
        .find(|n| !Path::new(&format!("/tmp/.X11-unix/X{n}")).exists() && !Path::new(&format!("/tmp/.X{n}-lock")).exists())
        .context("no free X display")
}

fn free_port() -> Result<u16> {
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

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
