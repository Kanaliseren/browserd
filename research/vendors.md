# Agent-browser vendor & stealth research

Researched 2026-12-03. Every claim cites the URL it came from. "n/s" means the primary source does not say.
Anything not from a primary source is marked **(3rd-party)**.

## A. Hosted products

| Product | Engine / mode | Live view | Profiles / persistence | Human checks |
|---|---|---|---|---|
| **Browserbase** | Standard sessions run on Linux. "Verified" (Scale plan) is "a purpose-built Chromium browser with real browser fingerprints", defaults to Windows OS, and partners recognise it [1] | Iframe `debuggerFullscreenUrl`, one URL per tab. Read-only is done client-side with `pointer-events:none`. Iframe posts `browserbase-disconnected`. Transport n/s [2] | Contexts store the **whole Chromium user-data-dir** (cookies, localStorage, IndexedDB, SW caches, prefs/HSTS), not HTTP cache or sessionStorage. Encrypted at rest. `persist:true/false`. One context per site+login; don't run concurrent sessions on one context [3] | CAPTCHA solving **on by default**. Emits console messages `browserbase-solving-started/finished/errored`. Docs advise: "Bring in a human only when no solve is active and the page is still blocked" [4]. Web Bot Auth signatures in beta [1] |
| **Browser Use Cloud** | "hardened Chromium fork with stealth enabled by default". Canvas/WebGL/fonts/navigator randomised per session. Window size fixed because "resizing makes a browser easier to detect" [5] | "Live preview" for active browsers. Transport n/s [5][6] | Profile = cookies (incl. httpOnly) + localStorage. US: concurrent browsers live-sync in about 1s. EU: saved on stop. "one profile per end user" [6] | Solves CAPTCHAs automatically. Residential proxies on by default [5] |
| **Steel (steel-browser, OSS)** | Chrome via puppeteer-core 23.6 + CDP. Headless is an env flag (`CHROME_HEADLESS`). Drops `--enable-automation` [7][8] | **CDP `Page.startScreencast`** (JPEG) relayed over WebSocket to a `/ui` page (`page-screencast.ts`, `live-session-streamer.ejs`). Debug ports are unauthenticated: "Don't expose them" [7][9] | `userDataDir` (default tmp). A context service reads cookies, localStorage, sessionStorage and IndexedDB **straight from the LevelDB files** in the user-data-dir [9] | Not mentioned. Fingerprints come from Apify **fingerprint-generator / fingerprint-injector** 2.1.82 [8] |
| **Hyperbrowser** | Engine n/s. CDP WebSocket. `useStealth` (basic) and `useUltraStealth` (enterprise only). "most effective when combined with proxies" [10][11] | `liveUrl` for real-time view. Transport n/s [10] | Profiles: "Persist browser state across sessions" [11] | CAPTCHA solving is a session parameter [10] |
| **Anchor Browser** | "specialized Chrome browser environment". **Headful by default**. Extra stealth (Growth plan) requires a proxy, disables console events by default, and has an optional **warm-up** (loads the homepage first so the cookie jar looks real, plus search referer; LinkedIn only) [12][13] | Iframe `live_view_url`. Headful view shows full Chrome incl. address bar. Screenshot names hint **VNC for headful, CDP for headless** (inference). **Scoped tokens** (watch / interact / CDP), revocable. **`one_time_url`** [13] | "persistent volumes and profiles". Managed auth "identities with MFA". 1Password [12] | Solver reports a CDP `Captcha.lifecycle` event (`cloudflare`, reCAPTCHA, hCaptcha, DataDome, Kasada…). Also Cloudflare Web Bot Auth integration [12] |
| **OpenAI Operator → ChatGPT agent → "Work" cloud browser** | Remote browser; engine n/s. Agent mode is now retired in favour of ChatGPT Work + cloud browser [14][15] | **Takeover**: the user gets "a link that you can select to take control of the cloud browser directly" [16]. Operator "does not collect or screenshot information entered by the user" in takeover [14] | Cloud browser "keeps its own cookies, browser data, and signed-in sessions". Auth "will persist for future tasks until it expires". Per-site cookie clearing in Settings [16] | Agent proactively hands over for "login, payment details, or when solving CAPTCHAs" [14]. 2FA typed by the user. Blocked sites: "set by the website, not by ChatGPT"; it suggests finishing the step yourself [16] |
| **Meta Muse** (consumer, launched Sep 2026) | "Muse Secure VM": a dedicated cloud VM per user with "its own browser". A Sentinel agent gates all egress [17]. Chromium per (3rd-party) | Users can watch and type passwords themselves; "Open browser / Take control" (3rd-party) [17] | Credentials stored so Muse uses them "without seeing them". Long-term memory [17] | CAPTCHAs not mentioned. Human approval before send/purchase [17]. Meta's dev API has **no server VM**: "you run the browser" [18] |
| **Instinct** | Exists (invite-only texting agent). Its own wording is "isolated sandboxes" with "short-lived local credentials". "Persistent cloud computer per user" is a **3rd-party** description only [19] | n/s | n/s | n/s |

