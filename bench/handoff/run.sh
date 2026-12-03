#!/usr/bin/env bash
# Handoff focus regression test: real keypresses (RFB over x11vnc's socket) and other agents' tabs
# against a sandbox `bx serve` built from this checkout. Never touches the real service.
# Usage: bench/handoff/run.sh   (after `cargo build --release`)
set -uo pipefail
cd "$(dirname "$0")/../.."
BX=$PWD/target/release/bx H=$PWD/bench/handoff
export XDG_RUNTIME_DIR=$(mktemp -d) BX_LIVE_PORT=7659 BX_LIVE_USER=test@example
chmod 700 "$XDG_RUNTIME_DIR"
$BX serve >"$XDG_RUNTIME_DIR/serve.log" 2>&1 & SP=$!
P=handoff-test; fails=0
shm() { ipcs -m | awk 'NR>3 && $1 ~ /^0x/' | wc -l; }
SHM0=$(shm)
cleanup() { $BX stop -p $P >/dev/null 2>&1; kill $SP 2>/dev/null; wait $SP 2>/dev/null; rm -rf ~/.local/share/browserd/profiles/$P "$XDG_RUNTIME_DIR"; }
trap cleanup EXIT
sleep 1
front() { node $H/front.mjs "$PORT"; }
expect() { local got; sleep "$2"; got=$(front); if [[ $got == *"$3"* ]]; then echo "ok    $1"; else echo "FAIL  $1: front is $got, want $3"; fails=$((fails+1)); fi; }
agent_tab() { $BX ab -p $P -s "web-$(openssl rand -hex 4)" -- open "$1" >/dev/null 2>&1; }
$BX ab -p $P -s web-a0000001 -- open https://example.com/ >/dev/null 2>&1; PORT=$($BX port -p $P)
ID=$($BX handoff -p $P -s web-a0000001 | jq -r .id)
agent_tab https://example.net/;                       expect "agent tab during handoff -> handoff tab" 1.5 example.com
VNC=$XDG_RUNTIME_DIR/browserd/vnc-$P.sock
python3 $H/keys.py "$VNC" ctrl+t;                     expect "Nand ctrl+T stays in front" 1.5 chrome://newtab
agent_tab https://example.edu/;                       expect "agent tab -> Nand's new tab" 1.5 chrome://newtab
python3 $H/keys.py "$VNC" ctrl+t 'example.org/typed\n'; expect "ctrl+T and a typed URL at once" 2.5 example.org/typed
$BX handoff -p $P --cancel --id "$ID" >/dev/null
ID=$($BX handoff -p $P -s web-a0000001 | jq -r .id); sleep 1
node $H/front.mjs "$PORT" popup;                      expect "Nand's popup in front" 1 example.org/popup
agent_tab https://example.info/;                      expect "agent tab -> Nand's popup" 1.5 example.org/popup
$BX handoff -p $P -s web-a0000001 >/dev/null;         expect "repeat handoff leaves the popup in front" 1 example.org/popup
$BX handoff -p $P --cancel --id "$ID" >/dev/null
$BX stop -p $P >/dev/null 2>&1
# Every x11vnc run must leave no SysV shared memory behind (they once exhausted the system limit).
if [ "$(shm)" -gt "$SHM0" ]; then echo "FAIL  shared memory leaked: $SHM0 -> $(shm) segments"; fails=$((fails+1)); else echo "ok    no shared memory leaked"; fi
echo "$fails failure(s)"; exit $((fails > 0))
