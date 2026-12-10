// Fernsteuerung des laufenden Takt über das Chrome DevTools Protocol.
import fs from 'node:fs';

const KEYS = {
  Escape: [27, 'Escape'], Enter: [13, 'Enter'], Tab: [9, 'Tab'], Backspace: [8, 'Backspace'], Delete: [46, 'Delete'],
  ArrowLeft: [37, 'ArrowLeft'], ArrowRight: [39, 'ArrowRight'], ArrowUp: [38, 'ArrowUp'], ArrowDown: [40, 'ArrowDown'],
  F5: [116, 'F5'], ',': [188, 'Comma'], ' ': [32, 'Space'],
};

export async function connect(port = 9334) {
  const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  const page = list.find((t) => t.type === 'page');
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((ok, fail) => ((ws.onopen = ok), (ws.onerror = fail)));
  let id = 0;
  const waiting = new Map();
  const logs = [];
  ws.onmessage = (m) => {
    const msg = JSON.parse(m.data);
    if (msg.id) {
      const w = waiting.get(msg.id);
      waiting.delete(msg.id);
      msg.error ? w.fail(new Error(JSON.stringify(msg.error))) : w.ok(msg.result);
    } else if (msg.method === 'Runtime.consoleAPICalled') {
      logs.push(`${msg.params.type}: ${msg.params.args.map((a) => a.value ?? a.description).join(' ')}`);
    } else if (msg.method === 'Runtime.exceptionThrown') {
      logs.push(`FEHLER: ${msg.params.exceptionDetails.exception?.description ?? msg.params.exceptionDetails.text}`);
    }
  };
  const send = (method, params = {}) =>
    new Promise((ok, fail) => (waiting.set(++id, { ok, fail }), ws.send(JSON.stringify({ id, method, params }))));
  await send('Runtime.enable');
  const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
  const ev = async (expression) => {
    const r = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  };
  const shot = async (file, clip) => {
    const r = await send('Page.captureScreenshot', { format: 'png', ...(clip ? { clip: { ...clip, scale: 1 } } : {}) });
    fs.writeFileSync(file, Buffer.from(r.data, 'base64'));
    return file;
  };
  const mouse = (type, x, y, extra = {}) =>
    send('Input.dispatchMouseEvent', { type, x, y, button: type === 'mouseMoved' && !extra.buttons ? 'none' : 'left', buttons: 0, clickCount: type === 'mouseMoved' ? 0 : 1, ...extra });
  const move = (x, y, buttons = 0) => mouse('mouseMoved', x, y, { buttons });
  const down = (x, y) => mouse('mousePressed', x, y, { buttons: 1 });
  const up = (x, y) => mouse('mouseReleased', x, y, { buttons: 0 });
  const click = async (x, y) => (await move(x, y), await down(x, y), await up(x, y));
  // Mitte eines Elements; `text` wählt unter mehreren Treffern das mit diesem Text
  const at = async (selector, text) => {
    const found = await ev(`(() => {
      const all = [...document.querySelectorAll(${JSON.stringify(selector)})];
      const el = ${text === undefined ? 'all[0]' : `all.find((e) => e.textContent.includes(${JSON.stringify(text)}))`};
      if (!el) return null;
      const r = el.getBoundingClientRect();
      return { x: r.x + r.width / 2, y: r.y + r.height / 2, left: r.x, top: r.y, width: r.width, height: r.height };
    })()`);
    if (!found) throw new Error(`nicht gefunden: ${selector} ${text ?? ''}`);
    return found;
  };
  const tap = async (selector, text) => {
    const p = await at(selector, text);
    await click(p.x, p.y);
    return p;
  };
  const drag = async (from, to, steps = 8) => {
    await move(from.x, from.y);
    await down(from.x, from.y);
    for (let i = 1; i <= steps; i++) {
      await move(from.x + ((to.x - from.x) * i) / steps, from.y + ((to.y - from.y) * i) / steps, 1);
      await sleep(16);
    }
    await up(to.x, to.y);
  };
  const key = async (name, { ctrl = false, shift = false, alt = false } = {}) => {
    const [code, physical] = KEYS[name] ?? [name.toUpperCase().charCodeAt(0), /^[a-z]$/i.test(name) ? `Key${name.toUpperCase()}` : `Digit${name}`];
    const modifiers = (alt ? 1 : 0) | (ctrl ? 2 : 0) | (shift ? 8 : 0);
    const text = name.length === 1 && !ctrl && !alt ? name : undefined;
    const base = { key: name, code: physical, windowsVirtualKeyCode: code, nativeVirtualKeyCode: code, modifiers };
    await send('Input.dispatchKeyEvent', { type: text ? 'keyDown' : 'rawKeyDown', ...base, text, unmodifiedText: text });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...base });
  };
  const type = (text) => send('Input.insertText', { text });
  const text = (selector) => ev(`[...document.querySelectorAll(${JSON.stringify(selector)})].map((e) => e.innerText.replace(/\\s+/g, ' ').trim())`);
  return { send, ev, shot, mouse, move, down, up, click, at, tap, drag, key, type, text, sleep, logs, close: () => ws.close() };
}