## B. Open-source stealth

| Tool | What it does | Status (Dec 2026) |
|---|---|---|
| **Patchright** (Node + Python; Chromium only) | (1) No `Runtime.enable`: JS runs in isolated ExecutionContexts. (2) `Console.enable` off, so the console API doesn't work. (3) Flags: adds `--disable-blink-features=AutomationControlled`; removes `--enable-automation`, `--disable-popup-blocking`, `--disable-component-update`, `--disable-default-apps`, `--disable-extensions`. (4) Locators pierce **closed shadow roots**. (5) Init scripts injected via routes (timing-detectable) [20]. Best practice: `launch_persistent_context(user_data_dir, channel="chrome", headless=False, no_viewport=True)` and "do NOT add custom browser headers or user_agent" [21] | Active. Auto-releases track Playwright [20] |
| **Camoufox** (Firefox fork) | Spoofing in **C++** so pages see native values: navigator/headers, screen, WebGL/WebGPU, fonts, voices, timezone/locale/Intl, geolocation, WebRTC IP. Leaves canvas/audio untouched because noise is itself a fingerprint. Identities come from **fpgen** (README no longer says BrowserForge) with coherence filtering. Juggler runs in an isolated world. Optional `humanize` cursor. GeoIP-to-proxy matching [22] | 2025 hiatus (maintainer medical emergency) [23]. Since **Jan 2026 maintained by Clover Labs** [24]. FF146 → v152 betas through Jul 2026. Still "beta" (3rd-party summary of releases) |
| **nodriver / zendriver** | Pure CDP, no WebDriver/chromedriver. Real Chrome. Fresh profile per run. README silent on `Runtime.enable` [25] | zendriver is an active fork because nodriver upstream restricts contributions [25] |
| **SeleniumBase UC / CDP mode** | Renames chromedriver CDC vars. Launches Chrome *then* attaches. **Disconnects chromedriver during page loads/clicks** (`uc_open_with_reconnect`). `uc_gui_click_captcha` uses **PyAutoGUI real OS clicks**, so it needs **Xvfb** ("UC Mode may be detectable in headless mode"). CDP mode is "the successor" [26] | Active [26] |
| **rebrowser-patches** | Fixes the `Runtime.enable` leak (`addBinding` default / `alwaysIsolated`), strips `pptr:` sourceURL, renames the utility world, applies the same flag fixes. Does **not** cover the HeadlessChrome UA, fingerprints, IP or behaviour [27] | Active. Tested with Puppeteer 25.16 and Playwright 1.64.1 (Oct 2026) [27] |
| **puppeteer-extra-stealth** | JS-level evasions (webdriver, chrome.runtime, plugins, codecs, webgl.vendor, outerdimensions, UA) [28] | **Dated**: last changelog v2.4.7, © 2018–2023, 241 open issues. Its JS overrides are themselves detectable [28] |

## C. What makes Cloudflare Turnstile / managed challenge pass

