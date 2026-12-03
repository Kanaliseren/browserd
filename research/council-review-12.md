# Council loop: round 12 (2026-12-03)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD a2e6dbc. History: research/council-review-1.md … -11.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the a2e6dbc build.

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New this round (a2e6dbc): src/relay.rs, a CDP relay agents reach through `bx ab` (`agent_ws` from /start) that adds `newWindow: true` to browser-level `Target.createTarget`, so each agent tab gets its own window and keeps rendering under other windows. Check it hard: message handling and limits, connection lifetime, interaction with handoffs/keep_front (src/daemon.rs) and Nand's live view, anything agent-browser does that the relay breaks, detection risk. Also verify round 11's fixes (council-review-11.md "Results").

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc); run it in your sandbox build.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.

## Results
Opus 8: the relay accepted any path, `Origin` and `Host`, so a web page (or DNS rebinding) reaching 127.0.0.1 could get browser-level CDP on profile `default`; Chrome's own port refuses those. Fixed in eb71186: the relay checks the secret path, refuses any `Origin`, and requires a local `Host`; unit test plus a harness check (101/403/403/403).
Sol 7: relay handshake (same as Opus, fixed in eb71186); relay connections could outlive the relay and had no handshake deadline or size cap (fixed: connections live in the relay task's JoinSet, 10 s handshake, 256 MB messages); the bench bypassed the agents' path (fixed: cases now run through agent-browser and the relay; only `background = true` uses raw CDP in a hidden tab. Raw CDP in a new window had passed Turnstile 19/27 vs agent-browser 10/10, and the old first-tab path 6/6, so the bench was measuring the wrong thing); one session name on two profiles hit `tab_gone` (fixed: `bx` scopes agent-browser session names by profile). Fresh bench 7/7 at 3/3, cf-turnstile 6/6, google-signin 3/3, harness 14/14.
