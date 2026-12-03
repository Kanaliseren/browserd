# Council loop: round 11 (2026-12-03)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD (see `git log`; round 10 fixes are f1694e5 and the commit after it). History and what each round fixed: research/council-review-1.md … council-review-3.md (round 3: Sol 7.5, Opus 8, Fable 7.5; its "Results" section lists every fix since).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, build a `cp -r` copy under /tmp and run your own `bx serve` there with its own XDG_RUNTIME_DIR, HOME-relative dirs and BX_LIVE_PORT; stop and delete it after. `bx list` and `bx check` on the real service are fine.

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.

Round 10 findings and fixes: "Results" in research/council-review-10.md. Verify those fixes hold, then look for anything still real. Note the running service is still the pre-4197e09 build until Nand finishes signing in; test new code only in your sandbox.




Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc); run it in your sandbox build.



## Results
Sol 8: `bx shot` files were 0644 at a fixed /tmp path (fixed: create_new 0600, skill suggests a per-session name); a mistyped session resolved to the shared blank tab and reserved the handoff (fixed: session_tab refuses a blank/new-tab page with a "typo?" hint); bare `bx handoff` started Chrome before rejecting (fixed: rejected in the CLI and before with_live in the daemon). Harness: 13 checks pass.
Opus 8: `bx shot` timed out on background tabs (no frames in the shared window), and the harness overwrite check passed via that timeout. Fixed in a2e6dbc: `bx ab` goes through a CDP relay in the service that opens each agent tab in its own window (covered windows still render on Xvfb), and `bx shot` creates its file before capturing; the harness now times both.
