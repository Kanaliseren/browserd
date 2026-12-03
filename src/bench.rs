//! `bx bench`: every site case in `sites/` through the same launch path the service uses.
//! Fresh cases launch their own browser on a throwaway profile; signed-in cases (`profile = …`)
//! run in a new tab of the service's browser for that profile, never a second Chrome on it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::browser::{Browser, DETECT, data_dir};
use crate::cdp::Cdp;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    url: String,
    /// Regex (case-insensitive) that the page's visible text must match.
    pass: Option<String>,
    /// Or a JS expression that must be truthy.
    pass_js: Option<String>,
    /// Run on this persistent profile (through the service) to check a sign-in still holds.
    profile: Option<String>,
    /// Run in a background tab (another tab in front), as when agents share a window. Signed-in
    /// cases default to true (they share Nand's window); set false to run in front.
    background: Option<bool>,
    #[serde(default)]
    note: String,
}

pub fn sites_dir() -> PathBuf {
    std::env::var("BX_SITES").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/sites")))
}

pub async fn run(names: Vec<String>, runs: u32, fresh_only: bool) -> Result<bool> {
    anyhow::ensure!(runs >= 1, "--runs must be at least 1");
    let dir = sites_dir();
    let mut cases: Vec<(String, Case)> = vec![];
    for entry in std::fs::read_dir(&dir).with_context(|| format!("no sites dir {}", dir.display()))? {
        let path = entry?.path();
        let Some(name) = path.file_stem().map(|s| s.to_string_lossy().to_string()) else { continue };
        if path.extension().is_none_or(|e| e != "toml") || (!names.is_empty() && !names.contains(&name)) {
            continue;
        }
        let case: Case = toml::from_str(&std::fs::read_to_string(&path)?).with_context(|| format!("{}", path.display()))?;
        anyhow::ensure!(case.pass.is_some() || case.pass_js.is_some(), "{}: needs `pass` or `pass_js`", path.display());
        if fresh_only && case.profile.is_some() {
            continue;
        }
        cases.push((name, case));
    }
    cases.sort_by(|a, b| a.0.cmp(&b.0));
    anyhow::ensure!(!cases.is_empty(), "no matching cases in {}", dir.display());

    // Results stay out of the repo; copy notable ones into bench/RESULTS.md by hand.
    let results = data_dir().join("bench.jsonl");
    std::fs::create_dir_all(data_dir())?;
    let mut all_pass = true;
    println!("{:<22} {:<8} runs (state, seconds)", "case", "result");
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
    if let Some(profile) = &case.profile {
        let v = crate::call("POST", "/start", json!({ "profile": profile })).await?;
        let cdp = Cdp::connect(v["ws"].as_str().context("no ws")?).await?;
        let t = cdp.call("Target.createTarget", json!({ "url": "about:blank", "background": case.background.unwrap_or(true) }), None).await?;
        let id = t["targetId"].as_str().context("no target")?.to_string();
        let r = drive(&cdp, &id, case).await;
        let _ = cdp.call("Target.closeTarget", json!({ "targetId": id }), None).await;
        return r;
    }
    let dir = std::env::temp_dir().join(format!("bx-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let r = async {
        let browser = Browser::launch("bench", &dir).await?;
        let mut id = browser.cdp.pages().await?.first().and_then(|p| p["targetId"].as_str().map(String::from)).context("no tab")?;
        if case.background.unwrap_or(false) {
            let t = browser.cdp.call("Target.createTarget", json!({ "url": "about:blank", "background": true }), None).await?;
            id = t["targetId"].as_str().context("no target")?.to_string();
        }
        let r = drive(&browser.cdp, &id, case).await;
        browser.close().await;
        r
    }
    .await;
    let _ = std::fs::remove_dir_all(&dir);
    r
}

async fn drive(cdp: &std::sync::Arc<Cdp>, id: &str, case: &Case) -> Result<(String, f64, String)> {
    let chrome = cdp.call("Browser.getVersion", json!({}), None).await?["product"].as_str().unwrap_or_default().to_string();
    let a = cdp.call("Target.attachToTarget", json!({ "targetId": id, "flatten": true }), None).await?;
    let session = a["sessionId"].as_str().context("no session")?.to_string();
    let t0 = Instant::now();
    let nav: Result<Value> = cdp.call("Page.navigate", json!({ "url": case.url }), Some(&session)).await;
    let _ = cdp.call("Target.detachFromTarget", json!({ "sessionId": session }), None).await;
    if let Some(e) = nav?["errorText"].as_str() {
        bail!("navigation failed: {e}");
    }

    let pass = match (&case.pass, &case.pass_js) {
        (_, Some(js)) => js.clone(),
        (Some(re), None) => format!("new RegExp({}, 'i').test(document.body ? document.body.innerText : '')", serde_json::to_string(re)?),
        (None, None) => unreachable!("checked when loading"),
    };
    // The case's own assertion decides; the detector only explains a failure.
    let probe = format!("(() => {{ try {{ if ({pass}) return 'pass'; }} catch (e) {{}} const s = {DETECT}; return s === 'ok' ? 'wait' : s; }})()");
    let mut state = "wait".to_string();
    while t0.elapsed() < Duration::from_secs(45) {
        tokio::time::sleep(Duration::from_secs(1)).await;
        state = cdp.eval(id, &probe, Duration::from_secs(10)).await.ok().and_then(|v| v.as_str().map(String::from)).unwrap_or("wait".into());
        if state == "pass" {
            break;
        }
    }
    Ok((state, t0.elapsed().as_secs_f64(), chrome))
}
