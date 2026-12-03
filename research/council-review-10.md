# Council loop: round 10 (2026-12-03)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD (see `git log`; round 9 fixes are 7a7a34f and the commit after it). History and what each round fixed: research/council-review-1.md … council-review-3.md (round 3: Sol 7.5, Opus 8, Fable 7.5; its "Results" section lists every fix since).

Nand is signing into Google on profile `default` right now through a live view. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, build a `cp -r` copy under /tmp and run your own `bx serve` there with its own XDG_RUNTIME_DIR, HOME-relative dirs and BX_LIVE_PORT; stop and delete it after. `bx list` and `bx check` on the real service are fine.

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.

Round 9 findings and fixes: "Results" in research/council-review-9.md. Verify those fixes hold, then look for anything still real. Note the running service is still the pre-4197e09 build until Nand finishes signing in; test new code only in your sandbox.




Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc); run it in your sandbox build.


## Results
Sol 8: (1) an existing tab another agent selects wasn't caught until the poll (no CDP event exists; sweep now 0.15 s, documented; harness covers it); (2) a cancelled focus check could leave a tab attached forever (fixed: Cdp::eval runs attach/eval/detach in its own task, so every caller is cancellation-safe); (3) bare `bx handoff` had no tab to protect (fixed: -s or --url required). bench/handoff/run.sh: 11 checks pass.
Opus 8: background tabs don't render (rAF stalls, agent-browser `screenshot` times out, clicks ~5 s), and during a handoff every other agent is in the background. `tab keep live` fixes rendering but makes the tab report visible + focused, which would blind keep_front for an agent's handoff tab, so it's banned in the skill. Added `bx shot -s <session> <png>`: raw Page.captureScreenshot on the session's tab, works in the background (3.8 s first, 0.09 s after). Skill explains background behavior. Harness front detection prefers the focused visible tab.
