#!/usr/bin/env bash
# Handoff focus regression test: real keypresses (RFB over x11vnc's socket) and other agents' tabs
# against a sandbox `bx serve` built from this checkout. Never touches the real service.
# Usage: bench/handoff/run.sh   (builds target/release/bx first, so it never tests a stale binary)
set -uo pipefail
cd "$(dirname "$0")/../.."
PATH=$HOME/.cargo/bin:$PATH cargo build --release -q || exit 1
BX=$PWD/target/release/bx H=$PWD/bench/handoff
# Fully isolated: throwaway HOME (profiles, logs, agent-browser state), runtime dir, a live port
# the OS picks and a fixed live URL (no Tailscale needed), so runs never meet the real service or
# each other.
export BX_CHROME="${BX_CHROME:-$(readlink -f ~/.local/opt/google-chrome)/opt/google/chrome/chrome}"
export HOME=$(mktemp -d) XDG_RUNTIME_DIR=$(mktemp -d) BX_LIVE_PORT=0 BX_LIVE_USER=test@example BX_LIVE_URL=https://sandbox.invalid
chmod 700 "$XDG_RUNTIME_DIR"
# bx keeps agent-browser's sessions here (in the private runtime dir), so `close --all` below never
# reaches real agents' sessions.
export AGENT_BROWSER_SOCKET_DIR=$XDG_RUNTIME_DIR/browserd/ab AGENT_BROWSER_NAMESPACE=bx; unset AGENT_BROWSER_SESSION
$BX serve >"$XDG_RUNTIME_DIR/serve.log" 2>&1 & SP=$!
P=handoff-test; fails=0
VNCPIDS=()   # this test's x11vnc processes; only their shared memory counts as a leak
note_vnc() { VNCPIDS+=($(pgrep -f "unixsock $XDG_RUNTIME_DIR" || true)); }
cleanup() { agent-browser close --all >/dev/null 2>&1; $BX stop -p $P >/dev/null 2>&1; kill $SP 2>/dev/null; wait $SP 2>/dev/null; rm -rf "$HOME" "$XDG_RUNTIME_DIR"; }
trap cleanup EXIT
sleep 1
front() { node $H/front.mjs "$PORT"; }
expect() { local got; sleep "$2"; got=$(front); if [[ $got == *"$3"* ]]; then echo "ok    $1"; else echo "FAIL  $1: front is $got, want $3"; fails=$((fails+1)); fi; }
# An agent action that fails would leave focus alone and let the focus check pass for nothing.
must() { "$@" >/dev/null 2>&1 || { echo "FAIL  agent action failed: ${*: -2}"; fails=$((fails+1)); }; }
agent_tab() { must $BX ab -p $P -s "web-$(openssl rand -hex 4)" -- open "$1"; }
$BX ab -p $P -s web-a0000001 -- open https://example.com/ >/dev/null 2>&1; PORT=$($BX port -p $P)
export XDISPLAY=$($BX start -p $P | jq -r .display)   # front.mjs asks X which window has the keyboard
ID=$($BX handoff -p $P -s web-a0000001 | jq -r .id); note_vnc
must $BX ab -p $P -s web-b0000001 -- open https://example.net/; expect "agent tab during handoff -> handoff tab" 1.5 example.com
T=$($BX ab -p $P -s web-b0000001 -- tab list --json | jq -r '.data.tabs[] | select(.active) | .tabId')
must $BX ab -p $P -s web-b0000001 -- tab "$T"; expect "agent selects its existing tab -> handoff tab" 0.6 example.com
VNC=$XDG_RUNTIME_DIR/browserd/vnc-$P.sock
# Chrome's file picker is a window of its own, but his: typing a path in it must pick the file,
# even after another agent opened a tab and selected one over it.
python3 $H/keys.py "$VNC" click:960,600 pause; node $H/front.mjs "$PORT" pick example.com
python3 $H/keys.py "$VNC" click:960,600 pause; agent_tab https://example.net/during-picker; sleep 1
must $BX ab -p $P -s web-b0000001 -- tab "$T"; sleep 1
python3 $H/keys.py "$VNC" ctrl+l pause '/etc/hostname\n'; sleep 1.5
[ "$(node $H/front.mjs "$PORT" picked example.com)" = hostname ] && echo "ok    his file picker keeps the keyboard" || { echo "FAIL  his file picker lost the keyboard"; fails=$((fails+1)); }
python3 $H/keys.py "$VNC" ctrl+t;                     expect "Nand ctrl+T stays in front" 1.5 chrome://newtab
agent_tab https://example.edu/;                       expect "agent tab -> Nand's new tab" 1.5 chrome://newtab
python3 $H/keys.py "$VNC" ctrl+t 'example.org/typed\n'; expect "ctrl+T and a typed URL at once" 2.5 example.org/typed
python3 $H/keys.py "$VNC" ctrl+shift+tab ctrl+l pause 'example.org/switched\n'; expect "switch to his other tab, then type in its address bar" 2.5 example.org/switched
# The same while another agent opens a tab: he stays on the tab he switched to.
python3 $H/keys.py "$VNC" ctrl+shift+tab ctrl+l pause pause pause 'example.org/again\n' & KP=$!
sleep 0.5; agent_tab https://example.net/during; wait $KP; expect "an agent's tab while he types in his other tab's address bar" 2 example.org/again
# A tab whose alert holds the keyboard (no page has it, as with his address bar) still takes the
# screen; its dialog left open behind his tab must not disturb his address bar.
DLG=$(curl -s -X PUT "http://127.0.0.1:$PORT/json/new?https://example.net/dialog" | jq -r .id); sleep 1
node $H/front.mjs "$PORT" alert example.net/dialog; node $H/front.mjs "$PORT" activate example.net/dialog
expect "a tab whose alert holds the keyboard takes the screen -> back to his" 1.5 example.org/again
python3 $H/keys.py "$VNC" ctrl+l pause pause 'example.org/hung\n'; expect "his address bar while another tab hangs" 2 example.org/hung
curl -s "http://127.0.0.1:$PORT/json/close/$DLG" >/dev/null
# The same from an agent's own window (where agents' tabs live): the window comes up over his.
agent_tab https://example.net/own-dialog; sleep 1
node $H/front.mjs "$PORT" alert example.net/own-dialog; node $H/front.mjs "$PORT" activate example.net/own-dialog
expect "an agent window with a dialog takes the screen -> back to his" 1.5 example.org/hung
# Visible isn't proof he can see it (a covered window's tab reports visible): his keyboard must work.
python3 $H/keys.py "$VNC" ctrl+l pause 'example.org/typed-after\n'; expect "... and his keyboard reaches his tab" 2 example.org/typed-after
# An agent's new window holds the keyboard for a few ms while his page still reports focus; none
# of those windows may be learned as his (their dialogs would then keep his screen and keys).
for i in $(seq 10); do agent_tab "https://example.net/stress-$i-"; done
stuck=0
for i in $(seq 10); do
  node $H/front.mjs "$PORT" alert "stress-$i-"; node $H/front.mjs "$PORT" activate "stress-$i-"; sleep 1.2
  python3 $H/keys.py "$VNC" ctrl+l pause "example.org/stress-$i-typed\n"; sleep 1.5
  [[ $(front) == *"example.org/stress-$i-typed"* ]] || stuck=$((stuck+1))
