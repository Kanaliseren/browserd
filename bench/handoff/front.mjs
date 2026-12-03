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
// The visible tab that has focus, else the visible one (a ctrl+T tab's keyboard is in the address
// bar, so its page has no focus). A tab an agent keeps live also reports "visible".
const states = [];
for (const p of pages) states.push([p, await evalIn(p, "[document.visibilityState, document.hasFocus()]")]);
const focused = states.filter(([, s]) => s?.[0] === "visible" && s[1]).map(([p]) => p);
visible.push(...(focused.length ? focused : states.filter(([, s]) => s?.[0] === "visible").map(([p]) => p)));
if (cmd === "popup") await evalIn(visible[0], "window.open('https://example.org/popup', 'signin', 'popup,width=500,height=600') && 1");
else console.log(visible.map(p => p.url).join(" ") || "none");
