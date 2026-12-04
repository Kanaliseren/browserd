# Council loop: round 30 (2026-12-04)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD 02fd5e6. History: research/council-review-1.md … -29.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the 02fd5e6 build.

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 29 (02fd5e6): bx runs agent-browser with its own socket dir and no namespace (src/main.rs `agent_browser`, `ab_dir`); the relay refuses tab switches while watched and replays the last one before that agent's next message once he stops watching (src/relay.rs `held`, `replayed`, `reply_key`); new agent tabs open with `background: true` while watched; live.html disconnects while hidden. Verify round 29's results (council-review-29.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc; it builds first); run it.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.


## Results
Opus 9: a live page left open and visible (or a laptop asleep mid-connection) held back every agent's clicks and tab switches until the 30-min TTL. live.html now also pauses after 2 min without his input (capture-phase keydown/pointerdown/touchstart restart the clock and resume a paused view); the live pump pings every 20 s and ends after 60 s without a client message. Side note fixed: a replayed switch's reply is matched by id alone (an error reply has no sessionId). Harness: "live page holds clicks while shown, not while hidden" (a real live page in a second sandbox browser, hidden behind a link's tab, then shown again) and "a silent viewer stops holding clicks" (viewer SIGSTOPped; fails on 02fd5e6).
Sol 8 (back in place of Astra; no filter this time): (1) a quick hide and show could leave the old connection marked live while its replacement connected, so Send cleared a code without sending it: pausing clears `live`, and only the current connection may set it. (2) a client without XDG_RUNTIME_DIR missed the service: `run_dir` falls back to /run/user/<uid> when it exists (checked: the old binary fails `env -u XDG_RUNTIME_DIR bx list`, the new one reaches the service). (3) `bx ab -- --namespace x` hid the session from check/handoff: refused with an error; harness case.
Results: 02fd5e6 fails the new silent-viewer and --namespace cases (plus 2 later cases its never-ending viewer disturbs); new build 0 failures in 2 runs. Deployed; google-signin bench passes.
