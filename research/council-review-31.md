# Council loop: round 31 (2026-12-04)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD d1de166. History: research/council-review-1.md … -30.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the d1de166 build.

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 30 (d1de166): live.html pauses after 2 min without input as well as while hidden, and only its current connection marks itself live; the live pump pings every 20 s and ends after 60 s of client silence (src/daemon.rs `pump`); `run_dir` falls back to /run/user/<uid>; `bx ab` refuses `--namespace`; a replayed tab switch's reply is matched by id. Verify round 30's results (council-review-30.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc; it builds first); run it.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.


## Results
Sol 8: (1) a `namespace` in agent-browser's config.json (and a forwarded `--session`) hid sessions from check/handoff: bx now pins AGENT_BROWSER_NAMESPACE=bx (the variable beats the config file, probed) and refuses options it owns. (2) check/handoff/shot queued a `tab list` behind the session's running command (7.5 s behind a `wait`): `session_tab` reads the session's `.target` file (agent-browser updates its targetId on every switch, probed) and checks it against `Target.getTargets`; no agent-browser call. (3) the option guard refused fill values like `--namespace=x`: only arguments before agent-browser's own `--` are checked.
Opus 8: agent-browser's core skill tells agents to pass `--session` and `--restore`; a second `--session` broke handoff, and `--restore` saved the whole profile's cookies in plaintext under ~/.agent-browser/sessions for 30 days. `bx ab` refuses --session, --namespace, --cdp, --auto-connect, --restore, --session-name, --state, --no-pin-tab (and `=` forms) and clears their variables (AGENT_BROWSER_SESSION, _SESSION_NAME, _RESTORE, _RESTORE_SAVE, _STATE, _CDP, _AUTO_CONNECT, _PROVIDER); the skill says so. Harness cases for each.

Results: d1de166 fails 14 (the new cases, plus later cases once its sessions land in the config namespace); new build 0 failures in 2 runs. Deployed; google-signin bench passes.

Loop stopped here (Nand, via thread "Slow Agent Progress Check"): scores have plateaued around 8 since round 23 and the findings are rare live-view races. Next: real use on Meta Ads Manager, LinkedIn and a Google service, then one pass that deletes handoff/focus code toward a single rule (while Nand is in a live view, other agents' commands on that profile wait).
