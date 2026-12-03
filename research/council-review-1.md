# Council: code review round 1 (2026-12-03)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), commit HEAD.

Context: research/council-brief.md (design round) and bench/RESULTS.md (new finding: timezone + automation flags decide Cloudflare; Runtime.enable doesn't on these sites, so agents drive our Chrome with Vercel `agent-browser --cdp`). Nand chose: Rust, noVNC live view (x11vnc + novnc installed), one shared `default` profile, agents may see logins (plain 0600 files are fine; he wants reliability over secrecy), sudo available on request.

The service is installed and running (`systemctl --user status browserd`, `bx list`). You may run read-only commands, `bx list`, `bx check`, and `cargo check`/`cargo clippy` in a copy (`cp -r` to /tmp) — do not restart the service, stop browsers, or touch ~/.local/share/browserd/profiles.

Review: src/*.rs, assets/live.html, ops/*, skill/browser/SKILL.md, sites/, AGENTS.md, README.md.
Focus, in order:
1. Correctness bugs (locking, process lifetime, idle reaper, handoff/wait, profile corruption, cookie flush, display/port races, error paths).
2. Reliability for "agents open any page and stay signed in" (what will break first in real use).
3. Security of the live-view link and control socket given a tailnet-only exposure.
4. Does the skill tell an agent exactly what to do? Anything wrong or missing?
5. Scope: anything over-built that should go.

Reply ≤ 50 lines: a score out of 10 on top, then numbered findings (file:line, why it matters, fix), most severe first. Only real issues; no style nits.
