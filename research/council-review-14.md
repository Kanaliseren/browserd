# Council loop: round 14 (2026-12-03)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD c92ae94. History: research/council-review-1.md … -13.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the c92ae94 build.

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 13 (14664f6, c92ae94): the updater benches through agent-browser and rejects errored runs (ops/update-chrome.sh, .service); length-prefixed per-profile session names (src/main.rs `ab_session`); the relay retries accept errors; LimitNOFILE; the harness closes its agent-browser sessions. Verify round 13's fixes (council-review-13.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc); run it in your sandbox build.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.

## Results
Opus 9.5: no real issues; round 13 fixes verified (updater PATH and error rejection, session names, relay accept retry, LimitNOFILE live, harness cleanup sandbox-only). Noted, not changed: leftover `bench-*` lock/target files in agent-browser's runtime dir (tiny, cleared at reboot).
Sol 8: probe errors read as `wait` and the updater compared only the rows that printed (fixed: the bench reports `error: …` when a run's last probe failed, which the updater rejects, and the updater requires a result for every fresh case on both builds); `default` sessions were unprefixed, so a hand-made `p1-a-web-1` on default met `a` + `web-1` (fixed: every profile is length-prefixed); the harness could pass when an agent action failed (fixed: agent actions must succeed; this caught `example.info`, which doesn't resolve, now example.org/info). Harness 14/14, fresh bench 7/7.
