//! `bx run`: replay a recipe, the steps an agent worked out once for a repeat task, then extract
//! typed results. bx never decides anything itself: a step that no longer matches the page fails
//! at that step, and the agent repairs it in the file (Stagehand's self-healing act cache, with the
//! agent as the model). Extraction returns JSON checked against the recipe's JSON Schema.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use base64::Engine;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    /// What the recipe does, so an agent can tell whether it fits a task.
    about: String,
    /// `{{name}}` placeholders in steps and `js`, with their defaults.
    #[serde(default)]
    params: BTreeMap<String, String>,
    #[serde(default, rename = "step")]
    steps: Vec<Step>,
    extract: Option<Extract>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    /// The step's intent: what a repairing agent must make it do again.
    what: String,
    /// agent-browser arguments, as after `bx ab -s <session> --`.
    ab: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Extract {
    /// A JS expression that evaluates to an array of objects, one per item.
    js: String,
    /// JSON Schema every item must match.
    schema: Value,
    /// Field that identifies an item, for dedupe across rounds (else the whole item).
    key: Option<String>,
    /// How to load more items (scroll, next page), repeated until two rounds in a row add none.
    more: Option<More>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct More {
    /// agent-browser commands for one round, e.g. `[["scroll", "down", "20000"], ["wait", "2000"]]`.
    /// A command that fails is skipped for that round.
    ab: Vec<Vec<String>>,
    #[serde(default = "More::default_rounds")]
    rounds: u32,
}

impl More {
    fn default_rounds() -> u32 {
        100
    }
}

pub fn dir() -> PathBuf {
    crate::browser::data_dir().join("recipes")
}

/// A name is a file in `dir()`; anything with a `/` or ending in `.toml` is a path.
fn path_of(name: &str) -> PathBuf {
    if name.contains('/') || name.ends_with(".toml") { PathBuf::from(name) } else { dir().join(format!("{name}.toml")) }
}

/// Saved recipes: name, `about` and params, so an agent can pick one before working a page out.
pub fn list() -> Result<Value> {
    let mut out = vec![];
    if let Ok(entries) = std::fs::read_dir(dir()) {
        for path in entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "toml")) {
            let name = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
            out.push(match load(&path) {
                Ok(r) => json!({ "name": name, "about": r.about, "params": r.params }),
                Err(e) => json!({ "name": name, "error": format!("{e:#}") }),
            });
        }
    }
    out.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(json!({ "dir": dir(), "recipes": out }))
}

fn load(path: &Path) -> Result<Recipe> {
    let text = std::fs::read_to_string(path).with_context(|| format!("no recipe at {}", path.display()))?;
    toml::from_str(&text).with_context(|| format!("{} is not a valid recipe", path.display()))
}

