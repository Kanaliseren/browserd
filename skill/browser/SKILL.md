---
name: browser
description: Open and use web pages in a real, signed-in Google Chrome on riz-server (bx + agent-browser). Use whenever a task needs a live web page (view, search, scrape, click, log in), especially sites with bot checks, logins or 2FA, and when Nand reports a site that blocks bots.
---

# Browser (bx)

`bx` runs headful Google Chrome on riz-server with persistent profiles that stay signed in and pass bot checks (Cloudflare, Meta, LinkedIn, Google). You drive it with `agent-browser` over CDP. Plain `curl`/fetch is fine for pages without checks; use this when they fail or a login is needed.

## Use it

```bash
P=$(bx port)                                   # starts the `default` profile if needed
S=$(agent-browser session id --scope worktree --prefix web)
AB="agent-browser --cdp $P --session $S --pin-tab"
$AB tab new https://example.com                # your own tab; never drive other agents' tabs
$AB snapshot -i                                # refs like @e3
$AB click @e3 ; $AB fill @e5 "text" ; $AB get text body
bx check                                       # each tab: ok | challenge | blocked
$AB tab close ; $AB close                      # when done (Chrome keeps running)
```

- Run `agent-browser skills get core` once for the full command set. Always pass `--cdp $P` and `--pin-tab`; never `agent-browser open` without `--cdp` (that launches a separate, detectable browser).
- Profile `default` is Nand's identity, shared by all agents, and keeps his sign-ins. Use `-p <name>` (`bx port -p work2`) only for a second account on the same site.
- Never launch your own Chrome, Playwright or Puppeteer browser for this, and never add `--enable-automation`: that is what gets caught.

## Human checks, logins, 2FA, passkeys

When `bx check` says `challenge`, a login needs Nand, or a passkey or 2FA prompt appears:

1. `bx handoff --reason "<what Nand should do>"` prints a live-view URL (Tailscale only).
2. Send that URL to Nand in your reply now, with one line on what to do. He takes over the real browser and presses Done.
3. `bx wait` blocks up to 9 minutes and returns `"handoff": "done"` or `"pending"`. Call it again while pending.
4. Continue. The profile keeps the session, so this should be rare.

Don't try to solve CAPTCHAs or bot checks yourself; hand them off.

## Stored logins

- `bx secret list` shows what exists (names and fields, no values).
- To fill: `$AB fill @e5 "$(bx secret get meta password)"`. A 2FA code: `bx totp meta`.
- Only ask Nand for a login when a page needs one: T3 `request_secret` with `delivery: "file"` (one field each: username, password, totp seed if he has one), then `bx secret set <site> <field> --file <path>` and delete the file.
- Never print secret values in chat, logs, commits or screenshots.

## A site blocks us

Nand may hand you a URL that fails. Fix it so it stays fixed:

1. Add `sites/<name>.toml` in `/home/nand/agent-browser` (`url`, plus `pass` regex or `pass_js`; copy an existing case).
2. `bx bench <name>` reproduces it through the real launch path.
3. Change the launch (`src/browser.rs`) or detector until it passes; rebuild with `cargo install --path . --root ~/.local` and `systemctl --user restart browserd`.
4. `bx bench` (all cases) must still pass. Commit the case, the fix and the result. Read the repo's AGENTS.md first.

## Trouble

- `service not running`: `systemctl --user restart browserd`; logs: `journalctl --user -u browserd -n 50`.
- `4 browsers already open`: `bx list`, then `bx stop -p <name>` one you own.
