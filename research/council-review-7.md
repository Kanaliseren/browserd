# Council loop: round 7 (2026-12-03)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD (see `git log`; round 6 fixes are 8a1e71c and the commit after it). History and what each round fixed: research/council-review-1.md … council-review-3.md (round 3: Sol 7.5, Opus 8, Fable 7.5; its "Results" section lists every fix since).

Nand is signing into Google on profile `default` right now through a live view. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, build a `cp -r` copy under /tmp and run your own `bx serve` there with its own XDG_RUNTIME_DIR, HOME-relative dirs and BX_LIVE_PORT; stop and delete it after. `bx list` and `bx check` on the real service are fine.

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.

Round 6 findings and fixes: "Results" in research/council-review-6.md. Verify those fixes hold, then look for anything still real. Note the running service is still the pre-4197e09 build until Nand finishes signing in; test new code only in your sandbox.



## Results
Sol 7.5: a second window could hold the keyboard while the handoff tab stayed visible (fixed: "in front" = visible and document.hasFocus(); activateTarget restores focus, tested); `data://` payload leaked through origin() (fixed: host only for http/https, else the scheme); updater accepted a 1/3 → 0/3 case (fixed: every case the current build passes must pass at least once).
Opus 8: another agent's new tab could cover Nand's sign-in popup (fixed: any new tab that isn't his raises the one he was last on, also when his popup still has focus; ctrl+T, click-back and popup scenarios tested); `user:password@` leaked through origin() (fixed: host after the last `@`); skill: a subagent returns link, id and session name.
