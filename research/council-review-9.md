# Council loop: round 9 (2026-12-03)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD (see `git log`; round 8 fixes are 955aea4 and the commit after it). History and what each round fixed: research/council-review-1.md … council-review-3.md (round 3: Sol 7.5, Opus 8, Fable 7.5; its "Results" section lists every fix since).

Nand is signing into Google on profile `default` right now through a live view. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, build a `cp -r` copy under /tmp and run your own `bx serve` there with its own XDG_RUNTIME_DIR, HOME-relative dirs and BX_LIVE_PORT; stop and delete it after. `bx list` and `bx check` on the real service are fine.

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.

Round 8 findings and fixes: "Results" in research/council-review-8.md. Verify those fixes hold, then look for anything still real. Note the running service is still the pre-4197e09 build until Nand finishes signing in; test new code only in your sandbox.




Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc); run it in your sandbox build.

## Results
Sol 7.5: (1) busy renderer delayed the refocus ~0.4 s (fixed: keep_front split into an event loop that answers targetCreated at once and a 0.3 s sweep whose focus checks run concurrently, 0.3 s bound); (2) closing the last handoff tab left the handoff pending with a live link (fixed: it cancels and disconnects the viewer; tested); (3) credentials in argv via `$(…)` are visible in /proc — declined again: only local users can read /proc, accepted in README; (4) a rollback could delete a version dir in use (fixed: an existing version dir is reused, never replaced, and only a dir the updater created is removed); (5) leak check counted unrelated segments (fixed: only segments created by the test's own x11vnc). bench/handoff/run.sh: 9 checks pass.
Opus 8.5: bench/handoff/run.sh shared the real HOME/profiles and a fixed live port, so concurrent runs collided (fixed: throwaway HOME, OS-picked port; two concurrent runs both pass 9/9). Live page now says "Use ctrl+T: clicking an older tab snaps back" (by design: CDP can't tell his click on an old tab from an agent's).
