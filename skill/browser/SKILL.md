---
name: browser
description: Open and use web pages in a real, signed-in Google Chrome on this Linux server (bx + agent-browser). Use whenever a task needs a live web page (view, search, scrape, click, log in), especially sites with bot checks, logins or 2FA, and when your user reports a site that blocks bots.
---

# Browser (bx)

`bx` runs headful Google Chrome on this server with persistent profiles that stay signed in and pass bot checks (Cloudflare, Meta, LinkedIn, Google). You drive it through `bx ab`, a wrapper around [agent-browser](https://agent-browser.dev). Plain fetch is fine for pages without checks; use this when they fail or a login is needed.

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
- Profile `default` is your user's identity, shared by all agents, and keeps their sign-ins. Use another profile only for a second account on the same site, and then pass the same `-p <name>` to every bx command (`ab`, `check`, `handoff`, `wait`).
- Never launch your own Chrome, Playwright or Puppeteer browser for this; that is what gets caught.
- Each of your tabs opens in a window of its own, so it renders even while other windows cover it. For pixels use `bx shot -s <name> /tmp/<name>-1.png` (a new file each time, owner-only). Never run `tab keep live`: it makes your tab claim focus and breaks your user's handoffs.
- `tab_gone` (the browser restarted): `bx ab -s <name> -- tab new <url>` binds a new tab; `open` keeps failing. Use `tab new` only after `tab_gone`.

## Logins, 2FA, passkeys

Sign in yourself; your user answers in the chat, not in the browser. In order:

1. Saved login: `bx secret list` shows names and fields, no values. If the site is there, fill in one command: `v=$(bx secret get <site> password) && bx ab -s <name> -- fill @e5 -- "$v"`. The `&&` skips the fill if the lookup fails (an empty fill clears the field), `--` keeps a value that starts with `-` from being read as an option, and the value never lands in your output.
2. No saved login: in T3, call `request_secret` with `delivery: "file"` and two fields, `username` (`secret: false`) and `password`, and a `reason` naming the site and account. Store each with `bx secret set <site> <field> --file <path>`, delete the files, then fill as in step 1. Ask only when a page needs a login.
3. Passkey offered: skip it (a phone's passkey needs Bluetooth range of this server). Click "Try another way", "Use your password" or "Other options" and pick a password or code.
4. 2FA code: if the site has a `totp` field, `v=$(bx totp <site>) && bx ab -s <name> -- fill @e7 -- "$v"`. Otherwise call `request_secret` with one field, `code` (`delivery: "file"`), and a `reason` naming the site and where the code arrives (app, SMS, email). Fill it at once (codes expire), then delete the file. The first time for a site, add that its setup key would let agents make the codes (below); don't ask for the key itself.
5. "Approve on your phone": tell your user in the chat which site and device (`send_to_user` in T3), then `snapshot` every few seconds until the page moves on.
6. Anything else: a CAPTCHA or bot check, a page you can't work out, or no `request_secret` (outside T3): use the live view below.

### 2FA setup key (when your user offers one)

Stored as field `totp`, it lets `bx totp <site>` make the codes, so step 4 needs nothing from your user.

1. Show them how to get it (`send_to_user`). Apple Passwords shows codes but not the key:
   - On a Mac: Passwords, File, Export All Passwords…; copy the site's `OTPAuth` cell (`otpauth://…`), then delete the CSV and empty the Bin (it holds every password).
   - Or on the site: its 2FA settings, set up the authenticator app again, "setup key" under the QR code. They add that same key to Apple Passwords (the site's entry, Set Up Verification Code, Enter Setup Key), then finishes on the site with a code from Passwords.
   - Other authenticator apps: an `otpauth://` export, or the site route above.
2. `request_secret` (`delivery: "file"`), one field `totp` (the link or the key); `bx secret set <site> totp --file <path>`; delete the file.
3. Check it matches their phone: `request_secret` with one field `code` (what their app shows now), `bx totp <site> --check <path>`, delete the file. `"match": false`: tell them; usually another site's key, or a new key their phone doesn't have yet.

Never print secret values in chat, logs, commits or screenshots.

## Live view (handoff)

For human checks and pages you can't get past yourself. `bx check -s <name>` reports `challenge` by matching text, so confirm with a snapshot first.

1. `bx handoff -s <name> --reason "<what your user should do>"` prints an `id` and a live-view `url` (tailnet only, expires in 30 min). It brings your tab (or the sign-in popup it opened) to the front for your user; while they watch, every agent waits.
2. Show your user the link immediately, in a message that stays visible: in T3 call `send_to_user`; otherwise end your reply with it. As a subagent, finish and return the link, the handoff `id`, your session name and the profile if not `default`: your parent shows the link, runs `bx wait --id <id>`, then continues with `bx ab -s <session>` (or resumes you).
3. `bx wait --id <id>` returns within 100 s with `"handoff"`: `pending` (run it again), `done` (continue), `expired` or `cancelled` (ask your user, then hand off again), `none` (the service restarted: `bx ab -s <name> -- tab new <url>`, then hand off again). `"tab"` shows your tab's state. `service not running` means it is restarting: retry in a few seconds.
4. If another agent's handoff is open on the profile, `bx handoff` refuses: wait a minute and retry. While your user is in a live view, every command on that profile fails with "Your user is in a live view": wait a minute and retry. To withdraw yours: `bx handoff --cancel --id <id>`.

The profile keeps the session afterwards, so this should be rare. Don't try to solve CAPTCHAs or bot checks yourself; hand them off.

## A site blocks us

When your user hands you a URL that fails: if a browserd checkout is here, make it a bench case and fix it so it stays fixed, following its `AGENTS.md` (case file in `sites/`, `bx bench <name>`, fix the launch, full `bx bench` passes, commit). Otherwise tell your user what `bx check` and a snapshot show, so they can report it at https://github.com/Kanaliseren/browserd/issues.

## Trouble

- `service not running`: `systemctl --user start browserd`; logs: `journalctl --user -u browserd -n 50`.
- Restarting or stopping closes every agent's browser: check `bx list` first and prefer waiting.
- `browsers already open`: `bx list`, then `bx stop -p <name>` only for a profile you started.
