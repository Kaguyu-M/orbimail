<script lang="ts">
  // Body of a message. The HTML was cleaned by the backend; it is shown in a sandboxed frame:
  // no script runs, nothing is loaded (CSP), its styles stay inside. The parent sets the height,
  // opens links in the browser after checking them, and hands keys back to the application.
  import { IS_WINDOWS } from "./api";
  import { app } from "./app.svelte";
  import { tr } from "./i18n.svelte";
  import { theme } from "./theme.svelte";
  import { deceives } from "./links";

  let { html, dark = false, find = "" }: { html: string; dark?: boolean; find?: string } = $props();
  let el: HTMLIFrameElement | undefined = $state();
  let height = $state(60);
  let link = $state("");
  const paper = $derived(dark && theme.dark);

  const doc = $derived(`<!doctype html><html><head><meta charset="utf-8"><style>
html{overflow-x:auto;overflow-y:hidden}
body{margin:0;padding:12px 16px;font:14px/1.5 "Segoe UI",system-ui,"Noto Sans",sans-serif;color:#1e1e1e;background:#fff;overflow-wrap:break-word;display:flow-root}
img{max-width:100%;height:auto}pre{white-space:pre-wrap}a{color:#1a5fb4}
blockquote{margin:.6em 0 .6em .2em;padding-left:.9em;border-left:2px solid #c9bda6;color:#555}
mark.orbi{background:#ffe08a;color:#000}
${paper ? "html{background:#fff;filter:invert(.88) hue-rotate(180deg)}img,video{filter:invert(1) hue-rotate(180deg)}" : "html{background:#fff}"}
</style></head><body>${html}</body></html>`);

  function measure() {
    const d = el?.contentDocument;
    if (!d?.body) return;
    const h = Math.ceil(Math.max(d.body.getBoundingClientRect().height, d.body.scrollHeight * (d.body.scrollHeight > d.documentElement.clientHeight ? 1 : 0)));
    // the horizontal bar of a wide message takes some height
    const bar = d.documentElement.scrollWidth > d.documentElement.clientWidth ? 18 : 0;
    if (h && Math.abs(h + bar - height) > 1) height = Math.min(h + bar, 60000);
  }
  async function go(a: HTMLAnchorElement) {
    const url = a.getAttribute("href") ?? "";
    if (url.startsWith("#")) return a.ownerDocument.getElementById(url.slice(1))?.scrollIntoView();
    const real = deceives(a.textContent ?? "", url);
    if (real && !(await app.confirm(tr("Attention : le lien affiche « {text} » mais mène à « {host} ». C'est une ruse courante des messages frauduleux. Ouvrir quand même ?", { text: (a.textContent ?? "").trim().slice(0, 80), host: real }), tr("Ouvrir quand même")))) return;
    app.openLink(url);
  }
  function loaded() {
    const d = el?.contentDocument;
    if (!d) return;
    d.addEventListener("click", (e) => {
      const a = (e.target as Element).closest?.("a[href]") as HTMLAnchorElement | null;
      if (a) (e.preventDefault(), go(a));
      app.ctx = null;
    });
    d.addEventListener("auxclick", (e) => (e.target as Element).closest?.("a") && e.preventDefault());
    d.addEventListener("mouseover", (e) => (link = ((e.target as Element).closest?.("a[href]") as HTMLAnchorElement | null)?.getAttribute("href") ?? ""));
    d.addEventListener("pointerdown", () => window.dispatchEvent(new PointerEvent("pointerdown")));
    d.addEventListener("contextmenu", (e) => {
      const t = e.target as Element;
      const a = t.closest?.("a[href]") as HTMLAnchorElement | null;
      const sel = d.getSelection()?.toString() ?? "";
      e.preventDefault();
      const r = el!.getBoundingClientRect();
      app.ctx = {
        x: r.left + e.clientX, y: r.top + e.clientY,
        items: [
          { label: tr("Copier"), icon: "copy", disabled: !sel, action: () => navigator.clipboard.writeText(sel) },
          { label: tr("Tout sélectionner"), action: () => d.getSelection()?.selectAllChildren(d.body) },
          ...(a ? [{ sep: true } as const, { label: tr("Ouvrir le lien"), icon: "browser", action: () => go(a) }, { label: tr("Copier l'adresse du lien"), icon: "link", action: () => navigator.clipboard.writeText(a.getAttribute("href") ?? "") }] : []),
          ...(sel ? [{ sep: true } as const, { label: tr("Créer un événement avec ce texte"), icon: "calendar", action: () => (app.pick = null, app.newEvent(undefined, 60, { title: sel.slice(0, 120), description: sel })) }, { label: tr("Créer une tâche avec ce texte"), icon: "task", action: () => app.newTask(sel.slice(0, 120), { description: sel }) }] : []),
        ],
      };
    });
    // shortcuts keep working when the message has the focus
    d.addEventListener("keydown", (e) => {
      const { key, code, ctrlKey, altKey, shiftKey, metaKey } = e;
      if (ctrlKey && /^[ca]$/i.test(key)) return;
      if (!window.dispatchEvent(new KeyboardEvent("keydown", { key, code, ctrlKey, altKey, shiftKey, metaKey, bubbles: true, cancelable: true }))) e.preventDefault();
    });
    if (find) mark(d, find);
    const o = new ResizeObserver(measure);
    o.observe(d.body);
    d.querySelectorAll("img").forEach((i) => i.addEventListener("load", measure));
    measure();
  }
  /** Highlights the searched words. */
  function mark(d: Document, words: string) {
    const list = words.split(/\s+/).filter((w) => w.length > 2 && !/[:/]/.test(w) && !w.startsWith("-")).map((w) => w.replace(/["*]/g, "").replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
    if (!list.length) return;
    const re = new RegExp(`(${list.join("|")})`, "gi");
    const w = d.createTreeWalker(d.body, NodeFilter.SHOW_TEXT);
    const nodes: Text[] = [];
    while (w.nextNode() && nodes.length < 3000) if (re.test(w.currentNode.nodeValue ?? "")) nodes.push(w.currentNode as Text);
    for (const n of nodes) {
      if (n.parentElement?.closest("style")) continue;
      const f = d.createDocumentFragment();
      (n.nodeValue ?? "").split(re).forEach((t, i) => {
        if (i % 2) {
          const m = d.createElement("mark");
          m.className = "orbi";
          m.textContent = t;
          f.append(m);
        } else f.append(t);
      });
      n.replaceWith(f);
    }
  }
</script>

<svelte:window onresize={measure} />
<!-- WebKit (Linux) runs the listeners of the parent only with allow-scripts; the CSP of the page still forbids every script -->
<iframe bind:this={el} title={tr("Message")} sandbox={IS_WINDOWS ? "allow-same-origin" : "allow-same-origin allow-scripts"} srcdoc={doc} onload={loaded} style:height="{height}px" scrolling="auto"></iframe>
{#if link}<div class="link" class:bad={link.startsWith("http:")}>{link}</div>{/if}

<style>
  iframe { width: 100%; border: none; display: block; background: #fff; }
  .link { position: fixed; left: 0; bottom: 0; max-width: 70vw; padding: 2px 8px; font-size: 12px; background: var(--chrome); border: 1px solid var(--chrome-border-dark); z-index: 40; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .bad { color: var(--danger); }
</style>
