# Council loop: round 25 (2026-12-04)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD 1bf245e. History: research/council-review-1.md … -24.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the 1bf245e build.

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 24 (1bf245e): unknown X windows are guessed only for tabs he opened during the handoff, and page focus replaces guesses; his open Chrome dialog (file picker) is raised and refocused after a snap-back (`x_raise`); empty tailnet names aren't cached; `bx check -s`/`handoff -s` never start a stopped profile; empty TOTP seeds are refused. Verify round 24's results (council-review-24.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc; it builds first); run it.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.




## Results
Sol: stopped by the provider's content filter again, after two findings: (1) the file picker still lost the keyboard when another agent selected an existing tab (`bx ab -- tab`); (2) an otpauth URI with period=0 panicked `bx totp` (division by zero).
Opus 8: (1) same as Sol (1): the sweep recomputed `dialog` on the tick where the agent's window held the keyboard, clearing it right before the snap-back, so `activateTarget` buried the picker under his window (3/3). Fixed as both proposed: `dialog` changes only while the keyboard is in a window of his. Harness: the picker case now also has another agent select a tab mid-pick (fails on 1bf245e). (2) a start tab whose page never had focus (passkey or auth prompt) is never learned: start tabs may claim a window while none of his is known. (3) `session_tab` failed while a slot was briefly busy: retries `/list` for 2 s.
Sol (2) fixed: TOTP needs a non-empty secret, period > 0 and 6-8 digits (checked: period=0 refused).
Results: 1bf245e fails 3 (picker, then the hidden picker eats keys); new build 0 failures in 3 runs. Deployed; google-signin bench passes.
