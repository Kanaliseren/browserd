//! Logins Nand gives (via T3 `request_secret`): one 0600 TOML file per name in a 0700 dir.
//! Agents may read them (Nand's choice); they just stay out of git, logs and chat.

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::browser::set_mode;

fn dir() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config/browserd/secrets")
}

fn path(name: &str) -> Result<PathBuf> {
    anyhow::ensure!(name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') && !name.is_empty(), "bad secret name");
    Ok(dir().join(format!("{name}.toml")))
}

fn load(name: &str) -> Result<BTreeMap<String, String>> {
    let p = path(name)?;
    if !p.exists() {
        return Ok(BTreeMap::new());
    }
    Ok(toml::from_str(&std::fs::read_to_string(&p)?)?)
}

/// Stores `field` of `name` from a file (the file's content, trailing newline trimmed).
pub fn set(name: &str, field: &str, file: &str) -> Result<()> {
    let value = std::fs::read_to_string(file).with_context(|| format!("cannot read {file}"))?;
    let mut map = load(name)?;
    map.insert(field.into(), value.trim_end_matches(['\r', '\n']).into());
    std::fs::create_dir_all(dir())?;
    set_mode(&dir(), 0o700);
    let p = path(name)?;
    std::fs::write(&p, toml::to_string(&map)?)?;
    set_mode(&p, 0o600);
    Ok(())
}

pub fn get(name: &str, field: &str) -> Result<String> {
    load(name)?.remove(field).with_context(|| format!("no field `{field}` in secret `{name}` (see `bx secret list`)"))
}

/// Names and their field names, never values.
pub fn list() -> Result<BTreeMap<String, Vec<String>>> {
    let mut out = BTreeMap::new();
    for e in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "toml") {
            let name = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
            out.insert(name.clone(), load(&name)?.into_keys().collect());
        }
    }
    Ok(out)
}

/// The current 2FA code from field `totp` (an otpauth:// URI or a base32 seed).
pub fn totp(name: &str) -> Result<String> {
    let seed = get(name, "totp")?;
    let t = if seed.starts_with("otpauth://") {
        totp_rs::TOTP::from_url_unchecked(&seed)?
    } else {
        let bytes = totp_rs::Secret::Encoded(seed.replace(' ', "").to_uppercase()).to_bytes().map_err(|e| anyhow::anyhow!("{e:?}"))?;
        totp_rs::TOTP::new_unchecked(totp_rs::Algorithm::SHA1, 6, 1, 30, bytes, None, String::new())
    };
    Ok(t.generate_current()?)
}
