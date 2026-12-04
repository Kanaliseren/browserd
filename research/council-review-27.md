# Council loop: round 27 (2026-12-04)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD a79e0b4. History: research/council-review-1.md … -26.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the a79e0b4 build.

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 26 (a79e0b4): `bring_front` restores an agent's open Chrome dialog; only the start tab he lands on may claim a window before any is known; handoff requires a running browser; BX_LIVE_URL trailing slash; bench rejects unknown names; the harness checks the front window with X (front.mjs + xname.py) when no page has the keyboard. Verify round 26's results (council-review-26.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc; it builds first); run it.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.






## Results
Astra 8: (1) an agent's picker covered by another agent's window still lost the keyboard at handoff: after raising the window, `bring_front` now finds that window's shown Chrome dialog (`x_dialog_of`: root children whose WM_TRANSIENT_FOR is it) and raises it; the harness picker-at-handoff case now covers it with another agent's tab (fails on a79e0b4). (2) a repeated handoff reported the full TTL: replies carry `expires_s`, the time left. (3) the live view's Send cleared the text while disconnected: kept, with a note. (4) `./google-signin` slipped past the bench name check: names are checked against all case files. (5) the harness needed Tailscale: it sets BX_LIVE_URL.
Opus 7: another agent's click raises its window (Chrome does that for a synthetic mouse press), so characters Nand typed in the ~0.15 s before the snap-back landed in that page (4/4, 2-4 chars; his address bar too). Fixed as proposed: while a live view is connected (`Relay.watched`, counted by `pump`), the relay answers agents' mouse presses and touch starts with a CDP error ("Nand is typing in a handoff ... retry in a minute"); skill and README say so. Harness: `viewer.mjs` (a live-view client), keys.py `slow:`; "another agent's clicks while he types are refused; no key leaks" (a79e0b4: "abcd" leaked into the other agent's field). The service log now prints the real live port.
Results: a79e0b4 fails 2; new build 0 failures in 2 runs. Deployed; google-signin bench passes.
