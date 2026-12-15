<script lang="ts">
  // Rich text editor: an editable document in a sandboxed frame (no script), so the styles of a
  // quoted message never reach the application. The parent drives it with execCommand.
  import { untrack } from "svelte";
  import { api, IS_WINDOWS } from "./api";
  import { app } from "./app.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";

  let {
    html = $bindable(""),
    plain = false,
    minimal = false,
    onchange,
    onfiles,
    autofocus = false,
  }: { html?: string; plain?: boolean; minimal?: boolean; onchange?: () => void; onfiles?: (f: File[]) => void; autofocus?: boolean } = $props();

  let el: HTMLIFrameElement | undefined = $state();
  let fmt: Record<string, boolean> = $state({});
  let ready = false;
  const font = untrack(() => app.prefs.font);
  const px = untrack(() => app.prefs.fontSize);
  // the content is set once: the frame then lives its own life
  const src = untrack(
    () => `<!doctype html><html><head><meta charset="utf-8"><style>
html{background:#fff}body{margin:0;padding:12px 16px 40px;min-height:calc(100vh - 52px);font-family:${font};font-size:${px}px;line-height:1.45;color:#1e1e1e;outline:none;overflow-wrap:break-word}
p{margin:0 0 .35em}blockquote{margin:.5em 0 .5em .2em;padding-left:.9em;border-left:2px solid #c9bda6;color:#555}img{max-width:100%}table{border-collapse:collapse}a{color:#1a5fb4}pre{white-space:pre-wrap}
${plain ? "*{font-family:Consolas,'DejaVu Sans Mono',monospace!important;font-size:14px!important}" : ""}
</style></head><body contenteditable="true" spellcheck="${app.prefs.spell}">${html || "<p><br></p>"}</body></html>`,
  );
  export const doc = () => el?.contentDocument ?? null;
  export function focus() {
    el?.contentWindow?.focus();
    doc()?.body.focus();
  }
  export function exec(cmd: string, value?: string) {
    const d = doc();
    if (!d) return;
    d.body.focus();
    d.execCommand("styleWithCSS", false, "true");
    d.execCommand(cmd, false, value);
    changed();
  }
  export function insert(h: string) {
    exec("insertHTML", h);
  }
  /** Replaces everything. */
  export function set(h: string) {
    const d = doc();
    if (!d) return;
    d.body.innerHTML = h || "<p><br></p>";
    changed();
  }
  /** What the user typed: up to the signature or the quoted message. */
  function own(): Range | null {
    const d = doc();
    if (!d) return null;
    const r = d.createRange();
    r.selectNodeContents(d.body);
    const end = d.body.querySelector(".orbi-sign, .orbi-quote");
    if (end) r.setEndBefore(end);
    return r;
  }
  export function ownText(selection = true): string {
    const s = doc()?.getSelection();
    if (selection && s && !s.isCollapsed) return s.toString();
    const r = own();
    if (!r) return "";
    const box = document.createElement("div");
    box.append(r.cloneContents());
    box.querySelectorAll("br,p,div,li").forEach((x) => x.after("\n"));
    return (box.textContent ?? "").trim();
  }
  export function replaceText(text: string) {
    const d = doc();
    const s = d?.getSelection();
    if (!d || !s) return;
    const esc = (t: string) => t.replace(/&/g, "&amp;").replace(/</g, "&lt;");
    const h = text.trim().split(/\n{2,}/).map((p) => `<p>${esc(p).replace(/\n/g, "<br>")}</p>`).join("");
    if (s.isCollapsed || !d.body.contains(s.anchorNode)) {
      const r = own();
      if (!r) return;
      s.removeAllRanges();
      s.addRange(r);
    }
    insert(h);
  }
  function changed() {
    const d = doc();
    if (!d || !ready) return;
    html = d.body.innerHTML;
    onchange?.();
    status();
  }
  function status() {
    const d = doc();
    if (!d) return;
    const q = (c: string) => {
      try {
        return d.queryCommandState(c);
      } catch {
        return false;
      }
    };
    fmt = { bold: q("bold"), italic: q("italic"), underline: q("underline"), strike: q("strikeThrough"), ul: q("insertUnorderedList"), ol: q("insertOrderedList") };
  }
  const read = (f: Blob) =>
    new Promise<string>((ok, no) => {
      const r = new FileReader();
      r.onload = () => ok(String(r.result));
      r.onerror = () => no(r.error);
      r.readAsDataURL(f);
    });
  export async function images(files: File[]) {
    for (const f of files) insert(`<img src="${await read(f)}" alt="${f.name.replace(/["<>&]/g, "")}" style="max-width:100%">`);
  }
  async function paste(e: ClipboardEvent) {
    const c = e.clipboardData;
    if (!c) return;
    e.preventDefault();
    const files = [...c.files];
    const h = c.getData("text/html");
    const t = c.getData("text/plain");
    if (files.length && !h && !t) {
      const img = files.filter((f) => f.type.startsWith("image/"));
      if (!plain) await images(img);
      const rest = plain ? files : files.filter((f) => !img.includes(f));
      if (rest.length) onfiles?.(rest);
    } else if (h && !plain) insert(await api.htmlClean(h).catch(() => ""));
    else doc()?.execCommand("insertText", false, t), changed();
  }
  /** "key" + Tab writes the quick text of that name. */
  function expand(): boolean {
    const d = doc();
    const s = d?.getSelection();
    const n = s?.anchorNode;
    if (!d || !s?.isCollapsed || n?.nodeType !== 3) return false;
    const before = (n.nodeValue ?? "").slice(0, s.anchorOffset);
    const w = before.match(/(\S+)$/)?.[1];
    const q = w && app.lib.quicktext.find((x) => x.key === w);
    if (!q || !w) return false;
    s.setBaseAndExtent(n, s.anchorOffset - w.length, n, s.anchorOffset);
    insert(q.html);
    return true;
  }
  function loaded() {
    const d = doc();
    if (!d) return;
    ready = true;
    d.execCommand("defaultParagraphSeparator", false, "p");
    d.addEventListener("input", changed);
    d.addEventListener("selectionchange", status);
    d.addEventListener("paste", paste);
    d.addEventListener("pointerdown", () => window.dispatchEvent(new PointerEvent("pointerdown")));
    d.addEventListener("click", (e) => {
      const a = (e.target as Element).closest?.("a[href]");
      if (a) e.preventDefault();
      if (a && (e.ctrlKey || e.metaKey)) app.openLink(a.getAttribute("href")!);
    });
    d.addEventListener("keydown", (e) => {
      if (e.key === "Tab" && !e.ctrlKey && !e.altKey) {
        e.preventDefault();
        if (!expand()) exec(d.queryCommandState("insertUnorderedList") || d.queryCommandState("insertOrderedList") ? (e.shiftKey ? "outdent" : "indent") : "insertText", "    ");
        return;
      }
      // editing keys stay here, the others are the application's
      if ((e.ctrlKey || e.metaKey) && !e.altKey && /^[abciuvxyz]$/i.test(e.key) && !e.shiftKey) return;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") return void (e.preventDefault(), link());
      if (!e.ctrlKey && !e.altKey && !e.metaKey && !/^F\d+$|^Escape$/.test(e.key)) return;
      const { key, code, ctrlKey, altKey, shiftKey, metaKey } = e;
      if (!window.dispatchEvent(new KeyboardEvent("keydown", { key, code, ctrlKey, altKey, shiftKey, metaKey, bubbles: true, cancelable: true }))) e.preventDefault();
    });
    if (autofocus) {
      focus();
      const s = d.getSelection();
      const first = d.body.firstElementChild ?? d.body;
      s?.setPosition(first, 0);
    }
  }
  async function link() {
    const d = doc();
    const s = d?.getSelection();
    const r = s?.rangeCount ? s.getRangeAt(0).cloneRange() : null;
    const cur = (s?.anchorNode?.parentElement?.closest("a") as HTMLAnchorElement | null)?.getAttribute("href") ?? "https://";
    const u = await app.askText(tr("Lien"), tr("Adresse (vide pour retirer le lien)"), cur);
    if (u === null || !d) return;
    focus();
    if (r && s) (s.removeAllRanges(), s.addRange(r));
    const url = u.trim() && u.trim() !== "https://" ? (/^[a-z]+:/i.test(u.trim()) ? u.trim() : /@/.test(u) ? `mailto:${u.trim()}` : `https://${u.trim()}`) : "";
    if (!url) exec("unlink");
    else if (s?.isCollapsed) insert(`<a href="${url.replace(/"/g, "%22")}">${url.replace(/&/g, "&amp;").replace(/</g, "&lt;")}</a>`);
    else exec("createLink", url);
  }
  let picker: HTMLInputElement | undefined = $state();
  let saved: Range | null = null;
  let colorFor = "foreColor";
  const keep = () => {
    const s = doc()?.getSelection();
    saved = s?.rangeCount ? s.getRangeAt(0).cloneRange() : null;
  };
  function restore() {
    const s = doc()?.getSelection();
    focus();
    if (saved && s) (s.removeAllRanges(), s.addRange(saved));
  }
  const INK = ["#1e1e1e", "#6e6656", "#c0392b", "#d35400", "#b7950b", "#3c8d40", "#16808a", "#2e6fbd", "#7d4bc4", "#b03a7a"];
  const BACK = ["transparent", "#fff3a3", "#ffd9a8", "#c9f2c7", "#c7e8f5", "#e3d4f7", "#f9cfdd", "#e6e6e6"];
  const EMOJI = "😀 😊 😉 😂 🤔 😎 😅 😍 🙏 👍 👎 👏 💪 👋 🤝 🎉 ✅ ❌ ⚠️ ❓ ❗ 💡 📌 📎 📅 ⏰ 📞 📧 📈 💰 🚀 🔒 ❤️ ⭐ 🔥 ☕ 🍽️ 🚗 ✈️ 🏠".split(" ");
  let pop = $state("");
  function colour(c: string) {
    restore();
    exec(colorFor, c);
    pop = "";
  }
  function table() {
    const td = '<td style="border:1px solid #bbb;padding:4px 8px;min-width:60px"><br></td>';
    insert(`<table style="border-collapse:collapse">${`<tr>${td.repeat(3)}</tr>`.repeat(3)}</table><p><br></p>`);
  }
