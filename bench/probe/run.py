"""Bench: which browser engine gets through which site, from riz-server.

Usage (under Xvfb so headful engines have a display):
  xvfb-run -a -s "-screen 0 1920x1080x24" .venv/bin/python -I run.py ENGINE SITE [RUNS]
Appends one JSON line per run to results/runs.jsonl and saves a screenshot.
"""

import asyncio, json, os, shutil, sys, tempfile, time
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
PW = Path.home() / ".cache/ms-playwright"
CHROMIUM = PW / "chromium-1255/chrome-linux64/chrome"
SHELL = PW / "chromium_headless_shell-1255/chrome-headless-shell-linux64/chrome-headless-shell"
CHROME = Path.home() / ".local/opt/google-chrome/opt/google/chrome/chrome"
LOCALE, TZ = "nl-NL", "Europe/Amsterdam"
TIMEOUT = 45

SITES = {
    "cf-turnstile": "https://www.scrapingcourse.com/cloudflare-challenge",
    "cf-antibot": "https://www.scrapingcourse.com/antibot-challenge",
    "meta-ads": "https://www.facebook.com/ads/library/?active_status=active&ad_type=all&country=NL&q=nike&search_type=keyword_unordered&media_type=all",
    "linkedin-ads": "https://www.linkedin.com/ad-library/search?keyword=nike",
    "google-atc": "https://adstransparency.google.com/?region=NL&domain=nike.com",
    "datadome-tripadvisor": "https://www.tripadvisor.com/Restaurants-g188590-Amsterdam_North_Holland_Province.html",
}

# What a detector sees; stored with each run.
FP = r"""() => { let gl = '';
  try { const c = document.createElement('canvas').getContext('webgl');
        const e = c.getExtension('WEBGL_debug_renderer_info'); gl = c.getParameter(e.UNMASKED_RENDERER_WEBGL); } catch (e) {}
  return JSON.stringify({ webdriver: navigator.webdriver, chrome: typeof window.chrome, plugins: navigator.plugins.length,
    gl, tz: Intl.DateTimeFormat().resolvedOptions().timeZone, langs: navigator.languages, ua: navigator.userAgent }); }"""

# Runs in the page; returns "pass", "challenge", "blocked" or "wait".
CHECK = r"""() => {
  const t = document.title || '', b = (document.body && document.body.innerText) || '';
  const h = location.hostname;
  if (/just a moment|even geduld|attention required|een moment/i.test(t) ||
      /verify you are human|controleer of u een mens|performing security verification|beveiligingsverificatie/i.test(b))
    return 'challenge';
  if (/access denied|403 forbidden|you have been blocked/i.test(t + b.slice(0, 500))) return 'blocked';
  if (document.querySelector('iframe[src*="captcha-delivery"]')) return 'challenge';
  if (h.includes('scrapingcourse')) return /bypassed/i.test(b) ? 'pass' : 'wait';
  if (h.includes('facebook')) {
    if (/log in|inloggen|aanmelden/i.test(t) && !/ad library|advertentiebibliotheek/i.test(t)) return 'blocked';
    return /library id|bibliotheek-id|id in bibliotheek/i.test(b) ? 'pass' : 'wait';
  }
  if (h.includes('linkedin')) {
    if (/authwall|login|signup/.test(location.pathname)) return 'blocked';
    return document.querySelectorAll('a[href*="/ad-library/detail/"]').length > 0 ? 'pass' : 'wait';
  }
  if (h.includes('adstransparency')) {
    if (/unusual traffic|ongebruikelijk/i.test(b)) return 'blocked';
    return document.querySelectorAll('creative-preview').length > 0 ? 'pass' : 'wait';
  }
  if (h.includes('tripadvisor')) return document.querySelectorAll('a[href*="Restaurant_Review"]').length > 0 ? 'pass' : 'wait';
  return 'wait';
}"""

ARGS = ["--no-first-run", "--no-default-browser-check", f"--lang={LOCALE}", "--window-size=1366,900"]


async def poll(evaluate, screenshot, out):
    state, t0 = "wait", time.time()
    while time.time() - t0 < TIMEOUT:
        await asyncio.sleep(2)
        try:
            state = await evaluate(CHECK)
        except Exception as e:  # navigation in progress
            state = "wait"
        if state == "pass":
            break
    try:
        await screenshot(out)
    except Exception:
        pass
    try:
        fp = json.loads(await evaluate(FP))
    except Exception:
        fp = None
    return state, round(time.time() - t0, 1), fp


async def run_playwright(module, exe, headless, url, out, profile, stealth_flag=False):
    from importlib import import_module
    async_api = import_module(f"{module}.async_api")
    async with async_api.async_playwright() as p:
        args = ARGS + (["--disable-blink-features=AutomationControlled"] if stealth_flag else [])
        opts = dict(headless=headless, args=args, no_viewport=True)
        if exe:
            opts["executable_path"] = str(exe)
        if module == "playwright":  # patchright wants no locale/tz overrides (they leak); give the OS ones
            opts.update(locale=LOCALE, timezone_id=TZ)
        ctx = await p.chromium.launch_persistent_context(profile, **opts)
        page = ctx.pages[0] if ctx.pages else await ctx.new_page()
        try:
            await page.goto(url, timeout=30000)
        except Exception:
            pass
        r = await poll(lambda js: page.evaluate(js), lambda o: page.screenshot(path=o), out)
        await ctx.close()
        return r


