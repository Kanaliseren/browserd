# Minimal RFB client: types over x11vnc's unix socket, like Nand's keyboard in the live view.
# Usage: keys.py <socket> <step>...   step: a combo ("ctrl+t", "ctrl+shift+tab"), "pause" (1 s, as a
# person hesitates), "click:<x>,<y>" (left click on the screen), "slow:<text>" (80 ms a key, as a
# person types), or any text ("\n" = Enter)
import socket, struct, sys, time
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1])
s.recv(12); s.sendall(b"RFB 003.008\n")
n = s.recv(1)[0]; s.recv(n)
s.sendall(bytes([1]))                      # security: None
assert struct.unpack(">I", s.recv(4))[0] == 0
s.sendall(bytes([1]))                      # ClientInit shared
hdr = s.recv(24); s.recv(struct.unpack(">I", hdr[20:24])[0])
def key(sym, down): s.sendall(struct.pack(">BBxxI", 4, 1 if down else 0, sym))
def tap(sym): key(sym, True); key(sym, False)
MODS = {"ctrl": 0xffe3, "shift": 0xffe1}
for step in sys.argv[2:]:
    *mods, last = step.split("+")
    if step == "pause":
        time.sleep(1)
    elif step.startswith("slow:"):
        for ch in step[5:]:
            tap(ord(ch)); time.sleep(0.08)
    elif step.startswith("click:"):
        x, y = map(int, step[6:].split(","))
        for buttons in (0, 1, 0): s.sendall(struct.pack(">BBHH", 5, buttons, x, y)); time.sleep(0.05)
    elif mods and all(m in MODS for m in mods):
        for m in mods: key(MODS[m], True)
        tap(0xff09 if last == "tab" else ord(last))
        for m in reversed(mods): key(MODS[m], False)
    else:
        for ch in step.replace("\\n", "\n"):
            tap(0xff0d if ch == "\n" else ord(ch))
time.sleep(0.3); s.close()
