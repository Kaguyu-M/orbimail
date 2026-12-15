<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { api, type Draft, type DraftFile } from "./api";
  import AddrInput from "./AddrInput.svelte";
  import { speaksOfFile, validAddr } from "./addrs";
  import { app, type Tab } from "./app.svelte";
  import Editor from "./Editor.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { mail } from "./mail.svelte";
  import type { MenuItem } from "./MenuBar.svelte";
  import { size, soon } from "./when";

  let { tab, visible }: { tab: Tab; visible: boolean } = $props();
  // svelte-ignore state_referenced_locally
  let d: Draft = $state(tab.draft!);
  let ed: Editor | undefined = $state();
  let copies = $state(untrack(() => d.cc.length + d.bcc.length > 0));
  let sending = $state(false);
  let saved = $state(untrack(() => (d.saved_at ? tr("Brouillon enregistré") : "")));
  let over = $state(false);
  let missing: string[] = $state([]);
  let editorKey = $state(0);

  // ---- sender: account, then one of its addresses
  const senders = $derived(app.accounts.filter((a) => a.enabled && a.smtp_host).flatMap((a) => [{ id: a.id, from: "", text: `${a.name ? a.name + " " : ""}<${a.email}>` }, ...a.aliases.map((x) => ({ id: a.id, from: x, text: x }))]));
  const sender = $derived(`${d.account_id}|${d.from}`);
  function setSender(v: string) {
    const i = v.indexOf("|");
    const old = d.account_id;
    d.account_id = v.slice(0, i);
    d.from = v.slice(i + 1);
    if (old !== d.account_id) {
      const a = app.account(d.account_id)!;
      const doc = ed?.doc();
      const s = app.lib.signature.find((x) => x.id === (d.reply_id ? (app.prefs.signReply ? a.signature_reply || a.signature : "") : a.signature));
      const cur = doc?.querySelector(".orbi-sign");
      if (cur) cur.innerHTML = s?.html ?? "";
      else if (s && doc) ed!.set(app.sign(doc.body.innerHTML, a, !!d.reply_id));
      if (cur && doc) d.html = doc.body.innerHTML;
    }
    changed();
  }

  // ---- kept on disk while writing
  let timer: ReturnType<typeof setTimeout> | undefined;
  function changed() {
    tab.dirty = true;
    saved = "";
    clearTimeout(timer);
    timer = setTimeout(keep, 1500);
  }
  async function keep() {
    if (sending) return;
    d.saved_at = Math.floor(Date.now() / 1000);
    await app.run(() => api.draftKeep($state.snapshot(d) as Draft));
    saved = tr("Brouillon enregistré");
  }
  $effect(() => {
    tab.title = d.subject || tr("Nouveau message");
    tab.draft = d;
  });
  $effect(() => {
    const l = [...d.to, ...d.cc, ...d.bcc].map((x) => validAddr(x)).filter((x): x is string => !!x);
    if (!d.encrypt || !l.length) missing = [];
    else api.pgpMissing(l).then((x) => (missing = x)).catch(() => {});
  });

  // ---- attachments
  const total = $derived(d.attachments.reduce((n, a) => n + a.size, 0));
  function attach(l: DraftFile[]) {
    d.attachments = [...d.attachments, ...l];
    changed();
  }
  async function paths(p: string[]) {
    const l = await app.run(() => api.filesRead(p));
    if (l) attach(l);
  }
  async function pickFiles() {
    const p = await openDialog({ multiple: true });
    if (p) paths(Array.isArray(p) ? p : [p]);
  }
  async function blobs(files: File[]) {
    for (const f of files) {
      const b = new Uint8Array(await f.arrayBuffer());
      let s = "";
      for (let i = 0; i < b.length; i += 32768) s += String.fromCharCode(...b.subarray(i, i + 32768));
      attach([{ name: f.name || "image.png", mime: f.type || "application/octet-stream", size: b.length, data: btoa(s), cid: "" }]);
    }
  }
  onMount(() => {
    const un = getCurrentWebview().onDragDropEvent((e) => {
      if (!visible) return;
      over = e.payload.type === "enter" || e.payload.type === "over";
      if (e.payload.type === "drop") paths(e.payload.paths);
    });
    return () => {
      un.then((f) => f());
      clearTimeout(timer);
    };
  });

  // ---- sending
  async function send(at = 0) {
    if (sending) return;
    (document.activeElement as HTMLElement | null)?.blur?.();
    await new Promise((r) => setTimeout(r, 170));
    const all = [...d.to, ...d.cc, ...d.bcc];
    if (!all.length) return void app.toast(tr("Indiquez au moins un destinataire."), true);
    const bad = all.filter((x) => !validAddr(x));
    if (bad.length) return void app.toast(tr("Adresse incorrecte : {list}", { list: bad.join(", ") }), true);
    if (missing.length) return void app.toast(tr("Pas de clé de chiffrement pour : {list}", { list: missing.join(", ") }), true);
    if (!d.subject.trim() && !(await app.confirm(tr("Envoyer sans objet ?"), tr("Envoyer")))) return;
    if (app.prefs.attachWarn && !d.attachments.length && speaksOfFile(ed?.ownText(false) ?? "") && !(await app.confirm(tr("Le message parle d'une pièce jointe, mais il n'y en a pas. Envoyer quand même ?"), tr("Envoyer")))) return;
    sending = true;
    clearTimeout(timer);
    d.send_at = at;
    const g = await app.run(() => api.send($state.snapshot(d) as Draft));
    sending = false;
    if (!g) return;
    app.drop(tab.key);
    const s = app.prefs.undo_seconds;
    const undo = async () => {
      const x = await app.run(() => api.unsend(g));
      if (x) app.compose({ ...x, send_at: 0 }, false);
      else app.toast(tr("Trop tard : le message est déjà parti."), true);
    };
    if (at) app.toast(tr("Envoi programmé : {when}", { when: soon(at) }), false, { label: tr("Annuler"), run: undo }, 9000);
    else app.toast(tr("Message envoyé."), false, s ? { label: tr("Annuler l'envoi"), run: undo } : undefined, s * 1000 || 3000);
  }
  const later = () => mail.askDate(tr("Envoyer plus tard (tapez aussi « lundi 9h »)"), send);

  // ---- menus
  function below(e: MouseEvent, items: MenuItem[]) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    app.ctx = { x: r.left, y: r.bottom + 2, items };
  }
  const flip = (k: "receipt" | "encrypt" | "sign" | "mass") => ((d[k] = !d[k]), changed());
  async function setPlain() {
    d.plain = !d.plain;
    if (d.plain) {
      const t = ed?.doc()?.body.innerText ?? "";
      d.html = t.split("\n").map((l) => `<p>${l.replace(/&/g, "&amp;").replace(/</g, "&lt;") || "<br>"}</p>`).join("");
    }
    editorKey++;
    changed();
  }
  const options = (): MenuItem[] => [
    { label: tr("Importance haute"), icon: "warning", checked: d.priority === 1, action: () => ((d.priority = d.priority === 1 ? 0 : 1), changed()) },
    { label: tr("Demander un accusé de lecture"), icon: "check", checked: d.receipt, action: () => flip("receipt") },
    { label: tr("Alerter sans réponse sous 3 jours"), icon: "eye", checked: d.watch_days === 3, action: () => ((d.watch_days = d.watch_days === 3 ? 0 : 3), changed()) },
    { label: tr("Alerter sans réponse sous 7 jours"), checked: d.watch_days === 7, action: () => ((d.watch_days = d.watch_days === 7 ? 0 : 7), changed()) },
    { sep: true },
    { label: tr("Chiffrer (OpenPGP)"), icon: "lock", checked: d.encrypt, action: () => flip("encrypt") },
    { label: tr("Signer (OpenPGP)"), icon: "shield", checked: d.sign, action: () => flip("sign") },
    { sep: true },
    { label: tr("Publipostage : un message par destinataire"), icon: "people", checked: d.mass, action: () => flip("mass") },
    { label: tr("Texte brut"), checked: d.plain, action: setPlain },
    { sep: true },
    { label: tr("Enregistrer comme modèle…"), icon: "save", action: async () => {
      const n = await app.askText(tr("Nouveau modèle"), tr("Nom"), d.subject);
      if (n?.trim()) { await app.run(() => api.libSave("template", { id: crypto.randomUUID(), name: n.trim(), subject: d.subject, html: d.html })); app.loadLib(); }
    } },
  ];
  const texts = (): MenuItem[] => [
    ...app.lib.template.map((t) => ({ label: t.name, icon: "file", action: () => { if (!d.subject) d.subject = t.subject ?? ""; ed?.focus(); ed?.insert(t.html); } })),
    ...(app.lib.template.length && app.lib.quicktext.length ? [{ sep: true } as MenuItem] : []),
    ...app.lib.quicktext.map((t) => ({ label: t.name, icon: "bolt", shortcut: t.key ? `${t.key} + Tab` : "", action: () => ed?.insert(t.html) })),
    ...(d.mass ? [{ sep: true } as MenuItem, ...[["prenom", tr("Prénom du destinataire")], ["nom", tr("Nom du destinataire")], ["email", tr("Adresse du destinataire")]].map(([k, l]) => ({ label: l, icon: "person", action: () => ed?.insert(`{{${k}}}`) }))] : []),
    { sep: true },
    { label: tr("Gérer les modèles et textes rapides…"), icon: "settings", action: () => (app.settings = "texts") },
  ];
  const signs = (): MenuItem[] => [
    { label: tr("Aucune signature"), action: () => putSign("") },
    ...app.lib.signature.map((s) => ({ label: s.name, icon: "sign", action: () => putSign(s.html) })),
    { sep: true },
    { label: tr("Gérer les signatures…"), icon: "settings", action: () => (app.settings = "signatures") },
  ];
  function putSign(h: string) {
    const doc = ed?.doc();
    if (!doc) return;
    let s = doc.querySelector(".orbi-sign");
    if (!s) {
      s = doc.createElement("div");
      s.className = "orbi-sign";
      const q = doc.querySelector(".orbi-quote");
      if (q) q.before(s);
      else doc.body.append(s);
    }
    s.innerHTML = h;
    d.html = doc.body.innerHTML;
    changed();
  }
  let ai = $state(false);
  async function assist(task: string, arg = "") {
    if (!app.prefs.ai_provider) return void (app.settings = "ai");
    const text = ed?.ownText() ?? "";
    if (task !== "write" && task !== "reply" && !text) return void app.toast(tr("Écrivez d'abord un texte."), true);
    ai = true;
    const t = await app.run(() => api.ai(task, arg, text, task === "reply" ? d.reply_id : null));
    ai = false;
    if (t) ed?.replaceText(t);
  }
  const assistant = (): MenuItem[] => [
    { label: d.reply_id && !d.forward ? tr("Rédiger la réponse…") : tr("Rédiger à partir d'une consigne…"), icon: "ai", action: async () => {
      const a = await app.askText(tr("Assistant"), tr("Que faut-il dire ?"), "", "area");
      if (a?.trim()) assist(d.reply_id && !d.forward ? "reply" : "write", a.trim());
    } },
    { sep: true },
    { label: tr("Corriger l'orthographe"), action: () => assist("fix") },
    { label: tr("Plus court"), action: () => assist("shorter") },
    { label: tr("Plus professionnel"), action: () => assist("formal") },
    { label: tr("Plus chaleureux"), action: () => assist("friendly") },
    { label: tr("Traduire en anglais"), action: () => assist("translate", "English") },
    { label: tr("Traduire en français"), action: () => assist("translate", "French") },
    { label: tr("Traduire en…"), action: async () => { const l = await app.askText(tr("Traduire"), tr("Langue")); if (l?.trim()) assist("translate", l.trim()); } },
  ];
