# Council loop: round 23 (2026-12-04)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD a031968. History: research/council-review-1.md … -22.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the a031968 build.

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 22 (a031968): with no page focused, the sweep asks X (GetInputFocus on the Xvfb socket, src/browser.rs `x_focus`) which window holds the keyboard and maps X windows to his Chrome windows (`his_x`): a known window picks his tab there, an unknown one without a new tab of his is a takeover; any chrome:// tab is his; harness checks dialogs by typing, plus ctrl+N, popup-closes and address-bar-beside-popup cases. Verify round 22's results (council-review-22.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc; it builds first); run it.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.


## Results
Sol 8.5: (1) the handoff stole the keyboard from Chrome's file picker: the picker is its own X window, unknown to `his_x`, so a031968 read it as a takeover. Fixed: `x_focus` walks up to the top-level window, then to its `WM_TRANSIENT_FOR` owner (verified: picker 0x400006 resolves to his window 0x200013). Racy on a031968 (the snap-back steals focus only sometimes); harness "his file picker keeps the keyboard" (real click on a file input, ctrl+L, path). (2) With tailscale not answering and no BX_LIVE_URL, handoff returned a https://localhost link and stayed pending. Fixed: refused with a retryable error before anything changes on his screen.
Opus 8.5: an agent's new window holds the keyboard for ~5 ms while his page still reports focus; a tick there learned the agent's X window as his, so its dialog later kept his screen and keys (Opus: 5/30 and 1/30). Fixed as Opus proposed: a Chrome window's first X window stays (it never changes), and a pair is learned only when two ticks in a row see it. Harness "10 agent windows' dialogs: his keyboard reaches his tab every time" (probabilistic; did not trip on a031968 in 3 runs here). Opus also confirmed menus, the bookmark bubble and <select> never take X focus.
Results: new build 0 failures in 4 runs (30 checks); a031968 failed one case in 2 of 3 runs. Deployed; google-signin bench passes.
