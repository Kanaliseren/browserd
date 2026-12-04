// Stays connected to a handoff's live view like Nand's browser does (RFB handshake over the
// WebSocket, then idle) until killed.   node viewer.mjs <live port> <token>
const [port, token] = process.argv.slice(2);
const ws = new WebSocket(`ws://127.0.0.1:${port}/live/${token}/ws`, ["binary"]);
ws.binaryType = "arraybuffer";
let buf = new Uint8Array(0), step = 0;
const send = bytes => ws.send(new Uint8Array(bytes));
ws.onmessage = ({ data }) => {
  const b = new Uint8Array(data), all = new Uint8Array(buf.length + b.length);
  all.set(buf); all.set(b, buf.length); buf = all;
  if (step === 0 && buf.length >= 12) { buf = buf.slice(12); send([..."RFB 003.008\n"].map(c => c.charCodeAt(0))); step = 1; }
  if (step === 1 && buf.length >= 1 && buf.length >= 1 + buf[0]) { buf = buf.slice(1 + buf[0]); send([1]); step = 2; }
  if (step === 2 && buf.length >= 4) { buf = buf.slice(4); send([1]); step = 3; }
  if (step === 3) buf = new Uint8Array(0); // server init and frames: not needed
};
ws.onclose = () => process.exit(1);
