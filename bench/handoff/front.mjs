// Prints the URL of the tab that is in front (visible), or acts like Nand/another agent:
//   node front.mjs <port>                 which tab is visible
//   node front.mjs <port> popup           the front tab opens a sign-in popup (with opener)
const [port, cmd] = process.argv.slice(2);
const pages = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).filter(p => p.type === "page");
const evalIn = (p, expression) => new Promise(res => {
  const ws = new WebSocket(p.webSocketDebuggerUrl);
  ws.onopen = () => ws.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: { expression, returnByValue: true, userGesture: true } }));
  ws.onmessage = m => { res(JSON.parse(m.data).result?.result?.value); ws.close(); };
  setTimeout(() => res(null), 2000);
});
const visible = [];
for (const p of pages) if ((await evalIn(p, "document.visibilityState")) === "visible") visible.push(p);
if (cmd === "popup") await evalIn(visible[0], "window.open('https://example.org/popup', 'signin', 'popup,width=500,height=600') && 1");
else console.log(visible.map(p => p.url).join(" ") || "none");
