# Council loop: round 29 (2026-12-04)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD ae3ec1f. History: research/council-review-1.md … -28.md ("Results" sections list every fix).

Profile `default` holds Nand's Google sign-in. Do NOT touch it: no `bx start/stop/handoff/ab` on `default`, no service restart, nothing under ~/.local/share/browserd/profiles. To test, run your own `bx serve` from target/release with a throwaway HOME, XDG_RUNTIME_DIR and BX_LIVE_PORT=0 (bench/handoff/run.sh shows how); stop and delete it after. `bx list` and `bx check` on the real service are fine. The running service is the ae3ec1f build.

This loop continues until both reviewers find no real issues. Judge the whole system as Nand will use it, not only the last diff:
- Agents (Claude Code, Codex, T3) follow skill/browser/SKILL.md: is it enough to open any page, stay signed in, hand off checks/logins, use stored logins, without reading source?
- Robustness: concurrent agents on one profile, restarts, crashes, Chrome updates, long-running sessions.
- Security: live view, secrets, local surfaces (documented limits in README are accepted).
- Fix loop for blocking sites (AGENTS.md, bench).
- Minimalism: flag anything over-built.

New since round 28 (ae3ec1f): while a live view is connected the relay also answers agents' `Target.activateTarget`/`Page.bringToFront` with an empty success instead of forwarding them (src/relay.rs `kept_back`); `session_tab` refuses a session with no agent-browser `.target` file; the live view reconnects in place; the skill says passkeys don't work (Bluetooth range). Verify round 28's results (council-review-28.md "Results"), then look for anything still real across the whole system.

Handoff changes are covered by bench/handoff/run.sh (sandbox service, real keypresses over x11vnc; it builds first); run it.

Reply ≤ 40 lines: score out of 10 on top, then only real issues (file:line, why, concrete repro or reasoning, fix), most severe first. Say "no real issues" if that's the case. No nits unless they're cheap and clearly worth it.


## Results
Astra 8: (1) `bx check/handoff -s` called a real session a typo when the agent set AGENT_BROWSER_NAMESPACE (state under `namespaces/<ns>/run/`) or had no XDG_RUNTIME_DIR: bx now runs agent-browser with its own socket dir (`<run dir>/ab`) and no namespace, and looks for `.target` there; harness case (fails on ae3ec1f). (2) a tab switch held back during a live view left a link's new tab (same window as its opener) hidden while the agent believed it in front; probe: agent-browser sends `Page.bringToFront` only for `tab <ref>`, and ignores an error reply, going on with that tab. Now: the relay refuses it with the retry error and sends the last refused switch to Chrome just before that agent's next message once he stops watching, dropping Chrome's reply. Harness: C's switches during typing leave his window on top, and C's next command afterwards sees its link tab visible (ae3ec1f: "hidden"). (3) the tab-switch oracle passed on an empty or unrelated title: his window is titled his-page and must be the top one. (4) scratch profiles piled up: AGENTS.md deletes them after `bx stop`.
Opus 8: (1) a new agent tab during a live view takes the X keyboard until the snap-back, eating his keys: while watched, `own_window` also sets `background: true` (the page still renders). Harness: he types 216 characters while another agent opens tabs in parallel (ae3ec1f: 46 tabs, "234" lost). (2) a live view left open in a hidden browser tab held back every agent's clicks until the TTL: live.html disconnects while hidden and reconnects when shown (ignoring a replaced connection's late events). (3) scratch profiles: as Astra (4).
Results: ae3ec1f fails 3; new build 0 failures in 2 runs. Deployed; google-signin bench passes.
