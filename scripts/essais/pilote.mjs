// Two ways to drive the real application, with the same interface { eval, shot, close }:
// Windows through the DevTools of WebView2, Linux through WebKitWebDriver.
import fs from "node:fs";

/** Available in every script sent to the page. */
const HELPERS = `
const inv = window.__TAURI_INTERNALS__.invoke;
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const all = (s, e = document) => [...e.querySelectorAll(s)];
const one = (s, e = document) => e.querySelector(s);
const shown = (e) => e.getClientRects().length > 0;
const text = (e) => (e?.textContent ?? "").replace(/\\s+/g, " ").trim();
const until = async (what, f, ms = 20000) => {
  const end = Date.now() + ms;
  for (;;) {
    let v; try { v = await f(); } catch { v = null; }
    if (v) return v;
    if (Date.now() > end) throw new Error("attendu en vain : " + what);
    await wait(100);
  }
};
const button = (t, s = "button") => until("bouton « " + t + " »", () => all(s).find((b) => shown(b) && !b.disabled && (text(b).startsWith(t) || b.title === t)));
const click = async (t, s) => { (await button(t, s)).click(); await wait(250); };
const key = (k, code, o = {}, el = window) => el.dispatchEvent(new KeyboardEvent("keydown", { key: k, code, bubbles: true, cancelable: true, ...o }));
const type = (el, v) => { el.focus(); el.value = v; el.dispatchEvent(new Event("input", { bubbles: true })); el.dispatchEvent(new Event("change", { bubbles: true })); };
const choose = (el, label) => { const o = all("option", el).find((x) => text(x) === label); if (!o) throw new Error("choix absent : " + label); type(el, o.value); };
/** Types at the top of the message being written (its text lives in a frame). */
const write = async (t) => {
  const d = await until("l'éditeur", () => { const x = all(".cp iframe").find(shown)?.contentDocument; return x?.body?.isContentEditable && x; });
  await wait(400); const p = d.createElement("p"); p.textContent = t; d.body.prepend(p); d.body.dispatchEvent(new InputEvent("input", { bubbles: true }));
};
const field = (label, root = one(".modal")) => all("span", root).find((x) => text(x) === label && x.nextElementSibling)?.nextElementSibling;
const rows = () => all("[data-msg]").filter(shown);
const row = (t) => until("message « " + t + " » dans la liste", () => rows().find((x) => text(x).includes(t)));
const view = async (t) => { (await until("dossier « " + t + " »", () => all(".tree button.row").find((b) => shown(b) && b.title === t))).click(); await wait(500); };
if (!window.__errs) {
  window.__errs = [];
  // "ResizeObserver loop": a notice of the browser, without effect
  addEventListener("error", (e) => /^ResizeObserver loop/.test(e.message) || window.__errs.push(String(e.error?.stack ?? e.message).slice(0, 400)));
  addEventListener("unhandledrejection", (e) => window.__errs.push(String(e.reason?.stack ?? JSON.stringify(e.reason)).slice(0, 400)));
}
`;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
export async function poll(what, f, ms = 30000) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await Promise.resolve().then(f).catch(() => null);
    if (v) return v;
    if (Date.now() > end) throw new Error(`attendu en vain : ${what}`);
    await sleep(250);
  }
}

/** WebView2, started with --remote-debugging-port. */
export async function devtools(port) {
  const page = await poll("la fenêtre d'Orbimail", async () => (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((x) => x.type === "page" && /tauri/.test(x.url)));
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((ok, ko) => ((ws.onopen = ok), (ws.onerror = () => ko(new Error("DevTools : connexion refusée")))));
  let n = 0;
  const waiting = new Map();
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    waiting.get(m.id)?.(m);
    waiting.delete(m.id);
  };
  ws.onclose = () => waiting.forEach((f) => f({ error: { message: "l'application s'est fermée" } }));
  const call = async (method, params = {}) => {
    const m = await new Promise((r) => {
      waiting.set(++n, r);
      ws.send(JSON.stringify({ id: n, method, params }));
    });
    if (m.error) throw new Error(m.error.message);
    return m.result;
  };
  // the window exists before the page of the application is loaded
  await poll("l'interface d'Orbimail", async () => (await call("Runtime.evaluate", { expression: "!!(window.__TAURI_INTERNALS__ && document.querySelector('button'))", returnByValue: true })).result.value);
  return {
    async eval(js) {
      const r = await call("Runtime.evaluate", { expression: `(async () => {${HELPERS}\n${js}\n})()`, awaitPromise: true, returnByValue: true });
      if (r.exceptionDetails) throw new Error((r.exceptionDetails.exception?.description ?? r.exceptionDetails.text).split("\n")[0]);
      return r.result.value;
    },
    async shot(file) {
      fs.writeFileSync(file, Buffer.from((await call("Page.captureScreenshot", { format: "png" })).data, "base64"));
    },
    async close() {
      ws.close();
    },
  };
}

/** WebKitWebDriver: opening the session starts the application, closing it stops it. */
export async function webdriver(port, binary) {
  const base = `http://127.0.0.1:${port}`;
  const req = async (method, path, body) => {
    const r = await fetch(base + path, { method, headers: { "content-type": "application/json" }, body: body && JSON.stringify(body) });
    const { value } = await r.json();
    if (!r.ok) throw new Error(`${value?.error} : ${value?.message}`);
    return value;
  };
  await poll("WebKitWebDriver", () => fetch(`${base}/status`).then((r) => r.ok), 60000);
  const s = `/session/${(await req("POST", "/session", { capabilities: { alwaysMatch: { "webkitgtk:browserOptions": { binary, args: [] }, timeouts: { script: 90000 } } } })).sessionId}`;
  return {
    async eval(js) {
      const r = await req("POST", `${s}/execute/async`, {
        script: `const done = arguments[arguments.length - 1]; (async () => {${HELPERS}\n${js}\n})().then((v) => done({ v: v ?? null }), (e) => done({ e: String(e?.message ?? JSON.stringify(e)) }));`,
        args: [],
      });
      if (r.e) throw new Error(r.e);
      return r.v;
    },
    async shot(file) {
      fs.writeFileSync(file, Buffer.from(await req("GET", `${s}/screenshot`), "base64"));
    },
    close: () => req("DELETE", s),
  };
}
