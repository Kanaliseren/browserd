# Council: code review round 3 (2026-12-03)

Read-only. Edit nothing. Repo: /home/nand/agent-browser (GitHub Kanaliseren/browserd), HEAD 48a88db. Earlier briefs: research/council-review-1.md (Opus 6.5, Fable 6, Sol 5) and research/council-review-2.md (Sol 7, Opus 7.5, Fable 7).

What changed in round 2 (`git show 48a88db`):
- x11vnc: `-rfbportv6 -1` (with `-no6` it still listened on [::]:5900 without a password; now verified: no TCP listener, VNC reachable only through the 0700 unix socket via the websocket bridge).
- Handoff ids: `bx handoff` returns `id`; `bx wait --id`, `bx handoff --cancel --id`; the conflict check runs before activating any tab.
- Live view: a proxied request (x-forwarded-for) must carry a Tailscale-User-Login matching the owner; headerless is allowed only when not proxied.
- Shutdown admission rechecked under the slot lock; 3 s timeout per tab eval; live tokens pruned; names validated in every handler; 404 instead of panic.
- DevTools ws URL read from Chrome's own stderr log after the launch offset (no port race); the log is appended.
- Secrets: per-secret file lock, unique 0600 temp file, rename.
- Updater: versioned builds in ~/.local/opt/chrome-versions with a symlink, benched before the swap, never restarts the service.
- `bx ab` passes agent-browser `--idle-timeout 10m`.
- Skill: `open <url>` first; `tab new <url>` after `tab_gone`; handoff ids.

Verified: `bx bench --runs 3` 7/7 cases 3/3; e2e handoff → wrong-login 403 → wait pending → Done → wait done → link 404; cancel; unknown id → none; second agent's handoff refused.

Declined on purpose (scope): secrets on argv; CDP/X auth against other local users (documented); one window per agent; GPU.

You may run read-only commands, `bx list`, `bx check`, and build/test in a `cp -r` copy under /tmp. Do not restart the service, stop browsers, or touch ~/.local/share/browserd/profiles.

Reply ≤ 40 lines: score out of 10 on top, then only remaining real issues (file:line, why, fix), most severe first, and say which round-2 findings you consider still open.

## Results
Scores at 48a88db: Sol 7.5, Opus 8, Fable 7.5 (Fable: ~8 on the fixed tree).

Fixed after round 3:
- Launch and stop run in their own tasks: a client that disconnects can no longer SIGKILL Chrome mid-launch or mid-close (Fable).
- DevTools URL read from Chrome's own stderr pipe, not a shared log; `bx ab` connects to that ws URL (Sol, Opus).
- CDP: eval timeout inside, always detaches; reply slots removed on drop; calls fail at once once the socket closes; `bx check` on a dead Chrome fails in ms, not 20 s (all three, Fable).
- Handoff: ambiguous URL match refused; recorded only after setup; fresh x11vnc per handoff and a TTL deadline on the viewer bridge; cancel needs `--id`, never launches, reports `none`; id independent of the link token (Sol, Opus).
- `bx wait` final scan fits its timeout (timeout/4, max 10 s) (Sol, Fable).
- Tailscale status cached and bounded, looked up outside the slot lock (Sol, Opus).
- Idle: only bx calls and attached CDP sessions count; a ticking title no longer keeps Chrome up (Fable).
- No phantom slots from wait/stop/check; data dir 0700; Chrome log restarts past 5 MB; secret temp files random and cleaned up (Opus).
- Updater: version sanity check; keeps builds a running Chrome uses (Sol, Opus, Fable).

Verified: bench 7/7 at 3/3; e2e handoff/cancel/ambiguity/viewer teardown; interrupted `bx start` still launches; dead Chrome → `bx check` fails in 4 ms; `bx wait --timeout 5` returns in 4 s.
