# Council loop: round 28 (2026-12-04)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD 8d9df0e. History: research/council-review-1.md … -27.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the 8d9df0e build.

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 27 (8d9df0e): while a live view is connected the relay refuses agents' mouse presses/touch starts (src/relay.rs `refused`, `Relay.watched`); `bring_front` restores a covered agent dialog (`x_dialog_of`); handoff replies carry `expires_s`; live-view Send keeps text while disconnected; bench names validated against all cases; harness sets BX_LIVE_URL and has a live-view client (viewer.mjs). Verify round 27's results (council-review-27.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc; it builds first); run it.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.







## Results
Astra 8: (1) `bx check/handoff -s` on a mistyped session made agent-browser open a blank tab for it: `session_tab` now requires agent-browser's `<session>.target` file first and names the typo; harness case "check on a typo'd session opens no tab" (fails on 8d9df0e). (2) the harness's agent-browser shared the real socket dir: it exports AGENT_BROWSER_SOCKET_DIR into its private runtime dir. (3) AGENTS.md's fix loop shared one `scratch` profile, so one agent's `bx stop` closed another's: `scratch-<session>`. (4) the live view gave up after one dropped socket: it reconnects in place every 2 s and says "disconnected" after 5 failures. (5) front.mjs waited 2 s per tab stuck on a dialog: tabs are asked all at once.
Opus 8: another agent's tab switch (`Target.activateTarget`, `Page.bringToFront`, sent by `ab tab`) raises its window over his during a handoff. Probe: the X keyboard focus stays with him (no key leak, unlike clicks), but his live view shows the other page until the snap-back. Fixed as proposed: while a live view is connected the relay answers both with an empty success and doesn't forward them (`kept_back`, unit-tested); agent-browser tracks its tab itself, and every agent tab has its own window. Harness: "another agent's tab switches while he types neither show nor leak" (8d9df0e: C's page on top 4/4).
Results: 8d9df0e fails 2; new build 0 failures in 2 runs. Deployed; google-signin bench passes.
