# browserd (`bx`)

Signed-in browsers on riz-server for every agent (Claude Code, Codex, T3 threads). Real Google Chrome, headful on its own Xvfb display, on persistent profiles; agents drive it with [`agent-browser`](https://github.com/vercel-labs/agent-browser) over CDP through `bx ab`. When a page needs a human (bot check, login, 2FA, passkey), `bx handoff` gives Nand a tailnet-only live view (noVNC) and `bx wait` resumes when he presses Done.

How agents use it: [skill/browser/SKILL.md](skill/browser/SKILL.md) (installed as the `browser` skill for Claude and Codex).

## Why it passes bot checks
Measured here, not assumed ([bench/RESULTS.md](bench/RESULTS.md)). What decides it is how Chrome is launched:
1. Headful (Xvfb), never headless.
2. No `--enable-automation`; `--disable-blink-features=AutomationControlled`.
3. Timezone matching the exit IP (`TZ=Europe/Amsterdam`; the server's UTC fails Cloudflare).

The CDP client doesn't matter on the benched sites (Stagehand and agent-browser pass despite `Runtime.enable`).

## Parts
| Path | What |
|---|---|
| `src/browser.rs` | Launch: Xvfb (`-displayfd`) + Chrome flags + TZ, stable CDP port per profile, x11vnc for handoffs, the challenge detector |
| `src/daemon.rs` | `bx serve`: control API on a 0600 unix socket, live view on 127.0.0.1:7651, idle reaper, handoffs (30 min TTL) |
| `src/bench.rs` | `bx bench`: runs `sites/*.toml` through the same launch; signed-in cases run in the service's browser |
| `src/secrets.rs` | `bx secret`, `bx totp`: 0600 TOML files in `~/.config/browserd/secrets` |
| `sites/` | One file per site case |
| `bench/probe/` | Python engine-comparison matrix (Patchright, Camoufox, nodriver, Playwright); diagnostics only |
| `ops/` | systemd unit, Chrome updater + weekly timer |

## Install / operate
```bash
cargo install --path . --root ~/.local          # -> ~/.local/bin/bx
ln -sf ~/agent-browser/ops/browserd.service ~/.config/systemd/user/
# Who may open live views. Required on a tagged node (riz-server is tag:riz-server, so it has no owner login):
mkdir -p ~/.config/systemd/user/browserd.service.d
printf '[Service]\nEnvironment=BX_LIVE_USER=Kanaliseren@github\n' > ~/.config/systemd/user/browserd.service.d/live-user.conf
systemctl --user enable --now browserd
tailscale serve --bg --https=8446 http://127.0.0.1:7651   # live view, tailnet only
ln -sfn ~/agent-browser/skill/browser ~/.agents/skills/browser
ln -sfn ~/agent-browser/skill/browser ~/.claude/skills/browser
ln -sf ~/agent-browser/ops/update-chrome.{service,timer} ~/.config/systemd/user/
systemctl --user enable --now update-chrome.timer  # weekly; benches the new Chrome, then swaps the symlink (no restart)
```
Needs: `Xvfb`, `x11vnc`, `novnc` (apt), Google Chrome unpacked in `~/.local/opt/chrome-versions/<ver>`, with `~/.local/opt/google-chrome` a symlink to the current one (or `BX_CHROME`). Browsers pick up a new Chrome when they next launch.

Settings (env on the service): `BX_TZ` (Europe/Amsterdam), `BX_MAX` (4 browsers), `BX_IDLE_MIN` (30), `BX_HANDOFF_MIN` (30), `BX_LIVE_PORT` (7651), `BX_LIVE_HTTPS_PORT` (8446), `BX_LIVE_URL`, `BX_LIVE_USER`, `BX_CHROME`.

Data: profiles in `~/.local/share/browserd/profiles/<name>` (0700), Chrome logs in `…/browserd/logs`, bench rows in `…/browserd/bench.jsonl`, secrets in `~/.config/browserd/secrets` (0600).

## Known limits
- Stored logins filled with `"$(bx secret get …)"` pass through `bx`'s and agent-browser's arguments, which other local users can read in `/proc` (Nand accepted agents seeing logins).
- Chrome's CDP port, the X displays and 127.0.0.1:7651 are reachable by other local users on this host. Fine while only trusted users have shells here. x11vnc listens only on a unix socket during a handoff. Over the tailnet, a live view needs Tailscale's login header matching the machine owner (`BX_LIVE_USER`); proxied requests without it (tagged devices, the node itself) are refused.
- No GPU: WebGL is SwiftShader (software). The iGPU works via `/dev/dri` (bench/RESULTS.md) if a site needs real WebGL.
- During a handoff, a tab another agent opens takes the screen until Nand's tab is put back: at once for a new tab (Chrome's targetCreated event), within ~0.15 s for an existing tab another agent selects (no event exists for that). While Nand watches a live view, the relay keeps agents from taking his screen and keyboard: mouse presses and touches (they raise the agent's window and take the keyboard) get an error that says to retry in a minute; tab switches (`Target.activateTarget`, `Page.bringToFront`, which raise the window) get the same error, but agent-browser goes on regardless, so the relay sends the last one to Chrome before that agent's next command after he stops watching. Their new tabs open in the background meanwhile. "Watching" means a connected live page: it pauses while hidden or after 2 min without his input (his next click or key resumes it), and the service drops a viewer silent for 60 s, so a forgotten or sleeping one doesn't hold agents back. Pages that take focus themselves (popups, dialogs) still rely on the snap-back.
- No window manager. `bx ab` reaches Chrome through a relay in the service that opens every tab an agent creates in its own window (Chrome only draws each window's front tab); Nand's ctrl+T and pages' popups stay in their window. OAuth popups open as separate windows; add a bench case when one breaks.
