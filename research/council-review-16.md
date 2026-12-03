# Council loop: round 16 (2026-12-03)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD df77188. History: research/council-review-1.md … -15.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the df77188 build (CLI; service binary c92ae94, same daemon code).

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 15 (df77188): a bad `pass` regex fails the probe (`error:`); `bx bench --list`; the updater takes its expected case list from it; README lists secrets in argv as accepted. Verify round 15's results (council-review-15.md "Results"; item 1 there is a decision, not a bug), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc); run it in your sandbox build.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.

## Results
Opus 9.5: if `bx bench --list` failed (a broken case file), `set -e` exited before `reject`, leaving the new Chrome dir behind as "already installed" (fixed: `|| reject`).
Sol 9: a sign-in popup the agent's tab had opened was hidden at handoff (activateTarget raised the opener; keep_front then held it). Fixed: the handoff family starts as the tab plus its popups (by openerId); if one of them is in front it stays, else the opener and then its popups are raised. Harness: "agent's popup stays in front at handoff" and "agent tab -> the popup" (the old code fails the first); 16/16.
