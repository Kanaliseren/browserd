# Bench results (2026-12-03, riz-server, home IP, no proxy)

3 runs per cell, fresh profile per run, 45 s limit. Locale nl-NL, timezone Europe/Amsterdam.
Raw rows: `results/runs.jsonl`. Rerun: `RUNS=3 ./matrix.sh`.

| Engine | CF Turnstile | CF antibot | Meta Ad Library | LinkedIn ads | Google ATC |
|---|---|---|---|---|---|
| **Patchright + Google Chrome, headful (Xvfb)** | **3/3** | **3/3** | 3/3 | 3/3 | 3/3 |
| nodriver + Google Chrome, headful (Xvfb) | 3/3 | 3/3 | 3/3 | 3/3 | 3/3 |
| Camoufox, headful (Xvfb) | 3/3 | 3/3 | 3/3 | 3/3 | 3/3 |
| Camoufox, headless | 3/3 | 3/3 | 3/3 | 3/3 | 3/3 |
| Patchright + Google Chrome, headless | 0/3 | 0/3 | 3/3 | 3/3 | 2/3 |
| nodriver + Google Chrome, headless | 0/3 | 0/3 | 3/3 | 3/3 | 3/3 |
| Playwright + Google Chrome, headful | 0/3 | 0/3 | 3/3 | 3/3 | 3/3 |
| Playwright Chromium, headful | 0/3 | 0/3 | 3/3 | 3/3 | 3/3 |
| Playwright Chromium, headless | 0/3 | 0/3 | 3/3 | 3/3 | 3/3 |

- CF Turnstile = scrapingcourse.com/cloudflare-challenge; CF antibot = scrapingcourse.com/antibot-challenge.
- nowsecure.nl dropped: it now shows a Turnstile with Cloudflare's *test* sitekey ("For testing only"), which always asks for a click, so it measures nothing.
- Persistent profile: second and third visits to CF antibot loaded at the first poll (≤ 2.1 s); no challenge.

## What decides Turnstile here
1. **The CDP `Runtime.enable` leak.** Vanilla Playwright fails even on real headful Chrome. Patchright and nodriver (no `Runtime.enable`) pass. This is the main switch.
2. **Headless.** Patchright/nodriver fail headless: the UA and client hints say `HeadlessChrome`. Headful on Xvfb passes.
3. Not needed on these sites: a GPU (headful Chrome on Xvfb exposes *no* WebGL and still passes), `nl-NL` languages, aged profiles.
- Camoufox (Firefox, C++-level spoofing) passes everything, headless too, but it fakes the GPU ("Apple M1" on Linux) and is beta.

## Real GPU (optional)
The Radeon 780M works for Chrome in Docker with `/dev/dri` (`--use-angle=gl-egl` or Vulkan): WebGL reports `AMD Radeon Graphics (radeonsi)` instead of SwiftShader. Natively it needs `nand` in the `render` group (sudo). Headful + GPU under Xvfb hung in Docker; untested further because no bench site needed it.
