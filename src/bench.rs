//! `bx bench`: every site case in `sites/` through the same launch path the service uses.
//! A fresh profile per run unless the case names one (signed-in checks).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::json;

use crate::browser::{Browser, DETECT, data_dir};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    url: String,
    /// Regex (case-insensitive) that the page's visible text must match.
    pass: Option<String>,
    /// Or a JS expression that must be truthy.
    pass_js: Option<String>,
    /// Run on this persistent profile instead of a fresh one (to check a sign-in still holds).
    profile: Option<String>,
    #[serde(default)]
    note: String,
}

pub fn sites_dir() -> PathBuf {
    std::env::var("BX_SITES").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/sites")))
}

pub async fn run(names: Vec<String>, runs: u32) -> Result<bool> {
    let dir = sites_dir();
    let mut cases: Vec<(String, Case)> = vec![];
    for entry in std::fs::read_dir(&dir).with_context(|| format!("no sites dir {}", dir.display()))? {
        let path = entry?.path();
        let Some(name) = path.file_stem().map(|s| s.to_string_lossy().to_string()) else { continue };
        if path.extension().is_none_or(|e| e != "toml") || (!names.is_empty() && !names.contains(&name)) {
            continue;
        }
        let case: Case = toml::from_str(&std::fs::read_to_string(&path)?).with_context(|| format!("{}", path.display()))?;
        cases.push((name, case));
    }
    cases.sort_by(|a, b| a.0.cmp(&b.0));
    anyhow::ensure!(!cases.is_empty(), "no matching cases in {}", dir.display());

    let results = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/bench/results/bx.jsonl"));
    let mut all_pass = true;
    println!("{:<22} {:<8} {}", "case", "result", "runs (state, seconds)");
    for (name, case) in &cases {
        let mut cells = vec![];
        let mut passed = 0;
        for _ in 0..runs {
            let (state, secs, chrome) = match one(case).await {
                Ok(r) => r,
                Err(e) => (format!("error: {e:#}"), 0.0, String::new()),
            };
            passed += (state == "pass") as u32;
            cells.push(format!("{state} {secs:.1}"));
            let row = json!({ "case": name, "state": state, "secs": secs, "chrome": chrome,
                              "fresh": case.profile.is_none(), "tz": crate::browser::timezone(),
                              "ts": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs() });
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&results)?;
            writeln!(f, "{row}")?;
        }
        all_pass &= passed == runs;
        let note = if case.note.is_empty() { String::new() } else { format!("  ({})", case.note) };
        println!("{:<22} {:<8} {}{note}", name, format!("{passed}/{runs}"), cells.join(", "));
    }
    Ok(all_pass)
}

async fn one(case: &Case) -> Result<(String, f64, String)> {
    let (dir, temp) = match &case.profile {
        Some(p) => (data_dir().join("profiles").join(p), false),
        None => (std::env::temp_dir().join(format!("bx-bench-{}", std::process::id())), true),
    };
    if temp {
        let _ = std::fs::remove_dir_all(&dir);
    }
    let browser = Browser::launch("bench", &dir).await?;
    let result = drive(&browser, case).await;
    browser.close().await;
    if temp {
        let _ = std::fs::remove_dir_all(&dir);
    }
    result
}

async fn drive(browser: &Browser, case: &Case) -> Result<(String, f64, String)> {
    let cdp = &browser.cdp;
    let chrome = cdp.call("Browser.getVersion", json!({}), None).await?["product"].as_str().unwrap_or_default().to_string();
    let page = cdp.pages().await?.into_iter().next().context("no tab")?;
    let id = page["targetId"].as_str().unwrap_or_default().to_string();
    let a = cdp.call("Target.attachToTarget", json!({ "targetId": id, "flatten": true }), None).await?;
    let session = a["sessionId"].as_str().context("no session")?.to_string();
    let t0 = Instant::now();
    cdp.call("Page.navigate", json!({ "url": case.url }), Some(&session)).await?;
    let _ = cdp.call("Target.detachFromTarget", json!({ "sessionId": session }), None).await;

    let pass = match (&case.pass, &case.pass_js) {
        (_, Some(js)) => js.clone(),
        (Some(re), None) => format!("new RegExp({}, 'i').test(document.body ? document.body.innerText : '')", serde_json::to_string(re)?),
        (None, None) => "true".into(),
    };
    let probe = format!("(() => {{ const s = {DETECT}; if (s !== 'ok') return s; try {{ return ({pass}) ? 'pass' : 'wait'; }} catch (e) {{ return 'wait'; }} }})()");
    let mut state = "wait".to_string();
    while t0.elapsed() < Duration::from_secs(45) {
        tokio::time::sleep(Duration::from_secs(1)).await;
        state = cdp.eval(&id, &probe).await.ok().and_then(|v| v.as_str().map(String::from)).unwrap_or("wait".into());
        if state == "pass" {
            break;
        }
    }
    Ok((state, t0.elapsed().as_secs_f64(), chrome))
}
