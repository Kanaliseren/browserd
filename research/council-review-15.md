# Council loop: round 15 (2026-12-03)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD e2936e7. History: research/council-review-1.md … -14.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the e2936e7 build (CLI; service binary c92ae94, same daemon code).

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 14 (e2936e7): bench probe errors are reported as `error:`; the updater requires a result for every fresh case on both builds; every agent-browser session name is profile-prefixed, `default` included; the handoff harness requires agent actions to succeed. Verify round 14's fixes (council-review-14.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc); run it in your sandbox build.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.

## Results
Opus 9.5: no real issues; round 14 fixes verified (harness `must`, bench `error:` on unresolvable cases on both paths, updater rejection and case set, prefixed sessions).
Sol 8.5: (1) stored logins pass through `bx`/agent-browser argv, readable in /proc by local users: declined, Nand accepted agents seeing logins; now listed in README's known limits. (2) a bad `pass` regex was swallowed as `wait` (fixed: the regex is built outside the probe's `try`, so it fails as `error:`, which blocks the updater). (3) the updater's `grep -L '^profile'` disagreed with the TOML loader on indented/quoted keys (fixed: `bx bench --fresh --list` prints the loader's case list, which the updater requires).