done
[ $stuck = 0 ] && echo "ok    10 agent windows' dialogs: his keyboard reaches his tab every time" || { echo "FAIL  $stuck of 10 agent windows' dialogs kept his keyboard"; fails=$((fails+1)); }
# A new window of his starts in its address bar (no page has the keyboard), as an agent opens a tab.
python3 $H/keys.py "$VNC" ctrl+n pause pause 'example.org/new-window\n' & KP=$!
sleep 0.5; agent_tab https://example.net/during-new; wait $KP; expect "his new window (ctrl+N) while an agent opens a tab" 2 example.org/new-window
# While he watches, another agent's clicks are refused: a click raises its window, and his keys
# (a password) would land in that page.
LIVE=$(grep -o 'live 127.0.0.1:[0-9]*' "$XDG_RUNTIME_DIR/serve.log" | cut -d: -f2)
TOKEN=$($BX handoff -p $P -s web-a0000001 | jq -r .url | sed 's|.*/live/||')
must $BX ab -p $P -s web-c0000001 -- open https://example.net/clicker
must $BX ab -p $P -s web-c0000001 -- eval "document.body.innerHTML = '<input id=t>'"; sleep 1.5
node $H/front.mjs "$PORT" field example.org/new-window
node $H/viewer.mjs "$LIVE" "$TOKEN" & VW=$!; sleep 1
python3 $H/keys.py "$VNC" slow:abcdefghijklmnopqrstuvwxyz0123456789 & KP=$!
refused=0; for i in 1 2 3; do sleep 0.5; out=$($BX ab -p $P -s web-c0000001 -- click '#t' 2>&1); [[ $out == *handoff* ]] && refused=$((refused+1)); done
wait $KP; sleep 0.5; viewer=$(kill -0 $VW 2>/dev/null && echo up || echo down); kill $VW 2>/dev/null
mine=$(node $H/front.mjs "$PORT" value example.org/new-window); theirs=$(node $H/front.mjs "$PORT" eval example.net/clicker "t.value")
[ "$mine" = abcdefghijklmnopqrstuvwxyz0123456789 ] && [ -z "$theirs" ] && [ $refused = 3 ] && echo "ok    another agent's clicks while he types are refused; no key leaks" \
  || { echo "FAIL  clicks while he types: his field '$mine', theirs '$theirs', refused $refused/3, viewer $viewer, token ${#TOKEN} chars"; fails=$((fails+1)); }
