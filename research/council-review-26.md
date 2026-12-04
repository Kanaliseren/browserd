# Council loop: round 26 (2026-12-04)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD a8cfd67. History: research/council-review-1.md … -25.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the a8cfd67 build.

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 25 (a8cfd67): the remembered Chrome dialog (file picker) only changes while the keyboard is in a window of his; start tabs may claim a window until one of his is known; `session_tab` retries a briefly busy slot; TOTP parameters are validated. Verify round 25's results (council-review-25.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc; it builds first); run it.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.





## Results
Astra 8: (1) a handoff on an agent's open file picker raised its window over the picker: `bring_front` now notes a Chrome dialog holding the keyboard and, once its owner window has the keyboard after the raise, puts the dialog back on top with the keyboard (harness "handoff on an agent's open file picker keeps it his"). (2) a trailing slash in BX_LIVE_URL made //live links: trimmed. (3) `handoff --url` on a stopped profile started Chrome: handoff now runs only on a running browser (`with_running`); harness case. (4) the harness's front check counted a covered window's tab as in front when no page had the keyboard: front.mjs now asks X which window has it (`xname.py`, tabs told apart by a title token). (5) a misspelled `bx bench` name was skipped silently: refused.
Opus 8: r25's start-tab guess let the covered opener claim the window, so the next agent tab raised the opener over his popup (3/3 when the popup's page has no keyboard at handoff). Fixed as proposed: only the tab he starts on (`last`) may claim while none of his windows is known. Harness "agent's popup with a dialog at handoff stays on top of its opener" (with the X oracle).
Results: a8cfd67 fails 4 (the new cases); new build 0 failures in 2 runs (35 checks). Deployed; google-signin bench passes.