async def run_docker_gpu(url, out, profile, headful=False):
    """Google Chrome (new headless) in Docker on the real iGPU; Patchright attaches over CDP."""
    import subprocess, urllib.request
    from patchright.async_api import async_playwright
    port = 9300 + os.getpid() % 500
    name = f"ab-gpu-{port}"
    grp = lambda g: subprocess.check_output(["getent", "group", g], text=True).split(":")[2]
    subprocess.run(["docker", "run", "-d", "--rm", "--name", name, "--network", "host", "--device", "/dev/dri",
                    "--group-add", grp("render"), "--group-add", grp("video"), "-e", f"TZ={TZ}",
                    "agent-browser-gputest", *(["xvfb-run", "-a", "-s", "-screen 0 1920x1080x24", "google-chrome",
                    "--use-angle=vulkan", "--enable-features=Vulkan"] if headful else ["google-chrome", "--headless=new",
                    "--use-gl=angle", "--use-angle=gl-egl"]), "--no-sandbox",
                    "--ignore-gpu-blocklist", f"--remote-debugging-port={port}",
                    "--user-data-dir=/tmp/p", *ARGS], check=True, capture_output=True)
    try:
        for _ in range(150):
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{port}/json/version", timeout=1); break
            except Exception:
                await asyncio.sleep(0.2)
        async with async_playwright() as p:
            b = await p.chromium.connect_over_cdp(f"http://127.0.0.1:{port}")
            ctx = b.contexts[0]
            page = ctx.pages[0] if ctx.pages else await ctx.new_page()
            try:
                await page.goto(url, timeout=30000)
            except Exception:
                pass
            return await poll(lambda js: page.evaluate(js), lambda o: page.screenshot(path=o), out)
    finally:
        subprocess.run(["docker", "rm", "-f", name], capture_output=True)


async def run_camoufox(headless, url, out, profile):
    from camoufox.async_api import AsyncCamoufox
    async with AsyncCamoufox(headless=headless, geoip=True, locale=LOCALE, persistent_context=True,
                             user_data_dir=profile, humanize=True) as ctx:
        page = ctx.pages[0] if ctx.pages else await ctx.new_page()
        try:
            await page.goto(url, timeout=30000)
        except Exception:
            pass
        return await poll(lambda js: page.evaluate(js), lambda o: page.screenshot(path=o), out)


async def run_nodriver(headless, url, out, profile):
    import nodriver as uc
    browser = await uc.start(browser_executable_path=str(CHROME), headless=headless,
                             user_data_dir=profile, lang=LOCALE, browser_args=ARGS)
    try:
        tab = await browser.get(url)
        async def ev(js):
            return await tab.evaluate(f"({js})()")
        return await poll(ev, lambda o: tab.save_screenshot(o), out)
    finally:
        browser.stop()


ENGINES = {
    "pw-chromium-headless": lambda u, o, p: run_playwright("playwright", SHELL, True, u, o, p),
    "pw-chromium-xvfb": lambda u, o, p: run_playwright("playwright", CHROMIUM, False, u, o, p, True),
    "pw-chrome-xvfb": lambda u, o, p: run_playwright("playwright", CHROME, False, u, o, p, True),
    "patchright-chrome-headless": lambda u, o, p: run_playwright("patchright", CHROME, True, u, o, p),
    "patchright-chrome-xvfb": lambda u, o, p: run_playwright("patchright", CHROME, False, u, o, p),
    "patchright-chrome-headless-gpu": lambda u, o, p: run_docker_gpu(u, o, p),
    "patchright-chrome-xvfb-gpu": lambda u, o, p: run_docker_gpu(u, o, p, headful=True),
    "camoufox-headless": lambda u, o, p: run_camoufox(True, u, o, p),
    "camoufox-xvfb": lambda u, o, p: run_camoufox(False, u, o, p),
    "nodriver-chrome-xvfb": lambda u, o, p: run_nodriver(False, u, o, p),
    "nodriver-chrome-headless": lambda u, o, p: run_nodriver(True, u, o, p),
}


async def main(engine, site, runs, keep_profile):
    (HERE / "results/shots").mkdir(parents=True, exist_ok=True)
    profile = keep_profile or tempfile.mkdtemp(prefix=f"ab-{engine}-")
    for i in range(runs):
        out = str(HERE / f"results/shots/{engine}__{site}__{int(time.time())}.png")
        err = None
        try:
            state, secs, fp = await asyncio.wait_for(ENGINES[engine](SITES[site], out, profile), TIMEOUT + 60)
        except Exception as e:
            fp = None
            state, secs, err = "error", None, f"{type(e).__name__}: {str(e)[:200]}"
        row = dict(engine=engine, site=site, run=i, state=state, secs=secs, err=err, fp=fp,
                   persistent=bool(keep_profile), ts=int(time.time()))
        print(json.dumps(row), flush=True)
        with open(HERE / "results/runs.jsonl", "a") as f:
            f.write(json.dumps(row) + "\n")
        if not keep_profile:  # fresh profile each run
            shutil.rmtree(profile, ignore_errors=True)
            profile = tempfile.mkdtemp(prefix=f"ab-{engine}-")
    if not keep_profile:
        shutil.rmtree(profile, ignore_errors=True)


if __name__ == "__main__":
    os.environ.setdefault("TZ", TZ)
    engine, site = sys.argv[1], sys.argv[2]
    runs = int(sys.argv[3]) if len(sys.argv) > 3 else 1
    asyncio.run(main(engine, site, runs, os.environ.get("KEEP_PROFILE")))