# The same for another agent switching tabs: Chrome raises that tab's window over his (the
# keyboard stays), so his screen would show C's page. His window (titled his-page) must stay on
# top. C's second tab came from a link, so it shares C's window and shows only once selected:
# after he leaves, C's next command must find the tab it last switched to shown.
ontop() { xwininfo -display "$XDISPLAY" -root -children | grep -m1 -o '"[^"]*- Google Chrome"'; }
tabid() { $BX ab -p $P -s web-c0000001 -- tab list --json | jq -r ".data.tabs[] | select($1) | .tabId"; }
CT=$(tabid .active)
must $BX ab -p $P -s web-c0000001 -- eval "document.body.insertAdjacentHTML('beforeend', '<a id=l target=_blank href=https://example.net/sibling>s</a>')"
must $BX ab -p $P -s web-c0000001 -- click '#l'; sleep 1; CT2=$(tabid '.url | test("sibling")')
must $BX ab -p $P -s web-c0000001 -- tab "$CT"; must $BX ab -p $P -s web-c0000001 -- eval "t.value = ''; t.focus()"
node $H/front.mjs "$PORT" eval example.org/new-window "document.title = 'his-page'" >/dev/null
node $H/front.mjs "$PORT" field example.org/new-window
node $H/viewer.mjs "$LIVE" "$TOKEN" & VW=$!; sleep 1
python3 $H/keys.py "$VNC" slow:abcdefghijklmnopqrstuvwxyz0123456789 & KP=$!
shown=0; for t in "$CT2" "$CT" "$CT2"; do
  sleep 0.4; $BX ab -p $P -s web-c0000001 -- tab "$t" >/dev/null 2>&1
  [ "$(ontop)" = '"his-page - Google Chrome"' ] || shown=$((shown+1))
done
wait $KP; sleep 0.5; kill $VW 2>/dev/null; wait $VW 2>/dev/null; sleep 0.5
mine=$(node $H/front.mjs "$PORT" value example.org/new-window); theirs=$(node $H/front.mjs "$PORT" eval example.net/clicker "t.value")
vis=$($BX ab -p $P -s web-c0000001 -- eval "location.pathname + ' ' + document.visibilityState" 2>&1)
[ "$mine" = abcdefghijklmnopqrstuvwxyz0123456789 ] && [ -z "$theirs" ] && [ $shown = 0 ] && [[ $vis == *"/sibling visible"* ]] && echo "ok    another agent's tab switches while he types stay behind his window, and apply after" \
  || { echo "FAIL  tab switches while he types: his window not on top $shown/3 (last $(ontop)), after: '$vis', his field '$mine', theirs '$theirs'"; fails=$((fails+1)); }
