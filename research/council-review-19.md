# Council loop: round 19 (2026-12-03)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD 3db2e3a. History: research/council-review-1.md … -18.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the 59dbc38 build (CLI; service binary c92ae94, same daemon code).

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 18 (59dbc38): the keep_front sweep adopts only tabs created during the handoff (an agent's earlier new-tab link stays out); harness checks that closing the agent's tab cancels the handoff while that link is open. Verify round 18's results (council-review-18.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc); run it in your sandbox build.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.

## Results
Sol 9: (1) a done/cancelled handoff's focus task kept running up to 500 ms and pulled the screen back (5/5 in Sol's sandbox). Fixed: each handoff has an `active` flag, cleared the moment it ends (done, cancel, expiry, replaced, browser closed); the focus task checks it before every activation and exits within 50 ms. Harness: "a cancelled handoff no longer takes the screen" (fails 2/2 on 3db2e3a, passes 2/2). (2) the sweep could prune a tab the event loop adopted after its snapshot, dropping it for good. Fixed: only tabs that were in the family before the snapshot are pruned.
Opus 9.5: no real issues; extra sandbox checks passed (address bar typing, slow ctrl+T, a confirm() dialog). Optional: the sweep judged new tabs by opener only, so a ctrl+T tab it saw before the event handler (lagged events or a lock race) became an intruder for good. Applied: one `Front::is_his` (opener in the family, or starts on the new-tab page) for both.
