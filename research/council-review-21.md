# Council loop: round 21 (2026-12-04)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD a51163b. History: research/council-review-1.md … -20.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the a51163b build (CLI; service binary c92ae94, same daemon code).

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 20 (91306c7, a51163b): `Front::adopt` shared by the event handler and the sweep; the sweep treats "none of his tabs has focus" as a takeover only if another tab holds focus (address bar / Chrome UI is left alone); keys.py combos and "pause", harness check "switch to his other tab, then type in its address bar". Verify round 20's results (council-review-20.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc); run it in your sandbox build.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.

## Results
Sol 9: switching tabs and then sitting in the address bar left `last` on the old tab, so another agent's new tab made the service restore the old one. Fixed: with no page focused, his tab is the visible one of his in `last`'s window (a window shows only its selected tab). Harness: "an agent's tab while he types in his other tab's address bar" (fails on a51163b, passes twice; 21/21).
Opus 8.5: an agent's tab showing an alert kept the screen (a dialog holds the keyboard, so no page has focus, which a51163b read as Nand's address bar). Opus's guess (the tab can't answer) was wrong: the tab answers `["visible", false]`; the tell is that none of his tabs is showing. Fixed: with no page focused, it's a takeover if another tab has focus or none of his tabs is visible; a tab that doesn't answer counts as showing without focus. Harness: front.mjs `alert` (on focus) and `activate`; "a tab whose alert holds the keyboard takes the screen -> back to his", "his address bar while another tab hangs"; the harness now builds before running (stale-binary note). 23/23 twice.