must $BX ab -p $P -s web-c0000001 -- tab close "$CT2"; must $BX ab -p $P -s web-c0000001 -- tab "$CT"
# Another agent's new tabs while he types open behind his window, so they take none of his keys.
abc=abcdefghijklmnopqrstuvwxyz0123456789; node $H/front.mjs "$PORT" field example.org/new-window
node $H/viewer.mjs "$LIVE" "$TOKEN" & VW=$!; sleep 1
abc=$abc$abc$abc$abc$abc$abc; python3 $H/keys.py "$VNC" slow:$abc & KP=$!
n=0 OP=(); while kill -0 $KP 2>/dev/null; do n=$((n+1)); $BX ab -p $P -s web-d$(printf %07d $n) -- open https://example.net/typing-$n >/dev/null 2>&1 & OP+=($!); sleep 0.4; done
wait $KP "${OP[@]}"; sleep 0.5; kill $VW 2>/dev/null
mine=$(node $H/front.mjs "$PORT" value example.org/new-window)
opened=$(curl -s "http://127.0.0.1:$PORT/json" | jq '[.[] | select(.url | test("typing-"))] | length')
[ "$mine" = $abc ] && echo "ok    another agent's $opened new tabs while he types take none of his keys" \
  || { echo "FAIL  $opened new tabs while he types: his field '$mine'"; fails=$((fails+1)); }
for i in $(seq $n); do $BX ab -p $P -s web-d$(printf %07d $i) -- tab close >/dev/null 2>&1; done
must $BX ab -p $P -s web-c0000001 -- click '#t'   # after he leaves, clicks work again
# His real live page, in a browser: clicks wait while it's shown, go through while it's hidden
# behind another tab (paused), and wait again once it's shown.
V="$BX ab -p viewer -s web-v0000001 --"; gate() { $BX ab -p $P -s web-c0000001 -- click '#t' 2>&1 | grep -c "Nand is typing"; }
must $V open "http://127.0.0.1:$LIVE/live/$TOKEN"; sleep 3; shown=$(gate)
VT=$($V tab list --json | jq -r '.data.tabs[] | select(.url | test("/live/")) | .tabId')
must $V eval "document.body.insertAdjacentHTML('beforeend', '<a id=away target=_blank href=about:blank>away</a>')"
must $V click '#away'; sleep 2; hidden=$(gate)
must $V tab "$VT"; sleep 3; back=$(gate); st=$($V eval "document.getElementById('status').textContent" 2>&1)
[ "$shown$hidden$back" = 101 ] && echo "ok    live page holds clicks while shown, not while hidden" \
  || { echo "FAIL  live page gate shown/hidden/shown-again: $shown$hidden$back (want 101), status $st"; fails=$((fails+1)); }
$BX stop -p viewer >/dev/null 2>&1
# A viewer that stops answering (a laptop asleep) stops holding clicks within ~60 s.
node $H/viewer.mjs "$LIVE" "$TOKEN" & VW=$!; sleep 1; before=$(gate); kill -STOP $VW; sleep 65; after=$(gate); kill -9 $VW 2>/dev/null
[ "$before$after" = 10 ] && echo "ok    a silent viewer stops holding clicks" || { echo "FAIL  silent viewer gate before/after: $before$after (want 10)"; fails=$((fails+1)); }
$BX handoff -p $P --cancel --id "$ID" >/dev/null
ID=$($BX handoff -p $P -s web-a0000001 | jq -r .id); note_vnc; sleep 1
node $H/front.mjs "$PORT" popup;                      expect "Nand's popup in front" 1 example.org/popup
agent_tab https://example.org/info;                        expect "agent tab -> Nand's popup" 1.5 example.org/popup
$BX handoff -p $P -s web-a0000001 >/dev/null;         expect "repeat handoff leaves the popup in front" 1 example.org/popup
# His sign-in popup closes; the agent window it covered must not be what he sees.
curl -s "http://127.0.0.1:$PORT/json/close/$(curl -s "http://127.0.0.1:$PORT/json" | jq -r '.[] | select(.url == "https://example.org/popup") | .id')" >/dev/null
sleep 1; python3 $H/keys.py "$VNC" ctrl+l pause 'example.org/after-popup\n'; expect "his popup closes -> his tab, not the agent window under it" 2 example.org/after-popup
# With a popup smaller than the screen (popups open full-screen here, but a page can resize its
# own), he clicks the main window's address bar beside it, an agent opens a tab, he types.
node $H/front.mjs "$PORT" popup; sleep 1; node $H/front.mjs "$PORT" shrink example.org/popup; sleep 0.4
python3 $H/keys.py "$VNC" click:725,61 pause; agent_tab https://example.net/beside
python3 $H/keys.py "$VNC" 'example.org/main-bar\n'; expect "his main address bar beside his popup, as an agent opens a tab" 2 example.org/main-bar
$BX handoff -p $P --cancel --id "$ID" >/dev/null
$BX stop -p bare >/dev/null 2>&1
$BX handoff -p bare >/dev/null 2>&1 && { echo "FAIL  handoff without a tab was accepted"; fails=$((fails+1)); } \
  || { [ "$($BX list | jq '[.running[] | select(.profile == "bare")] | length')" = 0 ] && echo "ok    handoff needs a tab, and starts nothing without one" || { echo "FAIL  bare handoff started a browser"; fails=$((fails+1)); }; }
