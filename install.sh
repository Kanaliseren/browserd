#!/usr/bin/env bash
# Installs or updates browserd (`bx`) for the current user on Debian/Ubuntu x86_64:
#   curl -fsSL https://github.com/Kanaliseren/browserd/releases/latest/download/install.sh | bash
# `bx update` runs this again. Updating restarts the service, which closes every browser, so an
# update waits until none is open. Needs sudo only the first time (apt packages).
set -euo pipefail
REPO=Kanaliseren/browserd
# The agent-browser release bx is tested with (bx reads its session files).
AB_VERSION=0.45.0
APP=~/.local/share/browserd/app
BIN=~/.local/bin
UNITS=~/.config/systemd/user
say() { printf '\033[1m%s\033[0m\n' "$*"; }
die() { echo "browserd: $*" >&2; exit 1; }

[ "$(uname -sm)" = "Linux x86_64" ] || die "needs Linux on x86_64 (Google Chrome for Linux is x86_64 only)"
command -v apt-get >/dev/null || die "needs a Debian or Ubuntu system (apt)"
mkdir -p "$BIN" "$UNITS" ~/.local/opt/chrome-versions
export PATH="$BIN:$PATH"

# The API, not the releases/latest redirect: that one is cached for minutes after a release.
latest=$(curl -fsSL "https://api.github.com/repos/$REPO/releases/latest" | sed -n 's/.*"tag_name": *"v\([^"]*\)".*/\1/p')
[[ $latest =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "could not find the latest release (got '$latest')"
installed=$(bx --version 2>/dev/null | cut -d' ' -f2 || true)
# Up to date only once a run got to the end (the service is enabled last).
if [ "$installed" = "$latest" ] && [ -d "$APP" ] && systemctl --user is-enabled -q browserd 2>/dev/null; then echo "browserd $latest is up to date"; exit 0; fi
running=0
if systemctl --user is-active -q browserd 2>/dev/null; then
  running=1
  list=$(bx list 2>/dev/null | tr -d ' \n' || true)
  [[ $list == *'"running":[]'* ]] || { echo "browserd: browsers are open; not updating now (they close after 30 min idle)"; exit 0; }
fi
say "Installing browserd $latest${installed:+ (was $installed)}"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# System packages: a virtual display, VNC for live views, and (first install) Chrome's libraries.
deps="xvfb, x11vnc, novnc, curl"
missing=$(for p in xvfb x11vnc novnc curl; do dpkg-query -W -f='${Status}' "$p" 2>/dev/null | grep -q 'ok installed' || echo "$p"; done)
if [ ! -e ~/.local/opt/google-chrome ]; then
  curl -fsSLo "$tmp/chrome.deb" https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb
  deps="$deps, $(dpkg-deb -f "$tmp/chrome.deb" Depends)"
  # Already there when another user on this server installed browserd: then no sudo is needed.
  sim=$(apt-get -s satisfy "$deps" 2>/dev/null) && ! grep -q '^Inst ' <<<"$sim" || missing="$missing chrome-libraries"
fi
if [ -n "${missing// }" ]; then
  say "Installing packages (sudo): $(echo $missing)"
  # `satisfy` resolves Chrome's dependency string as written, renamed packages included
  # (Ubuntu 24.04's libasound2 is provided by libasound2t64).
  { sudo apt-get update -qq && sudo apt-get satisfy -y -qq --no-install-recommends "$deps"; } ||
    die "couldn't install packages. Someone with sudo can run: sudo apt-get satisfy --no-install-recommends '$deps'; then run this again"
fi

# agent-browser, which agents drive the browser with.
if [ "$(agent-browser --version 2>/dev/null | cut -d' ' -f2)" != "$AB_VERSION" ]; then
  node_major=$(node --version 2>/dev/null | sed 's/^v//; s/\..*//' || true)
  [ "${node_major:-0}" -ge 22 ] && command -v npm >/dev/null || die "needs Node.js 22 or newer with npm, for agent-browser (https://nodejs.org/en/download)"
  say "Installing agent-browser $AB_VERSION"
  npm install -g --silent --prefix ~/.local "agent-browser@$AB_VERSION"
fi

# Google Chrome, unpacked without sudo; later updates come from the weekly timer, after a bench.
if [ -e "$tmp/chrome.deb" ]; then
  dpkg-deb -x "$tmp/chrome.deb" "$tmp/chrome"
  v=$("$tmp/chrome/opt/google/chrome/chrome" --version | tr -cd '0-9.')
  mv "$tmp/chrome" ~/.local/opt/chrome-versions/"$v"
  ln -sfn ~/.local/opt/chrome-versions/"$v" ~/.local/opt/google-chrome
  say "Installed Google Chrome $v"
fi

# bx, and the skill, site cases and units it ships with.
curl -fsSLo "$tmp/b.tar.gz" "https://github.com/$REPO/releases/download/v$latest/browserd-x86_64-linux.tar.gz"
mkdir "$tmp/b" && tar -xzf "$tmp/b.tar.gz" -C "$tmp/b"
install -m 755 "$tmp/b/bx" "$BIN/bx.new" && mv -f "$BIN/bx.new" "$BIN/bx"
rm -rf "$APP.old"; [ -d "$APP" ] && mv "$APP" "$APP.old"
mkdir -p "$(dirname "$APP")" && mv "$tmp/b/app" "$APP" && rm -rf "$APP.old"
for u in browserd.service update-chrome.service update-chrome.timer browserd-update.service browserd-update.timer; do
  sed "s|%h/browserd|%h/.local/share/browserd/app|g" "$APP/ops/$u" > "$UNITS/$u"
done
for d in ~/.claude/skills ~/.agents/skills; do mkdir -p "$d" && ln -sfn "$APP/skill/browser" "$d/browser"; done

# Services: user services that keep running after logout.
if ! loginctl show-user "$(id -un)" -p Linger 2>/dev/null | grep -q yes; then
  loginctl enable-linger "$(id -un)" 2>/dev/null || echo "note: run 'sudo loginctl enable-linger $(id -un)' so browserd keeps running after you log out"
fi
# Live-view ports. On a server where another user runs browserd, the defaults (7651, tailnet 8446)
# are taken: use the next pair free both locally and on the tailnet (Serve listens there).
live=7651 https=8446
if [ -z "$installed" ] && ! grep -qs BX_LIVE_PORT "$UNITS"/browserd.service.d/*.conf; then
  while ss -Hltn | awk '{print $4}' | grep -Eq ":($live|$https)\$"; do live=$((live + 1)) https=$((https + 1)); done
  if [ "$live" != 7651 ]; then
    mkdir -p "$UNITS/browserd.service.d"
    printf '[Service]\nEnvironment=BX_LIVE_PORT=%s\nEnvironment=BX_LIVE_HTTPS_PORT=%s\n' "$live" "$https" > "$UNITS/browserd.service.d/ports.conf"
  fi
fi
systemctl --user daemon-reload
systemctl --user enable -q --now update-chrome.timer browserd-update.timer
if [ "$running" = 1 ]; then systemctl --user restart browserd; else systemctl --user enable -q --now browserd; fi
say "browserd $latest is running. Agents find it through the 'browser' skill."

if [ -z "$installed" ]; then
  cat <<EOF

Live views (for CAPTCHAs and logins only you can do) are reached over Tailscale. Run this, or
ask someone with sudo on this server to:
  sudo tailscale serve --bg --https=$https http://127.0.0.1:$live
If this machine is a tagged Tailscale node (or shared with other users), also tell browserd
your tailnet login, the only one that may open your live views:
  mkdir -p ~/.config/systemd/user/browserd.service.d
  printf '[Service]\nEnvironment=BX_LIVE_USER=<you>@github\n' > ~/.config/systemd/user/browserd.service.d/live-user.conf
  systemctl --user daemon-reload && systemctl --user restart browserd
Not in the Netherlands? Set BX_TZ to your timezone the same way (e.g. Europe/Berlin):
sites check whether the browser's timezone matches your IP.
EOF
fi