/// Replaces `{{name}}` with the param's value. `{{…}}` that isn't a plain name (JS) stays as it is.
fn fill(s: &str, params: &BTreeMap<String, String>) -> Result<String> {
    let (mut out, mut rest) = (String::new(), s);
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        match after.find("}}").map(|j| (&after[..j], j)) {
            Some((name, j)) if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') => {
                out.push_str(params.get(name).with_context(|| format!("unknown param {{{{{name}}}}}: declare it under `params`"))?);
                rest = &after[j + 2..];
            }
            _ => {
                out.push_str("{{");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    Ok(out)
}

/// Refs (`@e3`) are numbered per snapshot, so they mean nothing on the next run.
fn check_args(args: &[String], at: &str) -> Result<()> {
    anyhow::ensure!(!args.is_empty(), "{at}: `ab` is empty");
    if let Some(r) = args.iter().find(|a| a.len() > 2 && a.starts_with("@e") && a[2..].chars().all(|c| c.is_ascii_digit())) {
        bail!("{at} uses the ref {r}, which changes on every page load: use a CSS selector or `find role|text|label …`");
    }
    crate::refuse_owned(args)
}

pub async fn run(name: &str, profile: &str, session: &str, set: &[String], limit: Option<std::num::NonZeroUsize>) -> Result<Value> {
    let limit = limit.map(std::num::NonZeroUsize::get);
    let path = path_of(name);
    let recipe = load(&path)?;
    let mut params = recipe.params.clone();
    for kv in set {
        let (k, v) = kv.split_once('=').with_context(|| format!("--param {kv}: expected key=value"))?;
        anyhow::ensure!(params.contains_key(k), "--param {k}: the recipe has no such param (it has {:?})", params.keys().collect::<Vec<_>>());
        params.insert(k.into(), v.into());
    }
    // Everything is checked before the browser is touched, so a typo never leaves a half-run page.
    // Checked after filling, so a param's value can't add an option either. Messages show the
    // template, never a filled-in value (a param may be a secret).
    let render = |args: &[String], at: &str| -> Result<(String, Vec<String>)> {
        let filled = args.iter().map(|a| fill(a, &params)).collect::<Result<Vec<_>>>()?;
        check_args(&filled, at)?;
        Ok((args.join(" "), filled))
    };
    let steps = recipe.steps.iter().enumerate().map(|(i, s)| render(&s.ab, &format!("step {}", i + 1))).collect::<Result<Vec<_>>>()?;
    let extract = match &recipe.extract {
        Some(x) => {
            let more = match &x.more {
                Some(m) => Some((m.ab.iter().map(|a| render(a, "extract.more")).collect::<Result<Vec<_>>>()?, m.rounds)),
                None => None,
            };
            let schema = jsonschema::options().should_validate_formats(true).build(&x.schema).map_err(|e| anyhow::anyhow!("extract.schema is not a valid JSON Schema: {e}"))?;
            Some((fill(&x.js, &params)?, schema, more))
        }
        None => None,
    };

    let base = crate::ab_base(profile, session).await?;
    let ab = async |args: &[String]| -> Result<Value> {
        let all = [base.as_slice(), &["--json".into()], args].concat();
        let out = tokio::time::timeout(Duration::from_secs(90), crate::run_ab(&all)).await.context("agent-browser hung for 90 s")?.context("agent-browser did not run")?;
        let v: Value = serde_json::from_slice(&out.stdout).with_context(|| format!("agent-browser gave no JSON: {}", String::from_utf8_lossy(&out.stderr).trim()))?;
        if v["success"] != true {
            bail!("{}", v["error"].as_str().map(String::from).unwrap_or_else(|| v["error"].to_string()));
        }
        Ok(v["data"].clone())
    };
    let repair = |what: &str| {
        format!(
            "Your tab is still on the page: look with `bx ab -p {profile} -s {session} -- snapshot -i`, fix {what} in {} (keep its intent), then run the recipe again.",
            path.display()
        )
    };

    for (i, (step, (template, args))) in recipe.steps.iter().zip(&steps).enumerate() {
        if let Err(e) = ab(args).await {
            bail!("step {} of {} (\"{}\") failed: `{template}`: {e:#}\n{}", i + 1, steps.len(), step.what, repair(&format!("step {}", i + 1)));
        }
    }
    let Some((js, schema, more)) = extract else {
        return Ok(json!({ "recipe": name, "steps": steps.len() }));
    };
    let key = recipe.extract.as_ref().and_then(|x| x.key.clone());
    let eval = ["eval".to_string(), "-b".into(), base64::engine::general_purpose::STANDARD.encode(&js)];
    let (mut items, mut seen) = (Vec::<Value>::new(), HashSet::<String>::new());
    let (mut round, mut idle, mut skipped) = (0, 0, None);
    let stopped = loop {
        let got = ab(&eval).await.map_err(|e| anyhow::anyhow!("extract failed: {e:#}\n{}", repair("extract.js")))?;
        let Value::Array(batch) = got["result"].clone() else {
            bail!("extract.js must evaluate to an array of objects, got {}\n{}", short(&got["result"]), repair("extract.js"));
        };
        let before = items.len();
        for item in batch {
            if limit.is_some_and(|l| items.len() >= l) {
                break;
            }
            // Every read is checked, repeats too: a card that reads differently later is a bug as well.
            anyhow::ensure!(item.is_object(), "extract.js must return objects, got {}\n{}", short(&item), repair("extract.js"));
            let errors: Vec<String> = schema.iter_errors(&item).take(5).map(|e| format!("{}: {e}", e.instance_path())).collect();
            if !errors.is_empty() {
                bail!("an item doesn't match extract.schema:\n  {}\nitem: {}\n{}", errors.join("\n  "), short(&item), repair("extract.js (or the schema, if the data really changed shape)"));
            }
            let id = match &key {
                Some(k) => item.get(k).filter(|v| !v.is_null()).map(Value::to_string).with_context(|| format!("an item has no `{k}` (extract.key): {}\n{}", short(&item), repair("extract.js")))?,
                None => item.to_string(),
            };
            if seen.insert(id) {
                items.push(item);
            }
        }
        if items.is_empty() {
            bail!("extract found no items. If the page really has none for these params, that is the answer; otherwise the page changed.\n{}", repair("extract.js"));
        }
        if limit.is_some_and(|l| items.len() >= l) {
            break "limit".to_string();
        }
        let Some((more_steps, rounds)) = &more else { break "done".into() };
        // Content loads after the scroll or click; two rounds in a row with nothing new is the end.
        idle = if items.len() == before { idle + 1 } else { 0 };
        if idle == 2 {
            break match &skipped {
                Some(e) => format!("no new items (last skipped extract.more step: {e})"),
                None => "no new items".into(),
            };
        }
        if round == *rounds {
            break format!("rounds ({rounds})");
        }
        round += 1;
        // A step that doesn't apply this round (a "Load more" button that only shows now and then,
        // a next-page link gone at the end) is skipped; rounds that add nothing end the loop.
        for (template, args) in more_steps {
            if let Err(e) = ab(args).await {
                skipped = Some(format!("`{template}`: {e:#}"));
            }
        }
    };
    Ok(json!({ "recipe": name, "count": items.len(), "rounds": round, "stopped": stopped, "items": items }))
}

/// A value for an error message, cut to a readable length.
fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 400 { format!("{}…", s.chars().take(400).collect::<String>()) } else { s }
}
