//! bx: persistent, signed-in browsers on riz-server for any agent, with a live view
//! for the human checks only Nand can do. See README.md and skill/browser/SKILL.md.

mod bench;
mod browser;
mod cdp;
mod daemon;
mod secrets;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Parser)]
#[command(name = "bx", about = "Signed-in browsers for agents. Drive them with `agent-browser --cdp $(bx port)`.")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the service (systemd does this: `systemctl --user status browserd`).
    Serve,
    /// Start the profile's browser if needed; print its CDP endpoint as JSON.
    Start(P),
    /// Start if needed and print only the CDP port (for `agent-browser --cdp $(bx port)`).
    Port(P),
    /// Each tab's URL, title and state: ok, challenge (human check) or blocked.
    Check(P),
    /// Open a live-view link for Nand (login, 2FA, human check). Prints the URL.
    Handoff {
        #[command(flatten)]
        p: P,
        /// What Nand should do, shown on the page.
        #[arg(long, default_value = "")]
        reason: String,
    },
    /// Wait until Nand presses Done on the live view (max 540 s per call; call again if pending).
    Wait {
        #[command(flatten)]
        p: P,
        #[arg(long, default_value_t = 540)]
        timeout: u64,
    },
    /// Close the profile's browser (the profile stays on disk).
    Stop(P),
    /// Running browsers and known profiles.
    List,
    /// Run site cases from sites/*.toml (all, or the named ones). Exits 1 if any run fails.
    Bench {
        names: Vec<String>,
        #[arg(long, default_value_t = 3)]
        runs: u32,
    },
    /// Stored logins.
    #[command(subcommand)]
    Secret(SecretCmd),
    /// Current 2FA code for a stored login with a `totp` field.
    Totp { name: String },
}

#[derive(clap::Args)]
struct P {
    /// Profile (one signed-in identity). Use `default` unless you need a second account.
    #[arg(short, long, default_value = "default")]
    profile: String,
}

#[derive(Subcommand)]
enum SecretCmd {
    /// Store one field (username, password, totp, …) from a file, e.g. a request_secret file.
    Set { name: String, field: String, #[arg(long)] file: String },
    /// Print one field.
    Get { name: String, field: String },
    /// Names and field names (no values).
    List,
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        println!("{}", json!({ "error": format!("{e:#}") }));
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let out = match Cli::parse().cmd {
        Cmd::Serve => return daemon::serve().await,
        Cmd::Start(p) => call("POST", "/start", json!({ "profile": p.profile })).await?,
        Cmd::Port(p) => {
            let v = call("POST", "/start", json!({ "profile": p.profile })).await?;
            println!("{}", v["port"]);
            return Ok(());
        }
        Cmd::Check(p) => call("POST", "/check", json!({ "profile": p.profile })).await?,
        Cmd::Handoff { p, reason } => call("POST", "/handoff", json!({ "profile": p.profile, "reason": reason })).await?,
        Cmd::Wait { p, timeout } => call("POST", "/wait", json!({ "profile": p.profile, "timeout": timeout })).await?,
        Cmd::Stop(p) => call("POST", "/stop", json!({ "profile": p.profile })).await?,
        Cmd::List => call("GET", "/list", json!({})).await?,
        Cmd::Bench { names, runs } => {
            let ok = bench::run(names, runs).await?;
            std::process::exit(if ok { 0 } else { 1 });
        }
        Cmd::Secret(SecretCmd::Set { name, field, file }) => {
            secrets::set(&name, &field, &file)?;
            json!({ "stored": format!("{name}.{field}") })
        }
        Cmd::Secret(SecretCmd::Get { name, field }) => {
            println!("{}", secrets::get(&name, &field)?);
            return Ok(());
        }
        Cmd::Secret(SecretCmd::List) => json!(secrets::list()?),
        Cmd::Totp { name } => {
            println!("{}", secrets::totp(&name)?);
            return Ok(());
        }
    };
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}

/// One HTTP/1.1 request to the service's unix socket.
async fn call(method: &str, path: &str, body: Value) -> Result<Value> {
    let sock = daemon::socket_path();
    let mut s = tokio::net::UnixStream::connect(&sock)
        .await
        .with_context(|| format!("service not running at {} (systemctl --user start browserd)", sock.display()))?;
    let body = body.to_string();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: bx\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await?;
    let mut raw = vec![];
    s.read_to_end(&mut raw).await?;
    let text = String::from_utf8_lossy(&raw);
    let (head, rest) = text.split_once("\r\n\r\n").context("bad response")?;
    let body = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") { dechunk(rest) } else { rest.to_string() };
    let v: Value = serde_json::from_str(&body).with_context(|| format!("bad response body: {body}"))?;
    if let Some(e) = v.get("error") {
        bail!("{}", e.as_str().unwrap_or_default());
    }
    Ok(v)
}

fn dechunk(mut s: &str) -> String {
    let mut out = String::new();
    while let Some((size, rest)) = s.split_once("\r\n") {
        let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
        if n == 0 || rest.len() < n {
            break;
        }
        out.push_str(&rest[..n]);
        s = rest[n..].trim_start_matches("\r\n");
    }
    out
}
