---
name: browser
description: Open and use web pages in a real, signed-in Google Chrome on riz-server (bx + agent-browser). Use whenever a task needs a live web page (view, search, scrape, click, log in), especially sites with bot checks, logins or 2FA, and when Nand reports a site that blocks bots.
---

# Browser (bx)

`bx` runs headful Google Chrome on riz-server with persistent profiles that stay signed in and pass bot checks (Cloudflare, Meta, LinkedIn, Google). You drive it through `bx ab`, a wrapper around [agent-browser](https://agent-browser.dev). Plain fetch is fine for pages without checks; use this when they fail or a login is needed.

## Use it

```bash
bx session                                        # once per task: prints e.g. web-1a2b3c4d
bx ab -s web-1a2b3c4d -- open https://example.com # first command: opens your own tab
bx ab -s web-1a2b3c4d -- snapshot -i              # refs like @e3
bx ab -s web-1a2b3c4d -- click @e3
bx ab -s web-1a2b3c4d -- fill @e5 "text"
bx ab -s web-1a2b3c4d -- get text body
bx check -s web-1a2b3c4d                          # your tab: ok | challenge | blocked
bx ab -s web-1a2b3c4d -- tab close                # when done
bx ab -s web-1a2b3c4d -- close                    # detaches; Chrome keeps running
```

- Write your session name literally into every command: shell variables don't survive between tool calls. Never reuse another agent's name.
- Everything after `--` is agent-browser; `agent-browser skills get core` documents it, but `-p`/`-s` replace its `--session`, `--restore` and `--cdp` (the profile already keeps sign-ins), so `bx ab` refuses those. `bx ab` starts the browser if needed and always attaches to the right port, so never run `agent-browser` without it.
- Profile `default` is Nand's identity, shared by all agents, and keeps his sign-ins. Use another profile only for a second account on the same site, and then pass the same `-p <name>` to every bx command (`ab`, `check`, `handoff`, `wait`).
- Never launch your own Chrome, Playwright or Puppeteer browser for this; that is what gets caught.
- Each of your tabs opens in a window of its own, so it renders even while other windows cover it. For pixels use `bx shot -s <name> /tmp/<name>-1.png` (a new file each time, owner-only). Never run `tab keep live`: it makes your tab claim focus and breaks Nand's handoffs.
- `tab_gone` (the browser restarted): `bx ab -s <name> -- tab new <url>` binds a new tab; `open` keeps failing. Use `tab new` only after `tab_gone`.

## Human checks, logins, 2FA, passkeys

`bx check -s <name>` reports `challenge` by matching text, so confirm with a snapshot. When a check, login, 2FA or passkey prompt needs Nand:

1. `bx handoff -s <name> --reason "<what Nand should do>"` prints an `id` and a live-view `url` (tailnet only, expires in 30 min). It keeps your tab in front for Nand until he's done.
2. Show Nand the link immediately, in a message that stays visible: in T3 call `send_to_user`; otherwise end your reply with it. As a subagent, finish and return the link, the handoff `id`, your session name and the profile if not `default`: your parent shows the link, runs `bx wait --id <id>`, then continues with `bx ab -s <session>` (or resumes you).
3. `bx wait --id <id>` returns within 100 s with `"handoff"`: `pending` (run it again), `done` (continue), `expired` or `cancelled` (ask Nand, then hand off again), `none` (the service restarted: `bx ab -s <name> -- tab new <url>`, then hand off again). `"tab"` shows your tab's state. `service not running` means it is restarting: retry in a few seconds.
4. If another agent's handoff is open on the profile, `bx handoff` refuses: wait a minute and retry. While Nand is in a handoff's live view, clicks on that profile fail with "Nand is typing in a handoff": wait a minute and retry; a `tab` switch takes effect once he is done (until then a link's new tab may stay hidden and screenshots of it slow) (reading pages still works). To withdraw yours: `bx handoff --cancel --id <id>`.

Passkeys don't work in this browser: a phone's passkey needs Bluetooth range of riz-server. When a site offers one, say in `--reason` to pick another way (password and a 2FA code).

The profile keeps the session afterwards, so this should be rare. Don't try to solve CAPTCHAs or bot checks yourself; hand them off.

## Stored logins

- `bx secret list`: names and fields, no values.
- Fill, in one command: `v=$(bx secret get meta password) && bx ab -s <name> -- fill @e5 -- "$v"`; 2FA: `v=$(bx totp meta) && bx ab -s <name> -- fill @e7 -- "$v"`. The `&&` skips the fill if the lookup fails (an empty fill clears the field), `--` keeps a value that starts with `-` from being read as an option, and the value never lands in your output.
- Ask Nand for a login only when a page needs one: T3 `request_secret` with `delivery: "file"`, one field each (username, password, totp seed if he has one). Then `bx secret set <site> <field> --file <path>` and delete the file.
- Never print secret values in chat, logs, commits or screenshots.

## A site blocks us

When Nand hands you a URL that fails, make it a bench case and fix it so it stays fixed. Follow `/home/nand/agent-browser/AGENTS.md` (case file in `sites/`, `bx bench <name>`, fix the launch, full `bx bench` passes, commit).

## Trouble

- `service not running`: `systemctl --user start browserd`; logs: `journalctl --user -u browserd -n 50`.
- Restarting or stopping closes every agent's browser: check `bx list` first and prefer waiting.
- `browsers already open`: `bx list`, then `bx stop -p <name>` only for a profile you started.
