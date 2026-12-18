// 给每个 WebView2 目标截图（带超时，永不挂死）
const fs = require('fs');
const path = require('path');

const PORT = process.env.CDP_PORT || 9333;
const OUT = process.argv[2] || path.join(__dirname, '..', 'shots');
const ONLY = process.argv[3] || '';
const AS = process.argv[4] || '';
fs.mkdirSync(OUT, { recursive: true });

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function shotTarget(t, idx) {
  const name = AS || (t.title || `page${idx}`).replace(/[\\/:*?"<>|·]/g, '_').replace(/\s+/g, '_') || `page${idx}`;
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  const opened = await Promise.race([
    new Promise((res) => ws.addEventListener('open', () => res(true))),
    sleep(3000).then(() => false),
  ]);
  if (!opened) {
    console.log(`[skip] ${name} 连接超时`);
    try { ws.close(); } catch {}
    return;
  }
  let id = 0;
  const call = (method, params = {}, timeout = 4000) =>
    Promise.race([
      new Promise((resolve) => {
        const myId = ++id;
        const onMsg = (ev) => {
          let m;
          try { m = JSON.parse(ev.data); } catch { return; }
          if (m.id === myId) {
            ws.removeEventListener('message', onMsg);
            resolve(m.result ?? null);
          }
        };
        ws.addEventListener('message', onMsg);
        ws.send(JSON.stringify({ id: myId, method, params }));
      }),
      sleep(timeout).then(() => null),
    ]);

  const text = await call('Runtime.evaluate', {
    expression: 'document.body ? document.body.innerText.slice(0,200) : "(no body)"',
    returnByValue: true,
  });
  const shot = await call('Page.captureScreenshot', { format: 'png' });
  if (shot?.data) {
    const file = path.join(OUT, `${name}.png`);
    fs.writeFileSync(file, Buffer.from(shot.data, 'base64'));
    console.log(`[shot] ${file} (${Math.round(shot.data.length / 1024)} KB)`);
  } else {
    console.log(`[no-shot] ${name}`);
  }
  const snippet = (text?.result?.value || '').replace(/\n/g, ' | ').slice(0, 120);
  console.log(`[text] ${name} :: ${snippet}`);
  try { ws.close(); } catch {}
}

(async () => {
  const list = await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json();
  let pages = list.filter((t) => t.type === 'page');
  if (ONLY) pages = pages.filter((t) => (t.title || '').includes(ONLY));
  console.log(`targets: ${pages.length}`);
  for (const [i, t] of pages.entries()) await shotTarget(t, i);
})().catch((e) => {
  console.error('cdp error:', e.message || e);
  process.exit(1);
});
