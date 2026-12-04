# Council loop: round 24 (2026-12-04)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD 68bbf90. History: research/council-review-1.md … -23.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the 68bbf90 build.

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 23 (68bbf90): `x_focus` resolves to the top-level window and its WM_TRANSIENT_FOR owner (file picker); an X window is learned as his only from two consecutive ticks and never replaces the one a Chrome window already has; handoff is refused when the live-view address is unknown; harness cases for the picker and 10 agent windows' dialogs. Verify round 23's results (council-review-23.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc; it builds first); run it.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.



## Results
Sol: run stopped by the provider's content filter before scoring; its last note (a cached tailnet address outlives a later outage) is accepted. Astra took the seat.
Opus 8 / Astra 8 (same top finding): on an agent's sign-in popup handoff the opener is never learned (the popup covers it), so the "new window of his" guess gave another agent's dialog window to the opener and "first learned stays" made it permanent: his keys went to that dialog (2/2). Fixed: only tabs he opened during the handoff can claim an unknown window, guesses are marked and page focus replaces them. Harness "agent's popup handoff: another agent's dialog -> his keys stay in the popup" (fails on 68bbf90).
Astra also: (2) an empty Tailscale DNSName (before the netmap) was cached, giving https://:8446 links: now only a non-empty name is kept. (3) an agent tab opening over his file picker sent the keyboard to the picker's parent: the sweep remembers his open dialog (focused top-level window transient for his) and after snapping back raises it and gives it the keyboard (ConfigureWindow + SetInputFocus); the picker case now opens an agent tab mid-pick (fails on 68bbf90). (4) `bx check -s` started Chrome on a stopped profile: session lookup now reads `/list` and refuses a stopped profile; harness case. (5) an empty TOTP seed gave a code: refused (checked in a throwaway HOME).
Results: 68bbf90 fails 9 (picker, then the open picker eats later keys; check -s; popup dialog); new build 0 failures in 3 runs (32 checks). Deployed; google-signin bench passes.
