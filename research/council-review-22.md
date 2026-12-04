# Council loop: round 22 (2026-12-04)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD acafc9f. History: research/council-review-1.md … -21.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the acafc9f build (CLI; service binary c92ae94, same daemon code).

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 21 (756f5cd, acafc9f): with the address bar focused the sweep tracks the tab he switched to (visible tab of his in `last`'s window); with no page focused, a takeover is another tab holding focus or none of his tabs visible (an agent tab's alert); unanswering tabs count as showing without focus; harness cases for both and it now builds first. Verify round 21's results (council-review-21.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc; it builds first); run it.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.

## Results
Opus 8.5: (1) an alert in another agent's own window covers his screen: the agent window's tab and his both report visible, and the dialog takes the keyboard from every page. The harness case (agent window, confirm on focus) passes on acafc9f too, so not reproduced; guarded anyway by (3). (2) Chrome's own pages he opens (history, settings) counted as an agent's. Fixed: any `chrome://` URL is his.
Sol 9: he clicks the main window's address bar beside his (resized) popup, an agent opens a tab, the popup comes back and his typing is lost. Fixed with (3). Note: with no window manager popups open full-screen, so this needs a page that resizes its popup; the realistic cousin (his popup closes over an agent window) is now a case too.
(3) With no page focused, the sweep asks X which window holds the keyboard (`x_focus`: GetInputFocus on the Xvfb socket). `his_x` maps X windows to his Chrome windows (learned when a page of his has focus, or a new window holding a tab of his: ctrl+N). Known window: his tab is the one showing there. Unknown window with no new tab of his: a takeover. This also fixed ctrl+N plus an agent tab, which failed on acafc9f.
Harness: front.mjs no longer hangs on a tab that never answers (a confirm blocks evaluate; it ran 10 min); dialog checks now prove his keyboard reaches his tab (a covered tab still reports visible); new cases "his new window (ctrl+N) while an agent opens a tab", "his popup closes -> his tab", "his main address bar beside his popup"; keys.py `click:x,y`, front.mjs `shrink`. acafc9f fails 2; new build 0 failures in 3 runs (28 checks). Deployed; google-signin bench passes.
