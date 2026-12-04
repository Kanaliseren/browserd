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
