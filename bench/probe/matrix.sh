#!/usr/bin/env bash
# Every engine runs in parallel; each walks the sites in a rotated order so no site gets hit by all engines at once.
cd "$(dirname "$0")/.."
ENGINES=(pw-chromium-headless pw-chromium-xvfb pw-chrome-xvfb patchright-chrome-headless patchright-chrome-xvfb camoufox-headless camoufox-xvfb nodriver-chrome-xvfb nodriver-chrome-headless)
SITES=(cf-turnstile cf-antibot meta-ads linkedin-ads google-atc)
RUNS=${RUNS:-3}
i=0
for e in "${ENGINES[@]}"; do
  ( for k in 0 1 2 3 4; do s=${SITES[$(( (k + i) % 5 ))]}
      xvfb-run -a -s "-screen 0 1920x1080x24" .venv/bin/python -I probe/run.py "$e" "$s" "$RUNS" >/dev/null 2>>results/errors.log
    done ) &
  i=$((i+1)); sleep 2
done
wait
