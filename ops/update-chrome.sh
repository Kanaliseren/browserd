#!/usr/bin/env bash
# Updates the Google Chrome that bx uses (~/.local/opt/google-chrome; no sudo, no auto-update).
# The new build is benched on throwaway profiles first (BX_CHROME); real profiles only ever see
# it after the bench passes.
set -euo pipefail
OPT=~/.local/opt
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl -fsSLo "$tmp/chrome.deb" https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb
dpkg-deb -x "$tmp/chrome.deb" "$tmp/x"
new=$("$tmp/x/opt/google/chrome/chrome" --version)
old=$("$OPT/google-chrome/opt/google/chrome/chrome" --version 2>/dev/null || echo none)
echo "installed: $old; latest: $new"
[ "$new" = "$old" ] && exit 0
if ! BX_CHROME="$tmp/x/opt/google/chrome/chrome" bx bench --fresh --runs 2; then
  echo "bench failed on $new; kept $old" >&2
  exit 1
fi
rm -rf "$OPT/google-chrome.prev"
mv "$OPT/google-chrome" "$OPT/google-chrome.prev"
mv "$tmp/x" "$OPT/google-chrome"
systemctl --user restart browserd   # running Chromes load files from the old dir until now
rm -rf "$OPT/google-chrome.prev"
echo "updated to $new"