</script>

<svelte:window onpointerdown={(e) => pop && !(e.target as HTMLElement)?.closest?.(".pop,.hold") && (pop = "")} />

{#snippet b(icon: string, title: string, run: () => void, on: unknown = false)}
  <button type="button" class="t" class:on={!!on} {title} aria-label={title} onpointerdown={(e) => e.preventDefault()} onclick={run}><Icon name={icon} size={17} /></button>
{/snippet}

<div class="ed">
  {#if !plain}
    <div class="tools">
      {#if !minimal}
        <select title={tr("Police")} onchange={(e) => { restore(); exec("fontName", e.currentTarget.value); }} onpointerdown={keep}>
          {#each ["Calibri", "Arial", "Segoe UI", "Georgia", "Times New Roman", "Verdana", "Consolas"] as f (f)}<option style:font-family={f} selected={font.startsWith(f)}>{f}</option>{/each}
        </select>
        <select title={tr("Taille")} onpointerdown={keep} onchange={(e) => { restore(); exec("fontSize", e.currentTarget.value); }}>
          <option value="2">{tr("Petit")}</option><option value="3" selected>{tr("Normal")}</option><option value="5">{tr("Grand")}</option><option value="6">{tr("Titre")}</option>
        </select>
      {/if}
      {@render b("bold", tr("Gras"), () => exec("bold"), fmt.bold)}
      {@render b("italic", tr("Italique"), () => exec("italic"), fmt.italic)}
      {@render b("underline", tr("Souligné"), () => exec("underline"), fmt.underline)}
      {@render b("strike", tr("Barré"), () => exec("strikeThrough"), fmt.strike)}
      <span class="hold">
        {@render b("color", tr("Couleur du texte"), () => (keep(), (colorFor = "foreColor"), (pop = pop === "color" ? "" : "color")))}
        {@render b("marker", tr("Surligner"), () => (keep(), (colorFor = "hiliteColor"), (pop = pop === "back" ? "" : "back")))}
        {#if pop === "color" || pop === "back"}
          <div class="pop">{#each pop === "color" ? INK : BACK as c (c)}<button type="button" class="c" style:background={c} aria-label={c} onclick={() => colour(c)}></button>{/each}<input type="color" bind:this={picker} onchange={(e) => colour(e.currentTarget.value)} title={tr("Autre couleur")} /></div>
        {/if}
      </span>
      <i></i>
      {@render b("ul", tr("Liste à puces"), () => exec("insertUnorderedList"), fmt.ul)}
      {@render b("ol", tr("Liste numérotée"), () => exec("insertOrderedList"), fmt.ol)}
      {#if !minimal}
        {@render b("outdent", tr("Diminuer le retrait"), () => exec("outdent"))}
        {@render b("indent", tr("Augmenter le retrait"), () => exec("indent"))}
        {@render b("align_left", tr("Aligner à gauche"), () => exec("justifyLeft"))}
        {@render b("align_center", tr("Centrer"), () => exec("justifyCenter"))}
        {@render b("align_right", tr("Aligner à droite"), () => exec("justifyRight"))}
        <i></i>
        {@render b("quote", tr("Citation"), () => exec("formatBlock", "blockquote"))}
        {@render b("code", tr("Code"), () => exec("formatBlock", "pre"))}
        {@render b("table", tr("Tableau"), table)}
        {@render b("rule_line", tr("Ligne de séparation"), () => exec("insertHorizontalRule"))}
      {/if}
      {@render b("link", tr("Lien"), link)}
      <label class="t" title={tr("Insérer une image")}><Icon name="image" size={17} /><input type="file" accept="image/*" multiple hidden onchange={(e) => { const f = [...(e.currentTarget.files ?? [])]; e.currentTarget.value = ""; restore(); images(f); }} onclick={keep} /></label>
      <span class="hold">
        {@render b("emoji", tr("Émoji"), () => (keep(), (pop = pop === "emoji" ? "" : "emoji")))}
        {#if pop === "emoji"}<div class="pop em">{#each EMOJI as x (x)}<button type="button" onclick={() => { restore(); insert(x); pop = ""; }}>{x}</button>{/each}</div>{/if}
      </span>
      {@render b("eraser", tr("Retirer la mise en forme"), () => exec("removeFormat"))}
      {@render b("undo", tr("Annuler"), () => exec("undo"))}
      {@render b("redo", tr("Rétablir"), () => exec("redo"))}
    </div>
  {/if}
  <iframe bind:this={el} title={tr("Texte du message")} sandbox={IS_WINDOWS ? "allow-same-origin" : "allow-same-origin allow-scripts"} srcdoc={src} onload={loaded}></iframe>
</div>

<style>
  .ed { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  .tools { display: flex; flex-wrap: wrap; align-items: center; gap: 1px; padding: 2px 6px; background: var(--chrome); border-bottom: 1px solid var(--chrome-border); }
  .t { display: flex; padding: 3px 4px; border: 1px solid transparent; background: none; border-radius: 2px; cursor: default; }
  .t:hover { background: var(--hover); border-color: var(--hover-border); }
  .t.on { background: var(--selected); border-color: var(--hover-border); }
  select { font-size: 12px; padding: 2px; margin-right: 3px; max-width: 110px; }
  i { width: 1px; height: 18px; background: var(--chrome-border-dark); margin: 0 4px; }
  iframe { flex: 1; width: 100%; min-height: 0; border: none; background: #fff; }
  .hold { position: relative; display: flex; }
  .pop { position: absolute; top: 100%; left: 0; z-index: 30; display: grid; grid-template-columns: repeat(5, 24px); gap: 4px; padding: 8px; background: var(--panel); border: 1px solid var(--chrome-border-dark); box-shadow: 0 4px 16px var(--shadow); }
  .pop .c { width: 24px; height: 24px; padding: 0; }
  .pop input { width: 24px; height: 24px; padding: 0; }
  .pop.em { grid-template-columns: repeat(8, 28px); left: auto; right: -80px; }
  .pop.em button { border: none; background: none; font-size: 18px; padding: 0; height: 28px; }
</style>
