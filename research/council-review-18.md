# Council loop: round 18 (2026-12-03)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD 7977015. History: research/council-review-1.md … -17.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the 7977015 build (CLI; service binary c92ae94, same daemon code).

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 17 (c23e7c2, 7977015): the handoff family follows only popups (children in their own window), not new-tab links; safe secret fill recipe in the skill; live-view hint points at + in the tab bar. Verify round 17's results (council-review-17.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc); run it in your sandbox build.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.

## Results
Opus 9: the sweep re-adopted the agent's new-tab link on its first tick (known at start, opener in the family), so closing the agent's tab didn't cancel the handoff and put Nand on the Terms tab. Fixed: the sweep adopts only tabs created since the handoff began. Harness: "closing it cancels, though its new-tab link is still open" (fails on 7977015); 18/18.
Sol 9: the same re-adopted new-tab link as Opus (fixed in 59dbc38, with the harness close step Sol suggested).