</script>

<svelte:window onorbimail-send={() => visible && !app.modal && send()} onorbimail-later={() => visible && !app.modal && later()} />

<div class="cp" class:over>
  <div class="bar">
    <button class="primary send" onclick={() => send()} disabled={sending}><Icon name="send" /> {sending ? tr("Envoi…") : tr("Envoyer")}</button>
    <button class="primary car" title={tr("Envoyer plus tard")} aria-label={tr("Envoyer plus tard")} onclick={later} disabled={sending}><Icon name="clock" /></button>
    <i></i>
    <button onclick={pickFiles} title={tr("Joindre des fichiers")}><Icon name="attach" /><span>{tr("Joindre")}</span></button>
    <button onclick={(e) => below(e, texts())} title={tr("Modèles et textes rapides")}><Icon name="bolt" /><span>{tr("Modèles")}</span></button>
    <button onclick={(e) => below(e, signs())} title={tr("Signature")}><Icon name="sign" /><span>{tr("Signature")}</span></button>
    <button onclick={(e) => below(e, assistant())} title={tr("Assistant")} disabled={ai}><Icon name="ai" /><span>{ai ? tr("Rédaction…") : tr("Assistant")}</span></button>
    <button onclick={(e) => below(e, options())} title={tr("Options")}><Icon name="settings" /><span>{tr("Options")}</span></button>
    <span class="grow"></span>
    <span class="muted st">{saved}</span>
    <button onclick={() => app.close(tab.key)} title={tr("Fermer")}><Icon name="trash" /></button>
  </div>
  <div class="head">
    <label class="l"><span>{tr("De")}</span>
      <select value={sender} onchange={(e) => setSender(e.currentTarget.value)}>
        {#if !senders.some((s) => `${s.id}|${s.from}` === sender)}<option value={sender}>{d.from || app.account(d.account_id)?.email}</option>{/if}
        {#each senders as s (`${s.id}|${s.from}`)}<option value={`${s.id}|${s.from}`}>{s.text}</option>{/each}
      </select></label>
    <div class="l"><span>{tr("À")}</span><AddrInput bind:list={d.to} label={tr("À")} onchange={changed} autofocus={!d.to.length} />{#if !copies}<button class="lk" onclick={() => (copies = true)}>Cc / {tr("Cci")}</button>{/if}</div>
    {#if copies}
      <div class="l"><span>Cc</span><AddrInput bind:list={d.cc} label="Cc" onchange={changed} /></div>
      <div class="l"><span>{tr("Cci")}</span><AddrInput bind:list={d.bcc} label={tr("Cci")} onchange={changed} /></div>
    {/if}
    <label class="l"><span>{tr("Objet")}</span><input bind:value={d.subject} oninput={changed} spellcheck={app.prefs.spell} /></label>
    {#if d.mass}<div class="opt">{tr("Publipostage : chaque destinataire reçoit son propre message. Les champs {{prenom}}, {{nom}} et {{email}} sont remplacés.")}</div>{/if}
    {#if d.priority === 1 || d.receipt || d.encrypt || d.sign || d.watch_days}
      <div class="opt">
        {[d.priority === 1 ? tr("Importance haute") : "", d.receipt ? tr("accusé de lecture") : "", d.encrypt ? tr("chiffré") : "", d.sign ? tr("signé") : "", d.watch_days ? tr("alerte sans réponse sous {n} jours", { n: d.watch_days }) : ""].filter(Boolean).join(" · ")}
        {#if missing.length}<b class="bad"> — {tr("Pas de clé de chiffrement pour : {list}", { list: missing.join(", ") })}</b>{/if}
      </div>
    {/if}
    {#if d.attachments.length}
      <div class="files">
        {#each d.attachments as a, i (`${i}${a.name}`)}<span class="f"><Icon name={a.mime.startsWith("image/") ? "image" : "file"} />{a.name} <span class="muted">{size(a.size)}</span><button aria-label={tr("Retirer")} onclick={() => { d.attachments = d.attachments.filter((_, j) => j !== i); changed(); }}>×</button></span>{/each}
        <span class="muted" class:bad={total > 20 * 1048576}>{size(total)}{total > 20 * 1048576 ? " — " + tr("beaucoup de serveurs refusent plus de 20 à 25 Mo") : ""}</span>
      </div>
    {/if}
  </div>
  <div class="body">{#key editorKey}<Editor bind:this={ed} bind:html={d.html} plain={d.plain} onchange={changed} onfiles={blobs} autofocus={d.to.length > 0} />{/key}</div>
  {#if over}<div class="dropz"><Icon name="attach" size={48} />{tr("Déposez les fichiers pour les joindre")}</div>{/if}
</div>

<style>
  .cp { position: absolute; inset: 0; display: flex; flex-direction: column; background: var(--panel); }
  .bar { display: flex; align-items: center; gap: 2px; padding: 4px 8px; background: var(--chrome); border-bottom: 1px solid var(--chrome-border); }
  .bar button:not(.primary) { display: flex; align-items: center; gap: 5px; border: 1px solid transparent; background: none; padding: 4px 8px; }
  .bar button:not(.primary):hover { background: var(--hover); border-color: var(--hover-border); }
  .send { display: flex; gap: 7px; align-items: center; padding: 4px 16px; font-weight: 600; border-radius: 2px 0 0 2px; }
  .car { padding: 4px 7px; display: flex; border-radius: 0 2px 2px 0; border-left: 1px solid rgba(255, 255, 255, 0.4); }
  .bar i { width: 1px; height: 20px; background: var(--chrome-border-dark); margin: 0 6px; }
  .grow { flex: 1; }
  .st { font-size: 11px; white-space: nowrap; }
  .head { padding: 8px 12px; display: flex; flex-direction: column; gap: 5px; background: var(--chrome); border-bottom: 1px solid var(--chrome-border); }
  .l { display: flex; align-items: center; gap: 8px; }
  .l > span:first-child { width: 46px; text-align: right; color: var(--muted); font-size: 12px; flex: 0 0 auto; }
  .l > input, .l > select { flex: 1; min-width: 0; }
  .lk { border: none; background: none; color: var(--accent); padding: 2px 4px; }
  .opt { margin-left: 54px; font-size: 12px; color: var(--muted); }
  .bad { color: var(--danger); }
  .files { display: flex; flex-wrap: wrap; gap: 5px; margin-left: 54px; align-items: center; font-size: 12px; }
  .f { display: inline-flex; align-items: center; gap: 5px; padding: 2px 4px 2px 7px; border: 1px solid var(--chrome-border-dark); background: var(--panel); }
  .f button { border: none; background: none; padding: 0 5px; }
  .body { flex: 1; min-height: 0; }
  .dropz { position: absolute; inset: 8px; border: 2px dashed var(--accent); background: color-mix(in srgb, var(--panel) 88%, transparent); display: flex; flex-direction: column; gap: 8px; align-items: center; justify-content: center; font-size: 16px; pointer-events: none; }
</style>
