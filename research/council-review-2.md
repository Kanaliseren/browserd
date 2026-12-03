# Council: code review round 2 (2026-12-03)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), commit HEAD (4bf918f). Round 1 brief and scores: research/council-review-1.md (Opus 6.5, Fable 6, Sol 5).

What changed since round 1 (`git diff b24c41f..HEAD -- src ops skill assets` or `git show HEAD`):
- Per-profile slot locks; the registry lock is never held across I/O; live tokens indexed separately.
- Xvfb `-displayfd` + SIGTERM on close; stale locks cleaned. Chrome stderr to a log file; DevTools via /json/version.
- Stable CDP port per profile (`<profile>/bx-port`); `bx ab -s <session> -- <args>` wrapper resolves it on every call.
- Restored tabs closed after launch (session cookies still survive restarts: tested).
- Handoff: `--url` brings the agent's tab to the front, one pending handoff per profile, 30 min TTL, `--cancel`, `bx wait` default 100 s with states pending/done/expired/cancelled/none; Done checks `res.ok`; another tailnet login gets 403 (requests from the server itself carry no Tailscale identity header, tested).
- Single-instance flock; shutdown rejects new starts and closes browsers concurrently; TimeoutStopSec=90; close bounded ~20 s.
- Bench: assertion required, runs ≥ 1, navigation errors surfaced, signed-in cases run as a tab in the service's browser, results in ~/.local/share/browserd/bench.jsonl, new cases `cf-background-tab` and `webgl`; all 7 cases 3/3.
- Launch adds backgrounding flags + `--enable-unsafe-swiftshader` (benched).
- Updater benches the candidate via `BX_CHROME --fresh` before swapping; weekly timer.
- Errors on stderr; atomic 0600 secret writes; skill rewritten.

Declined on purpose (scope): passing secrets via stdin instead of argv (Nand accepts agents and local users seeing logins); CDP/X auth against other local users (documented); one window per agent (backgrounding flags + bench instead); GPU.

The service is running. You may run read-only commands, `bx list`, `bx check`, and build/test in a `cp -r` copy under /tmp. Do not restart the service, stop browsers, or touch ~/.local/share/browserd/profiles.

Reply ≤ 40 lines: score out of 10 on top, then only remaining real issues (file:line, why, fix), most severe first, and say which round-1 findings you consider still open.
