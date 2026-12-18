// 在指定 WebView2 target 里执行 JS 并打印结果（支持 awaitPromise）
// 用法: node tools/cdp-eval.js "<表达式>" [titleSubstring]
const PORT = process.env.CDP_PORT || 9333;
const expr = process.argv[2] || '1+1';
const match = process.argv[3] || 'QuickCaps';

(async () => {
  const list = await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json();
  const target = list.find((t) => t.type === 'page' && (t.title || '').includes(match));
  if (!target) {
    console.error('target not found:', list.map((t) => t.title));
    process.exit(1);
  }
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((res) => ws.addEventListener('open', res));
  const id = 1;
  const result = await Promise.race([
    new Promise((resolve) => {
      ws.addEventListener('message', (ev) => {
        const m = JSON.parse(ev.data);
        if (m.id === id) resolve(m);
      });
      ws.send(
        JSON.stringify({
          id,
          method: 'Runtime.evaluate',
          params: { expression: expr, awaitPromise: true, returnByValue: true, userGesture: true },
        })
      );
    }),
    new Promise((r) => setTimeout(() => r({ timeout: true }), 8000)),
  ]);
  console.log(JSON.stringify(result, null, 2).slice(0, 2000));
  ws.close();
})();
