# Agent instructions: browserd

Read README.md first. Rust (edition 2024, `~/.cargo/bin`), one binary `bx`.

## The fix loop (a site blocks us)
1. Add `sites/<name>.toml` with the URL and a positive pass check (`pass` regex on visible text, or `pass_js`). Optional `profile = "default"` for a check that needs Nand's sign-in (runs in a tab of the service's browser; run those rarely, read-only). `background = true` runs it in a background tab.
2. `bx bench <name>` must reproduce the failure through the real launch path. To look at it: `bx ab -p scratch -s <session> -- open <url>`, then `bx handoff -p scratch --url <url>`; `bx stop -p scratch` after.
3. Fix in `src/browser.rs` (flags, env, prefs, detector). Use `bench/probe/` only to compare engines on the one failing site; never run probes against signed-in profiles.
4. `cargo install --path . --root ~/.local`, then `bx bench` (all cases, 3 runs) must pass; it launches with the new binary. Restart the service (`systemctl --user restart browserd`) only after checking `bx list`: it closes every agent's browser. Note the finding in bench/RESULTS.md and commit case + fix.

## Rules
- Launch decides detection: keep headful, no `--enable-automation`, `AutomationControlled` disabled, `TZ` matching the exit IP. Change any of these only with a bench result.
- Never kill Chrome with a signal while it holds a profile; use `bx stop` (graceful `Browser.close` flushes cookies). Kill processes by pid, never `pkill -f`.
- No paid proxies without Nand; never the IPRoyal ones (shared with production).
- Never print or commit secrets, profiles or screenshots of signed-in pages.
- Don't break `/home/nand/cloud-browser` or Rakazo (`rakazo-*` containers).
