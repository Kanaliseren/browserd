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
    // No parse excerpt in the error: it could contain a value.
    toml::from_str(&std::fs::read_to_string(&p)?).map_err(|_| anyhow::anyhow!("secret `{name}` is not valid TOML"))
}

/// Stores `field` of `name` from a file (the file's content, trailing newline trimmed).
pub fn set(name: &str, field: &str, file: &str) -> Result<()> {
    let value = std::fs::read_to_string(file).with_context(|| format!("cannot read {file}"))?;
    std::fs::create_dir_all(dir())?;
    set_mode(&dir(), 0o700);
    let p = path(name)?;
    // Read-modify-write under a per-secret lock, so concurrent sets never drop a field.
    let lock = std::fs::File::create(p.with_extension("lock"))?;
    lock.lock()?;
    let mut map = load(name)?;
    map.insert(field.into(), value.trim_end_matches(['\r', '\n']).into());
    // Written 0600 to a unique temp file, then renamed: never half-written or world-readable.
    let mut r = [0u8; 8];
    getrandom::fill(&mut r)?;
    let tmp = p.with_extension(format!("tmp{}", r.iter().map(|x| format!("{x:02x}")).collect::<String>()));
    let write = || -> Result<()> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
        f.write_all(toml::to_string(&map)?.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, &p)?;
        Ok(())
    };
    write().inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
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
    Ok(parse_totp(name)?.generate_current()?)
}

/// Whether `code` (read off Nand's phone) is one the stored key made in the last 5 minutes or
/// makes in the next 30 s: it may sit in the chat a while before it reaches us.
pub fn totp_matches(name: &str, code: &str) -> Result<bool> {
    let t = parse_totp(name)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    Ok((0..=11u64).any(|i| t.generate((now + 30).saturating_sub(i * 30)) == code))
}

fn parse_totp(name: &str) -> Result<totp_rs::TOTP> {
    let seed = get(name, "totp")?;
    // Parser errors can quote the seed, so they're replaced, never shown.
    let bad = || anyhow::anyhow!("field `totp` of `{name}` is not a valid otpauth:// URI or base32 seed");
    let t = if seed.starts_with("otpauth://") {
        totp_rs::TOTP::from_url_unchecked(&seed).map_err(|_| bad())?
    } else {
        let bytes = totp_rs::Secret::Encoded(seed.replace(' ', "").to_uppercase()).to_bytes().map_err(|_| bad())?;
        totp_rs::TOTP::new_unchecked(totp_rs::Algorithm::SHA1, 6, 1, 30, bytes, None, String::new())
    };
    // Unchecked parsing (short seeds are common) also lets through values that panic or mean nothing.
    if t.secret.is_empty() || t.step == 0 || !(6..=8).contains(&t.digits) {
        return Err(bad());
    }
    Ok(t)
}
