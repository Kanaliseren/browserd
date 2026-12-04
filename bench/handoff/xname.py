# Prints the title of the window holding the keyboard on X display argv[1] (":N"), resolved to its
# top-level window and, for a dialog of Chrome's own, to the window it belongs to.
import ctypes as C, subprocess, sys
x = C.CDLL("libX11.so.6")
x.XOpenDisplay.restype = C.c_void_p
x.XOpenDisplay.argtypes = [C.c_char_p]
d = C.c_void_p(x.XOpenDisplay(sys.argv[1].encode()))
w, revert = C.c_ulong(), C.c_int()
x.XGetInputFocus(d, C.byref(w), C.byref(revert))
root, parent, kids, n = C.c_ulong(), C.c_ulong(), C.POINTER(C.c_ulong)(), C.c_uint()
while x.XQueryTree(d, w, C.byref(root), C.byref(parent), C.byref(kids), C.byref(n)) and parent.value not in (0, root.value):
    w = C.c_ulong(parent.value)
owner = C.c_ulong()
if x.XGetTransientForHint(d, w, C.byref(owner)) and owner.value:
    w = owner
# Chrome names its windows only in _NET_WM_NAME (UTF-8), which XFetchName doesn't read.
out = subprocess.run(["xprop", "-display", sys.argv[1], "-id", str(w.value), "_NET_WM_NAME"], capture_output=True, text=True).stdout
print(out.split("=", 1)[1].strip().strip('"') if "=" in out else "")