$BX handoff -p bare --url example.org >/dev/null 2>&1 || [ "$($BX list | jq '[.running[] | select(.profile == "bare")] | length')" != 0 ] \
  && { echo "FAIL  handoff --url on a stopped profile started it or passed"; fails=$((fails+1)); } || echo "ok    handoff --url on a stopped profile fails without starting it"
$BX check -p bare -s web-x >/dev/null 2>&1 || [ "$($BX list | jq '[.running[] | select(.profile == "bare")] | length')" != 0 ] \
  && { echo "FAIL  check -s on a stopped profile started it or passed"; fails=$((fails+1)); } || echo "ok    check -s on a stopped profile fails without starting it"
$BX handoff -p $P -s web-typo0001 >/dev/null 2>&1 && { echo "FAIL  handoff on a session with no page was accepted"; fails=$((fails+1)); } || echo "ok    handoff refuses a session with no page (typo)"
# An agent's own agent-browser namespace (variable or config file) doesn't hide its session from bx.
mkdir -p "$HOME/.agent-browser"; echo '{"namespace":"cfg-ns"}' > "$HOME/.agent-browser/config.json"
must env AGENT_BROWSER_NAMESPACE=agent-ns $BX ab -p $P -s web-ns000001 -- open https://example.com/ns
AGENT_BROWSER_NAMESPACE=other-ns $BX check -p $P -s web-ns000001 >/dev/null 2>&1 && echo "ok    check finds a session opened under an agent-browser namespace" \
  || { echo "FAIL  check lost a session opened under an agent-browser namespace"; fails=$((fails+1)); }
