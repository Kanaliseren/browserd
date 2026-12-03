#!/usr/bin/env bash
# Updates the Google Chrome that bx uses (~/.local/opt/google-chrome; no sudo, no auto-update),
# then runs the bench. Keeps the old build if the bench fails.
set -euo pipefail
OPT=~/.local/opt
tmp=$(mktemp -d)
curl -fsSLo "$tmp/chrome.deb" https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb
dpkg-deb -x "$tmp/chrome.deb" "$tmp/x"
new=$("$tmp/x/opt/google/chrome/chrome" --version)
old=$("$OPT/google-chrome/opt/google/chrome/chrome" --version 2>/dev/null || echo none)
echo "installed: $old; latest: $new"
[ "$new" = "$old" ] && { rm -rf "$tmp"; exit 0; }
mv "$OPT/google-chrome" "$OPT/google-chrome.prev" 2>/dev/null || true
mv "$tmp/x" "$OPT/google-chrome"
rm -rf "$tmp"
if bx bench --runs 2; then
  rm -rf "$OPT/google-chrome.prev"
  systemctl --user restart browserd
  echo "updated to $new"
else
  rm -rf "$OPT/google-chrome" && mv "$OPT/google-chrome.prev" "$OPT/google-chrome"
  echo "bench failed on $new; kept $old" >&2
  exit 1
fi
