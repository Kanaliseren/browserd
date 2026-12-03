# Minimal RFB client: sends ctrl+T over x11vnc's unix socket, like Nand's keyboard in the live view.
import socket, struct, sys, time
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1])
s.recv(12); s.sendall(b"RFB 003.008\n")
n = s.recv(1)[0]; types = s.recv(n)
s.sendall(bytes([1]))                      # security: None
assert struct.unpack(">I", s.recv(4))[0] == 0
s.sendall(bytes([1]))                      # ClientInit shared
hdr = s.recv(24); name_len = struct.unpack(">I", hdr[20:24])[0]; s.recv(name_len)
def key(sym, down): s.sendall(struct.pack(">BBxxI", 4, 1 if down else 0, sym))
CTRL, T = 0xffe3, 0x74
key(CTRL, True); key(T, True); key(T, False); key(CTRL, False)  # argv[2] names the combo; only ctrl+t so far
time.sleep(0.3); s.close()
