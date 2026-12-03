# Council loop: round 13 (2026-12-03)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD 515b27c. History: research/council-review-1.md … -12.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the 515b27c build.

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 12 (eb71186, 515b27c): the relay (src/relay.rs) now checks path, Origin and Host, bounds handshakes and message size, and owns its connections; `bx bench` drives cases through agent-browser and the relay (src/bench.rs); agent-browser session names are scoped by profile (src/main.rs `ab_session`). Verify round 12's fixes (council-review-12.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc); run it in your sandbox build.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.

## Results
Sol 8: the updater unit's PATH lacked agent-browser, so the agent-path bench errored on both builds and promotion could still pass (fixed: pnpm bin on the unit's PATH, the script exits without agent-browser and rejects any bench run with `error:`; checked under the unit's PATH via systemd-run); `p--a` + `web-1` collided with `p` + `a--web-1` (fixed: length-prefixed `p<len>-<profile>-<session>`, repro now gets two tabs).
Opus 9: one accept error (e.g. out of file handles) ended the relay for good while Chrome looked alive (fixed: accept errors back off 100 ms and retry; LimitNOFILE=65536 in the unit); the handoff harness left agent-browser daemons running (fixed: cleanup runs `agent-browser close --all` in the sandbox's runtime dir, which never sees real sessions).