**Cloudflare's own statements**
- Turnstile runs "proof-of-work, proof-of-space, probing for web APIs", plus challenges for "browser-quirks and human behavior". It examines "headers, user agent, and browser characteristics" and uses ML on past passers. It supports **Private Access Tokens** (Apple devices). "Turnstile never looks for cookies." [29]
- Most visitors "pass Challenges automatically without interaction"; there are no visual puzzles [30].
- `cf_clearance`: default **30 min** (recommended 15–45 min), set per zone as "Challenge Passage" [31]. It is "securely tied to the specific visitor and device it was issued to, preventing reuse across machines". **Precursor** can shorten or invalidate it on suspicious behaviour, so clearance is "time-bound and behavior-bound" [32]. Docs never say the binding is IP or UA specifically. `Partitioned` by top-level site [33].
- Turnstile widget by default gives a single-use token (Siteverify). It issues `cf_clearance` only with pre-clearance enabled [32].

**Signals and their source quality**

| Signal | Evidence | Our implication |
|---|---|---|
| CDP `Runtime.enable` | rebrowser: used "by all major anti-bot software such as Cloudflare, DataDome" [27]. Patchright calls it "the biggest patch" [20]. 3rd-party: Chrome patched the best-known console/stack side effect in 2025 [34] | Use Patchright (or rebrowser), never stock Playwright `Runtime.enable` |
| `navigator.webdriver`, `--enable-automation` | Fixed by flags in Patchright/rebrowser/Steel [20][27][8] | Free with Patchright |
| Headless UA / client hints mismatch | rebrowser leaves `HeadlessChrome` UA unfixed [27]. Browser Use test checks UA vs `Sec-CH-UA` vs JS [35] | **Run headful**; don't override UA |
| WebGL renderer = SwiftShader (no GPU) | 3rd-party writeups (Castle/DataDome via Crawlex): SwiftShader in WebGL, UA/renderer mismatch [34] | Real risk on our no-GPU box. Mitigation: accept it (it's honest Linux) rather than spoof mismatched values |
| Real Chrome vs Chromium (codecs, Widevine) | Patchright recommends `channel="chrome"` [21]. puppeteer-stealth had to fake proprietary codecs in Chromium [28] | Install Google Chrome stable |
| Xvfb vs headless | SeleniumBase: headless may be detectable, run headed on Xvfb [26]. Patchright requires `headless=False` [21] | Headful Chrome on Xvfb (or a real X server with neko) |
| Timezone/locale vs IP | Camoufox matches geo/tz/locale to the proxy IP [22] | Set TZ=Europe/Amsterdam, nl/en locale to match the NL home IP |
| Interaction | Turnstile checks "human behavior" [29]. SeleniumBase clicks with real OS input [26] | The human does the click via live view (real input) |
| Cookie/profile age | Anchor warm-up builds a "jar those checks accept" [12]. Clearance is device- and behaviour-bound and short-lived [31][32] | Persistent profiles plus stable IP/UA. Don't export cf_clearance across machines |
| Window size / viewport | Browser Use fixes size because resizing is a tell [5]. Patchright uses `no_viewport=True` [21] | Fixed real window, no emulated viewport |

## D. Live view tech

| Option | Used by | Pros | Cons |
|---|---|---|---|
| **CDP `Page.startScreencast`** (JPEG frames over WS, input via `Input.dispatch*`) | Steel [9]; likely Anchor headless (inference) [13] | No X server. Per-tab. Simple | Frames only on repaint; choppy. No browser chrome (address bar, dialogs, permission prompts). Input is synthetic CDP events, which are less "human" for Turnstile. Uses the CDP connection |
| **x11vnc + noVNC on Xvfb** | Likely Anchor headful (inference: "full chrome view, including the address bar", one-time URLs need headful) [13] | Whole window incl. native UI. Real X input events (XTEST). Mature, cheap | Image-over-WebSocket is laggy at high res. No audio. Single-controller semantics [36] |
| **WebRTC (neko)** | n/s for hosted vendors | "Smooth video because it uses WebRTC and not images sent over WebSockets". Audio. **Multi-participant control**. Images for Chrome/Chromium/Firefox [36] | Heavier: video encoding on CPU (no GPU here). Needs TURN/UDP via Tailscale or similar |
| Browserbase / Hyperbrowser / Browser Use | Embeddable iframe URL; transport undisclosed [2][10][5] | — | — |

Recording: Browserbase moved to **video** (HLS fMP4, MP4 download, per tab), not rrweb [37].

## E. What we should copy

1. **Headful Google Chrome on Xvfb, driven by Patchright** with `launch_persistent_context(channel="chrome", no_viewport=True)`, no UA override, TZ/locale matched to the NL IP [21][22].
2. **One persistent user-data-dir per (site, account)**, never shared by concurrent sessions. Read-only vs persist modes like Browserbase contexts. Detect a logged-out state and escalate [3][6].
3. **Human handoff as a first-class event**: detect the challenge (like Browserbase/Anchor captcha events), pause the agent, issue a **scoped, revocable, one-time live-view URL** (Anchor), and don't screenshot or log during takeover (Operator) [4][13][14].
4. **Live view = noVNC on the same Xvfb display** (full Chrome UI, real X input); consider neko/WebRTC later for smoothness. Keep CDP screencast only as a fallback [13][36].
5. **Record video, not rrweb**, per tab. Keep clearance short-lived and machine-bound: don't try to export `cf_clearance`; rely on stable IP + profile [31][32][37].

## Sources
1. https://docs.browserbase.com/features/stealth-mode
2. https://docs.browserbase.com/features/session-live-view
3. https://docs.browserbase.com/features/contexts
4. https://docs.browserbase.com/features/captcha-solving
5. https://docs.browser-use.com/cloud/browser/stealth
6. https://docs.browser-use.com/cloud/browser/profiles
7. https://github.com/steel-dev/steel-browser
8. https://github.com/steel-dev/steel-browser/blob/main/api/package.json and `api/src/services/cdp/cdp.service.ts`
9. https://github.com/steel-dev/steel-browser/blob/main/api/src/plugins/browser-socket/page-screencast.ts and `api/src/services/context/chrome-context.service.ts`
10. https://hyperbrowser.ai/docs/sessions/overview
11. https://hyperbrowser.ai/docs/sessions/stealth.md
12. https://docs.anchorbrowser.io/introduction , https://docs.anchorbrowser.io/essentials/stealth.md
13. https://docs.anchorbrowser.io/advanced/browser-live-view.md
14. https://openai.com/index/introducing-operator/
15. https://help.openai.com/en/articles/11752874-chatgpt-agent
16. https://help.openai.com/en/articles/20001280
17. https://about.fb.com/news/2026/09/introducing-muse-personal-ai-agent/ (3rd-party detail via https://muse.ai/)
18. https://dev.meta.ai/docs/computer-use
19. 3rd-party only, e.g. https://www.eesel.ai/blog/instinct-ai-review (no primary technical doc found)
20. https://github.com/Kaliiiiiiiiii-Vinyzu/patchright
21. https://github.com/Kaliiiiiiiiii-Vinyzu/patchright-python
22. https://github.com/daijro/camoufox
23. https://github.com/daijro/camoufox/discussions/310
24. https://github.com/daijro/camoufox/discussions/452
25. https://github.com/cdpdriver/zendriver
26. https://github.com/seleniumbase/SeleniumBase/blob/master/help_docs/uc_mode.md
27. https://github.com/rebrowser/rebrowser-patches
28. https://github.com/berstend/puppeteer-extra/tree/master/packages/puppeteer-extra-plugin-stealth
29. https://blog.cloudflare.com/turnstile-private-captcha-alternative/
30. https://developers.cloudflare.com/cloudflare-challenges/
31. https://developers.cloudflare.com/cloudflare-challenges/challenge-types/challenge-pages/challenge-passage/
32. https://developers.cloudflare.com/turnstile/concepts/pre-clearance-support/
33. https://developers.cloudflare.com/fundamentals/reference/policies-compliances/cloudflare-cookies/
34. 3rd-party: https://blog.crawlex.net/blog/headless-chrome-detection/ (cites DataDome 2024, Castle 2024)
35. https://browser-use.com/tools/bot-detection-test
36. https://github.com/m1k1o/neko
37. https://docs.browserbase.com/features/session-replay
