#!/usr/bin/env bash
# Updates the Google Chrome that bx uses, without sudo and without restarting anything.
# Builds live in ~/.local/opt/chrome-versions/<version>; ~/.local/opt/google-chrome is a symlink
# to the current one. A new build is benched on throwaway profiles (BX_CHROME) before the symlink
# moves; browsers already running keep their build (its dir is kept), new launches get the new one.
set -euo pipefail
OPT=~/.local/opt
VERS=$OPT/chrome-versions
mkdir -p "$VERS"
# One-time migration from a plain directory to the symlink layout.
if [ -d "$OPT/google-chrome" ] && [ ! -L "$OPT/google-chrome" ]; then
  v=$("$OPT/google-chrome/opt/google/chrome/chrome" --version | tr -cd '0-9.')
  mv "$OPT/google-chrome" "$VERS/$v"
  ln -sfn "$VERS/$v" "$OPT/google-chrome"
fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl -fsSLo "$tmp/chrome.deb" https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb
dpkg-deb -x "$tmp/chrome.deb" "$tmp/x"
new=$("$tmp/x/opt/google/chrome/chrome" --version | tr -cd '0-9.')
[[ $new =~ ^[0-9]+(\.[0-9]+){3}$ ]] || { echo "unexpected Chrome version '$new'" >&2; exit 1; }
cur=$(basename "$(readlink -f "$OPT/google-chrome")")
echo "current: $cur; latest: $new"
[ "$new" = "$cur" ] && exit 0
rm -rf "${VERS:?}/$new"
mv "$tmp/x" "$VERS/$new"
# Live third-party sites flake now and then, so the new build only has to do as well as the current
# one on the same cases, run back to back.
passes() { { BX_CHROME="$1" bx bench --fresh --runs 3 || true; } | awk 'NR>1 {split($2,a,"/"); s+=a[1]} END {print s+0}'; }
p_new=$(passes "$VERS/$new/opt/google/chrome/chrome")
p_cur=$(passes "$VERS/$cur/opt/google/chrome/chrome")
echo "bench passes: new $p_new, current $p_cur"
# One run of slack: a ~90% site flakes one run in three often enough to block good builds.
if [ $((p_new + 1)) -lt "$p_cur" ]; then
  echo "new $new does worse than $cur; kept $cur" >&2
  rm -rf "${VERS:?}/$new"
  exit 1
fi
ln -sfn "$VERS/$new" "$OPT/google-chrome.tmp" && mv -T "$OPT/google-chrome.tmp" "$OPT/google-chrome"
# Keep the new and previous build, and any build a running Chrome still uses.
used=$(for e in /proc/[0-9]*/exe; do readlink "$e" 2>/dev/null || true; done | grep -o "^$VERS/[^/]*" | sort -u || true)
for d in "$VERS"/*; do
  case "$(basename "$d")" in "$new"|"$cur") continue ;; esac
  grep -qxF "$d" <<<"$used" || rm -rf "$d"
done
echo "updated to $new (new browser launches use it; running ones keep $cur until they close)"