$BX ab -p $P -s web-ns000002 -- --namespace x open https://example.com/ns2 >/dev/null 2>&1 && { echo "FAIL  bx ab accepted --namespace"; fails=$((fails+1)); } || echo "ok    bx ab refuses agent-browser's --namespace"
$BX ab -p $P -s web-ns000002 -- open https://example.com/ns2 --session other >/dev/null 2>&1 && { echo "FAIL  bx ab accepted --session"; fails=$((fails+1)); } || echo "ok    bx ab refuses a second --session"
# --restore (or its variable) would save the whole profile's cookies to a plaintext file.
$BX ab -p $P -s web-ns000002 -- --restore open https://example.com/ns2 >/dev/null 2>&1 && { echo "FAIL  bx ab accepted --restore"; fails=$((fails+1)); } || echo "ok    bx ab refuses --restore"
AGENT_BROWSER_RESTORE=1 $BX ab -p $P -s web-ns000001 -- eval 1 >/dev/null 2>&1
[ -z "$(ls -A "$HOME/.agent-browser/sessions" 2>/dev/null)" ] && echo "ok    AGENT_BROWSER_RESTORE saves no cookies" || { echo "FAIL  AGENT_BROWSER_RESTORE saved a session file"; fails=$((fails+1)); }
must $BX ab -p $P -s web-ns000001 -- eval "document.body.innerHTML = '<input id=x>'"
$BX ab -p $P -s web-ns000001 -- fill '#x' -- '--namespace=dummy' >/dev/null 2>&1 && [ "$($BX ab -p $P -s web-ns000001 -- eval 'x.value' 2>&1 | tr -d '"')" = --namespace=dummy ] \
  && echo "ok    a fill value that looks like --namespace passes" || { echo "FAIL  a fill value '--namespace=dummy' was refused"; fails=$((fails+1)); }
# check doesn't wait for the session's running command.
$BX ab -p $P -s web-ns000001 -- wait 8000 >/dev/null 2>&1 & WP=$!; sleep 1
t0=$(date +%s%N); $BX check -p $P -s web-ns000001 >/dev/null 2>&1; ms=$(( ($(date +%s%N) - t0) / 1000000 )); wait $WP
[ $ms -lt 3000 ] && echo "ok    check doesn't wait behind the session's running command (${ms} ms)" || { echo "FAIL  check waited ${ms} ms behind the session's command"; fails=$((fails+1)); }
n0=$(curl -s "http://127.0.0.1:$PORT/json" | jq '[.[] | select(.type == "page")] | length')
$BX check -p $P -s web-typo0002 >/dev/null 2>&1 && { echo "FAIL  check on a typo'd session was accepted"; fails=$((fails+1)); } \
  || { [ "$(curl -s "http://127.0.0.1:$PORT/json" | jq '[.[] | select(.type == "page")] | length')" = "$n0" ] && echo "ok    check refuses a typo'd session without opening a tab" || { echo "FAIL  check on a typo'd session opened a tab"; fails=$((fails+1)); }; }
# Agents' tabs have windows of their own, so a tab under other windows still renders.
S=$XDG_RUNTIME_DIR/shot.png; t0=$(date +%s%N); $BX shot -p $P -s web-a0000001 "$S" >/dev/null 2>&1; ms=$(( ($(date +%s%N) - t0) / 1000000 ))
t0=$(date +%s%N); $BX shot -p $P -s web-a0000001 "$S" >/dev/null 2>&1; again=$?; ms2=$(( ($(date +%s%N) - t0) / 1000000 ))
[ "$(stat -c %a "$S" 2>/dev/null)" = 600 ] && [ $ms -lt 3000 ] && [ $again -ne 0 ] && [ $ms2 -lt 1000 ] && echo "ok    bx shot: background tab in ${ms} ms, 0600, refuses to overwrite" || { echo "FAIL  bx shot (${ms} ms, mode $(stat -c %a "$S" 2>/dev/null), overwrite exit $again in ${ms2} ms)"; fails=$((fails+1)); }
# The agents' relay keeps Chrome's handshake checks: secret path, no Origin (web pages), local Host.
AWS=$($BX start -p $P | jq -r .agent_ws); hs() { curl -s -o /dev/null -w '%{http_code}' --max-time 3 -H 'Connection: Upgrade' -H 'Upgrade: websocket' -H 'Sec-WebSocket-Version: 13' -H 'Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==' "$@"; }
U=${AWS/ws:/http:}; R=${U%/devtools*}
codes="$(hs "$U") $(hs "$R/devtools/browser/x") $(hs -H 'Origin: https://evil.example' "$U") $(hs -H 'Host: evil.example' "$U")"
[ "$codes" = "101 403 403 403" ] && echo "ok    relay refuses wrong path, web origins and foreign hosts" || { echo "FAIL  relay handshake codes: $codes (want 101 403 403 403)"; fails=$((fails+1)); }
# A handoff starts on the agent's page, not on a link it opened in a new tab, even after another
# agent took the screen; a sign-in popup it opened stays above it.
must $BX ab -p $P -s web-a0000006 -- open https://example.com/captcha
must $BX ab -p $P -s web-a0000006 -- eval "document.body.innerHTML = '<a id=terms href=https://example.org/terms target=_blank>terms</a>'"
must $BX ab -p $P -s web-a0000006 -- click '#terms'; agent_tab https://example.net/other; sleep 1
ID=$($BX handoff -p $P -s web-a0000006 | jq -r .id); note_vnc; expect "handoff lands on the agent's page, not its new-tab link" 1 example.com/captcha
must $BX ab -p $P -s web-a0000006 -- tab close; sleep 1.5
st=$($BX wait -p $P --id "$ID" --timeout 2 | jq -r .handoff); [ "$st" = cancelled ] && echo "ok    closing it cancels, though its new-tab link is still open" || { echo "FAIL  handoff after closing the agent's tab (its new-tab link open): $st"; fails=$((fails+1)); $BX handoff -p $P --cancel --id "$ID" >/dev/null; }
# An agent's sign-in popup whose page has no keyboard at handoff (a dialog, a passkey prompt): the
# popup, not its covered opener, is the window he starts in and gets back.
must $BX ab -p $P -s web-a0000008 -- open https://example.com/opener2
must $BX ab -p $P -s web-a0000008 -- eval "document.body.innerHTML = '<button id=go>sign in</button>'; go.onclick = () => window.open('https://example.org/auth2', 'auth2', 'popup')"
must $BX ab -p $P -s web-a0000008 -- click '#go'; sleep 1
node $H/front.mjs "$PORT" eval example.org/auth2 "document.title = 'auth-popup'; setTimeout(() => confirm('x'), 100), 1" >/dev/null
agent_tab https://example.net/cover2; sleep 1
ID=$($BX handoff -p $P -s web-a0000008 | jq -r .id); note_vnc; sleep 1
agent_tab https://example.net/after2; expect "agent's popup with a dialog at handoff stays on top of its opener" 1.5 auth-popup
$BX handoff -p $P --cancel --id "$ID" >/dev/null
# An agent opened a file picker (then another agent's window covered it) and hands off: the
# picker must come back and be his to type into.
must $BX ab -p $P -s web-a0000007 -- open https://example.org/upload
node $H/front.mjs "$PORT" openpick example.org/upload; sleep 1.5; agent_tab https://example.net/over-picker; sleep 1
ID=$($BX handoff -p $P -s web-a0000007 | jq -r .id); note_vnc; sleep 1
python3 $H/keys.py "$VNC" ctrl+l pause '/etc/hostname\n'; sleep 1.5
[ "$(node $H/front.mjs "$PORT" picked example.org/upload)" = hostname ] && echo "ok    handoff on an agent's open file picker keeps it his" || { echo "FAIL  handoff buried the agent's file picker"; fails=$((fails+1)); }
$BX handoff -p $P --cancel --id "$ID" >/dev/null
must $BX ab -p $P -s web-a0000005 -- open https://example.com/opener
must $BX ab -p $P -s web-a0000005 -- eval "document.body.innerHTML = '<button id=go>sign in</button>'; go.onclick = () => window.open('https://example.org/oauth', 'auth', 'popup')"
must $BX ab -p $P -s web-a0000005 -- click '#go'; agent_tab https://example.net/other2; sleep 1
ID=$($BX handoff -p $P -s web-a0000005 | jq -r .id); note_vnc; expect "agent's popup stays in front at handoff" 1 example.org/oauth
agent_tab https://example.org/later;                  expect "agent tab -> the popup" 1.5 example.org/oauth
# He never touched the opener (the popup covers it): another agent's dialog window must not be
# taken for it, and his typing stays in the popup.
node $H/front.mjs "$PORT" field example.org/oauth; python3 $H/keys.py "$VNC" abc
agent_tab https://example.net/oauth-dialog; sleep 1
node $H/front.mjs "$PORT" alert oauth-dialog; node $H/front.mjs "$PORT" activate oauth-dialog; sleep 1.5
python3 $H/keys.py "$VNC" xyz; sleep 0.5
[ "$(node $H/front.mjs "$PORT" value example.org/oauth)" = abcxyz ] && echo "ok    agent's popup handoff: another agent's dialog -> his keys stay in the popup" || { echo "FAIL  agent's popup handoff: another agent's dialog took his keys"; fails=$((fails+1)); }
$BX handoff -p $P --cancel --id "$ID" >/dev/null
# Right after a cancel (well inside the focus task's old 500 ms poll), another tab takes the screen.
node $H/front.mjs "$PORT" activate example.edu;        expect "a cancelled handoff no longer takes the screen" 1 example.edu
# Closing his last tab ends the handoff.
$BX ab -p $P -s web-a0000009 -- open https://example.com/solo >/dev/null 2>&1
ID=$($BX handoff -p $P -s web-a0000009 | jq -r .id); note_vnc; $BX ab -p $P -s web-a0000009 -- tab close >/dev/null 2>&1; sleep 1.5
st=$($BX wait -p $P --id "$ID" --timeout 2 | jq -r .handoff); [ "$st" = cancelled ] && echo "ok    closing the handoff tab cancels it" || { echo "FAIL  handoff after closing its tab: $st"; fails=$((fails+1)); }
$BX stop -p $P >/dev/null 2>&1
# Every x11vnc run must leave no SysV shared memory behind (they once exhausted the system limit).
leaked=$(ipcs -mp | awk -v pids=" ${VNCPIDS[*]} " 'NR>3 && index(pids, " " $3 " ") {n++} END {print n+0}')
if [ "${#VNCPIDS[@]}" -eq 0 ]; then echo "FAIL  no x11vnc seen"; fails=$((fails+1))
elif [ "$leaked" -gt 0 ]; then echo "FAIL  x11vnc left $leaked shared memory segments"; fails=$((fails+1))
else echo "ok    no shared memory left by x11vnc"; fi
echo "$fails failure(s)"; exit $((fails > 0))
