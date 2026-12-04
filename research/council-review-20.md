# Council loop: round 20 (2026-12-03)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD 57932ac. History: research/council-review-1.md … -19.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the 57932ac build (CLI; service binary c92ae94, same daemon code).

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 19 (d3d867b, 57932ac): each handoff has an `active` flag cleared the moment it ends, which keep_front checks before every activation; the sweep only prunes tabs that were in the family before its snapshot; `Front::is_his` is shared by the event handler and the sweep; harness check "a cancelled handoff no longer takes the screen" (bench/handoff/front.mjs `activate`). Verify round 19's results (council-review-19.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc); run it in your sandbox build.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.

## Results
Opus 9.5: round 19 holds (harness 19/19 twice). Cheap fix applied: a ctrl+T tab the sweep adopted first never became `last`, so Nand was pulled back from it; event handler and sweep now share `Front::adopt` (family + last).
Sol 9: switching to his other tab and pausing after ctrl+L snapped back (no page has focus while the address bar does, which the sweep read as a takeover). Fixed: when none of his tabs has focus, it is a takeover only if another tab has it; with no page focused he is in Chrome's UI and the screen is left alone. Harness: keys.py takes any combo and "pause"; "switch to his other tab, then type in its address bar" (fails on 91306c7, passes twice).
