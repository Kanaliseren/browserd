# Council brief: agent-browser design (2026-12-03)

Read-only review. Do not edit files in this repo or in /home/nand/cloud-browser. Reply with your answer only.

## Goal
Every agent on riz-server (Claude Code, Codex, T3 Code threads; headless Linux, 16 cores, 30 GB, AMD 780M iGPU, home IP in NL, Tailscale) can open any page Nand wants, stay signed in, and reuse credentials he gives. Nand wants: **easy for agents, robust, and fixable later**: when he finds a site that blocks, he hands the URL to a new agent, it gets added to the benchmark, and the engine/config is fixed until the bench passes again.

## Measured (see bench/RESULTS.md, research/vendors.md)
- Patchright + real Google Chrome 158 headful on Xvfb: 15/15 on Cloudflare Turnstile, CF antibot, Meta Ad Library, LinkedIn ad library, Google Ads Transparency. nodriver headful and Camoufox same.
- Vanilla Playwright (CDP `Runtime.enable` leak) fails Cloudflare even on headful real Chrome. Headless (UA `HeadlessChrome`) fails Cloudflare even with Patchright.
- Persistent profile: revisits skip the challenge.
- No GPU needed so far; iGPU works in Docker via /dev/dri if ever needed.

## Prior art on this machine
/home/nand/cloud-browser: Rust sidecar with a raw CDP client (no Runtime.enable; DOM reads in an isolated world, trusted CDP input), CDP screencast to a canvas with touch/keys back over a WebSocket, Chrome headful under Xvfb. Read GOAL.md, PROGRESS.md, sidecar/src.

## Nand's new inputs
- Asked whether Browserbase **Stagehand** (MIT, TS/Python/Go, act/extract/observe, runs on local Chromium, v4 does its own CDP) or **browse CLI** (`npm i -g browse`, built on Stagehand, fetch/search/browse, local Chrome or Browserbase cloud, contexts for persistence, `bb skills`) would help, or replace building our own. Also whether Claude Code already has this (it has `--chrome` "Claude in Chrome", which drives a desktop Chrome via extension; riz-server has no desktop).
- TypeScript is fine; **Rust is better if it fits**.
- Human checks: hand to Nand through a live-view link (automated CAPTCHA solving is out of scope for this design).

## Draft decisions (my defaults)
1. Engine: Patchright (Node) + Google Chrome headful on Xvfb; Camoufox only if a site needs it.
2. Runs as one user systemd service on the host (not Docker).
3. One persistent profile per site/account, one session at a time, max 4 browsers, idle close 10 min.
4. Live view: CDP screencast to a web page with input, Tailscale-only, one-time link expiring in 15 min.
5. Agent interface: `ab` CLI (open, snapshot, click, type, screenshot, handoff, `ab connect` for Patchright scripts) + one skill for Claude and Codex; MCP optional.
6. Credentials: given via T3 `request_secret` (file), encrypted at rest with a 600 key file; agents fill by reference (`--secret meta.password`) and never see values.
7. Human check: agent pauses, sends Nand the live-view link, waits.
8. Locale nl-NL, Europe/Amsterdam.
9. A real login flow to bench: Nand picks.

## Questions for you
A. Build vs adopt: should we use Stagehand / browse CLI (or agent-browser-like CLIs such as Vercel's `agent-browser`, Playwright MCP) as the agent-facing layer on top of our stealth Chrome, or build our own thin CLI? Check whether Stagehand v4's CDP layer calls `Runtime.enable` (that alone fails Cloudflare per our bench) — cite source files if you can.
B. Rust vs TypeScript for the daemon + CLI, given the cloud-browser Rust CDP code exists and Patchright is Node/Python only. Recommend one architecture concretely (what process talks CDP, what the CLI is, how agents run scripts).
C. The "fixable later" loop: how should a new site become a bench case and a regression test with minimal ceremony? What should the repo layout be?
D. Anything wrong, missing, or over-built in decisions 1–9? Keep scope minimal (YAGNI).
E. What, if anything, does Nand still need to provide?

Answer in ≤ 60 lines, numbered to match, with a one-line verdict on top.
