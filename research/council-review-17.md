# Council loop: round 17 (2026-12-03)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD cd98c0b. History: research/council-review-1.md … -16.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the cd98c0b build (CLI; service binary c92ae94, same daemon code).

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 16 (ac3d2e6, cd98c0b): the updater rejects when `bx bench --list` fails; a handoff keeps an agent's already-open popup in front (src/daemon.rs `lineage`, `bring_front`; `keep_front` starts from that family). Verify round 16's results (council-review-16.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc); run it in your sandbox build.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.

## Results
Opus 9: cd98c0b treated every tab the agent's tab opened as a popup, so after another agent took the screen a handoff started Nand on the agent's Terms tab (new-tab link). Fixed: only children in a different window than their opener count (popups get their own window; target=_blank tabs share the opener's; window-based, so COOP's `canAccessOpener: false` doesn't matter). Harness: "handoff lands on the agent's page, not its new-tab link" (fails on cd98c0b), and the popup case now also has another agent take the screen first; 17/17.
Sol 9: (1) the documented secret fill passed option-like values (`--json`) to agent-browser as flags and cleared the field, and a failed lookup filled "" (fixed: skill uses `v=$(bx secret get …) && bx ab … fill @e5 -- "$v"`; checked `--`, `--json`, `-x y` fill literally). (2) the live view suggested ctrl+T, which a desktop browser keeps for itself (fixed: hint points at + in the tab bar; Mac Safari passes ctrl+T through, as the harness's RFB keys do).
