<script lang="ts">
  // One message, with the other messages of its conversation folded around it.
  import { untrack } from "svelte";
  import { save as saveDialog, open as openDialog } from "@tauri-apps/plugin-dialog";
  import { api, errText, fullAddr, showAddr, type Attachment, type MsgRow, type Reading } from "./api";
  import { app } from "./app.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import MailFrame from "./MailFrame.svelte";
  import { folderLabel, mail, showSource } from "./mail.svelte";
  import PersonPanel from "./PersonPanel.svelte";
  import { fullDate, hm, longDay, fromUtcDay, date, shortDate, size, soon } from "./when";

  let { id, visible = true, tab = false }: { id: number; visible?: boolean; tab?: boolean } = $props();

  let r: Reading | null = $state<Reading | null>(null);
  let thread: MsgRow[] = $state([]);
  let shown = $state(0);
  let error = $state("");
  let images = $state(false);
  let more = $state(false);
  let summary = $state("");
  let working = $state(false);
  let quick = $state("");
  let busy = $state(false);
  let box: HTMLDivElement | undefined = $state();

  let turn = 0;
  async function load(m: number, withImages = false) {
    const t = ++turn;
    error = "";
    try {
      const x = await api.read(m, withImages);
      if (t !== turn) return;
      r = x;
      shown = m;
      images = withImages || app.prefs.images === "always";
    } catch (e) {
      if (t === turn) (error = errText(e)), (r = null);
    }
  }
  $effect(() => {
    const m = id;
    untrack(() => {
      summary = quick = "";
      more = false;
      thread = [];
      load(m);
      api.thread(m).then((l) => id === m && (thread = l)).catch(() => {});
      if (box) box.scrollTop = 0;
    });
  });
  // the rows changed (flag, tag, note…): refresh what is shown of them, not the body
  $effect(() => {
    void app.mailTick;
    const m = untrack(() => id);
    api.thread(m).then((l) => {
      if (m !== id) return;
      thread = l;
      const x = l.find((y) => y.id === shown);
      if (x && r) r.row = { ...r.row, ...x };
    }).catch(() => {});
  });
  // displayed long enough: read
  $effect(() => {
    const m = shown;
    if (!visible || !m || app.prefs.markRead < 0) return;
    const t = setTimeout(() => {
      if (r?.row.id !== m) return;
      // the whole conversation is on screen: it is read with its last message
      const l = [...(r.row.seen ? [] : [m]), ...thread.filter((x) => x.id !== m && !x.seen).map((x) => x.id)];
      if (l.length) api.act(l, { kind: "read" }).catch(() => {});
    }, app.prefs.markRead * 1000);
    return () => clearTimeout(t);
  });

  const row = $derived((r as Reading | null)?.row);
  const before = $derived(thread.filter((x) => x.id !== shown && row && x.date <= row.date));
  const after = $derived(thread.filter((x) => x.id !== shown && row && x.date > row.date));
  const files = $derived((r as Reading | null)?.attachments.filter((a) => !a.inline) ?? []);
  const trusted = $derived(!!row && app.prefs.images_from.includes(row.from.addr.toLowerCase()));
  const act = (kind: string) => row && mail.act({ kind }, [row.id]);

  async function showImages(always = false) {
    if (!row) return;
    if (always) {
      app.prefs.images_from = [...app.prefs.images_from, row.from.addr.toLowerCase()];
      await api.prefsSave($state.snapshot(app.prefs));
    }
    busy = true;
    await load(row.id, true);
    busy = false;
  }
  async function attMenu(e: MouseEvent, a: Attachment) {
    e.preventDefault();
    if (!row) return;
    const m = row.id;
    app.ctx = {
      x: e.clientX, y: e.clientY,
      items: [
        { label: tr("Ouvrir"), icon: "file", action: () => openAtt(a) },
        { label: tr("Aperçu"), icon: "eye", disabled: !preview(a), action: () => peek(a) },
        { label: tr("Enregistrer sous…"), icon: "save", action: () => saveAtt(a) },
        { label: tr("Tout enregistrer…"), icon: "save", disabled: files.length < 2, action: saveAll },
        ...(/\.(ics|vcf)$/i.test(a.name) ? [{ label: tr("Importer dans Orbimail"), icon: "download", action: () => app.run(async () => app.info = { title: a.name, text: atobText(await api.attData(m, a.idx)) }) }] : []),
      ],
    };
  }
  const preview = (a: Attachment) => /^(image\/(png|jpe?g|gif|webp|bmp)|text\/)/.test(a.mime);
  const atobText = (b: string) => new TextDecoder().decode(Uint8Array.from(atob(b), (c) => c.charCodeAt(0)));
  let image: { name: string; src: string } | null = $state(null);
  async function peek(a: Attachment) {
    const d = await app.run(() => api.attData(shown, a.idx));
    if (!d) return;
    if (a.mime.startsWith("image/")) image = { name: a.name, src: `data:${a.mime};base64,${d}` };
    else app.info = { title: a.name, text: atobText(d), mono: true };
  }
  const RISKY = /\.(exe|scr|com|bat|cmd|ps1|vbs|js|jse|wsf|hta|msi|lnk|reg|jar|iso|img|docm|xlsm|pptm|html?)$/i;
  async function openAtt(a: Attachment) {
    if (RISKY.test(a.name) && !(await app.confirm(tr("« {name} » peut contenir un programme. Ne l'ouvrez que si vous attendiez ce fichier de cette personne.", { name: a.name }), tr("Ouvrir quand même")))) return;
    app.run(() => api.attOpen(shown, a.idx));
  }
  async function saveAtt(a: Attachment) {
    const p = await saveDialog({ defaultPath: a.name });
    if (p) app.run(() => api.attSave(shown, a.idx, p));
  }
  async function saveAll() {
    const p = await openDialog({ directory: true });
    if (typeof p === "string") {
      const n = await app.run(() => api.attSave(shown, null, p));
      if (n !== undefined) app.toast(tr("{n} pièce(s) jointe(s) enregistrée(s).", { n }));
    }
  }
  async function unsubscribe() {
    if (!row || !(await app.confirm(tr("Demander à {from} de ne plus vous écrire ?", { from: showAddr(row.from) }), tr("Se désabonner")))) return;
    const u = await app.run(() => api.unsubscribe(row.id));
    if (u === undefined) return;
    if (u) app.openLink(u);
    else app.toast(tr("Demande de désabonnement envoyée."), false, { label: tr("Archiver les autres"), run: () => mail.find(`de:${row.from.addr}`) });
  }
  async function answer(status: string) {
    const c = app.eventCals.find((x) => x.account_id === row?.account_id) ?? app.eventCals[0];
    if (!row || !c) return;
    if (await app.run(async () => (await api.inviteAnswer(row.id, status, c.id), true))) {
      app.toast(status ? tr("Réponse envoyée, agenda « {name} » mis à jour.", { name: c.name }) : tr("Agenda mis à jour."));
      load(row.id, images);
    }
  }
  export async function summarize() {
    if (!row || working) return;
    if (!app.prefs.ai_provider) return void (app.settings = "ai");
    working = true;
    summary = (await app.run(() => api.ai("summary", "", "", row.id))) ?? "";
    working = false;
  }
  async function aiTasks() {
    if (!row || working) return;
    if (!app.prefs.ai_provider) return void (app.settings = "ai");
    working = true;
    const t = await app.run(() => api.ai("tasks", "", "", row.id));
    working = false;
    if (t === undefined) return;
    let l: { title: string; date?: string | null }[] = [];
    try {
      l = JSON.parse(t.slice(t.indexOf("["), t.lastIndexOf("]") + 1));
    } catch {
      // the answer holds no list
    }
    if (!l.length) return void app.toast(tr("Aucune tâche trouvée dans ce message."));
    app.pick = { title: tr("Tâches trouvées : choisissez celle à créer"), items: l.map((x) => ({ label: x.title, hint: x.date ?? "", icon: "task", run: () => app.newTask(x.title, x.date ? { end: new Date(`${x.date.slice(0, 10)}T09:00`).getTime() / 1000 } : {}) })) };
  }
  async function sendQuick() {
    if (!row || !quick.trim()) return;
    busy = true;
    await app.run(async () => {
      const d = await api.draftFrom(row.id, "reply");
      const esc = quick.trim().replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/\n/g, "<br>");
      d.html = app.sign(`<p>${esc}</p>${d.html}`, app.account(d.account_id)!, true);
      const g = await api.send(d);
      quick = "";
      sent(g);
    });
    busy = false;
  }
  function sent(group: string) {
    const s = app.prefs.undo_seconds;
    app.toast(tr("Message envoyé."), false, s ? { label: tr("Annuler l'envoi"), run: async () => { const d = await app.run(() => api.unsend(group)); if (d) app.compose(d, false); } } : undefined, s * 1000 || 3000);
  }
  function moreMenu(e: MouseEvent) {
    if (!row) return;
    const b = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const m = row;
    app.ctx = {
      x: b.right - 240, y: b.bottom + 2,
      items: [
        { label: tr("Transférer en pièce jointe"), icon: "attach", action: () => app.reply(m.id, "attach") },
        { label: tr("Modifier comme nouveau"), icon: "edit", action: () => app.reply(m.id, "edit") },
        { label: tr("Extraire les tâches avec l'IA"), icon: "ai", action: aiTasks },
        { label: tr("Traduire avec l'IA"), icon: "ai", action: translate },
        { sep: true },
        { label: tr("Imprimer…"), icon: "print", action: print },
        { label: tr("Enregistrer sous…"), icon: "save", action: () => mail.saveAs([m.id]) },
        { label: tr("Source du message"), icon: "file", action: () => showSource(m.id) },
        { label: tr("Lire sur fond sombre"), checked: app.prefs.darkMail, action: () => app.set("darkMail", !app.prefs.darkMail) },
      ],
    };
  }
  async function translate() {
    if (!row) return;
    if (!app.prefs.ai_provider) return void (app.settings = "ai");
    working = true;
    const t = await app.run(() => api.ai("translate", app.prefs.lang === "en" ? "English" : "français", r?.text ?? ""));
    working = false;
    if (t) app.info = { title: tr("Traduction"), text: t };
  }
  export function print() {
    if (!r || !row) return;
    const f = document.createElement("iframe");
    f.style.cssText = "position:fixed;right:0;bottom:0;width:0;height:0;border:0";
    const e = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;");
    f.srcdoc = `<!doctype html><meta charset="utf-8"><title>${e(row.subject)}</title><style>body{font:13px "Segoe UI",sans-serif}img{max-width:100%}hr{border:0;border-top:1px solid #999}</style><h2>${e(row.subject)}</h2><p><b>${tr("De")}</b> ${e(fullAddr(row.from))}<br><b>${tr("À")}</b> ${e(row.to.map(fullAddr).join(", "))}<br><b>${tr("Date")}</b> ${fullDate(row.date)}</p><hr>${r.html}`;
    f.onload = () => {
      f.contentWindow?.print();
      setTimeout(() => f.remove(), 60000);
    };
    document.body.append(f);
  }
  const when = (e: { start: number; end: number; allday: boolean }) => (e.allday ? longDay(fromUtcDay(e.start)) : `${longDay(date(e.start))}, ${hm(e.start)} – ${hm(e.end)}`);
  const PART: Record<string, () => string> = { ACCEPTED: () => tr("accepté"), DECLINED: () => tr("refusé"), TENTATIVE: () => tr("peut-être") };
</script>

<svelte:window onorbimail-summary={() => visible && summarize()} onorbimail-print={() => visible && print()} />

{#snippet fold(m: MsgRow)}
  <button class="fold" class:new={!m.seen} onclick={() => load(m.id)}>
    <b>{showAddr(m.from)}</b><span class="sn">{m.snippet || m.subject}</span><span class="muted">{shortDate(m.date)}</span>
  </button>
{/snippet}

<div class="wrap">
  <article class="reader">
    {#if error}
      <p class="err">{error}</p>
    {:else if r && row}
      <div class="bar">
        <button onclick={() => app.reply(row.id, "reply")} title={tr("Répondre")}><Icon name="reply" /><span>{tr("Répondre")}</span></button>
        <button onclick={() => app.reply(row.id, "replyall")} title={tr("Répondre à tous")}><Icon name="reply_all" /><span class="opt">{tr("À tous")}</span></button>
        <button onclick={() => app.reply(row.id, "forward")} title={tr("Transférer")}><Icon name="forward_mail" /><span class="opt">{tr("Transférer")}</span></button>
        <i></i>
        <button onclick={() => (tab ? (act("archive"), app.drop(`msg-${id}`)) : mail.archive([row.id]))} title={tr("Archiver")}><Icon name="archive" /></button>
        <button onclick={() => mail.remove([row.id])} title={tr("Supprimer")}><Icon name="trash" /></button>
        <button onclick={() => mail.snooze([row.id])} title={tr("Reporter…")}><Icon name="clock" /></button>
        <button onclick={() => mail.tagPick([row.id])} title={tr("Étiqueter…")}><Icon name="tag" /></button>
        <button onclick={() => mail.note([row.id])} title={tr("Note…")}><Icon name="note" /></button>
        <button onclick={() => app.newTask(row.subject, { description: showAddr(row.from) })} title={tr("Créer une tâche")}><Icon name="task" /></button>
        <button onclick={summarize} title={tr("Résumer avec l'IA")} disabled={working}><Icon name="ai" /></button>
        <span class="grow"></span>
        {#if !tab}<button onclick={() => app.openMessage(row.id, row.subject)} title={tr("Ouvrir dans un onglet")}><Icon name="mail_open" /></button>{/if}
        <button class:on={app.prefs.person} onclick={() => app.set("person", !app.prefs.person)} title={tr("À propos de l'expéditeur")}><Icon name="person" /></button>
        <button onclick={moreMenu} title={tr("Plus d'actions")}><Icon name="more" /></button>
      </div>
      <div class="scroll" bind:this={box}>
        <header>
          <h1>{row.subject || tr("(sans objet)")}</h1>
          <div class="tags">
            <span class="lab">{folderLabel(app.folder(row.folder_id)?.name ?? "", app.folder(row.folder_id)?.role ?? "")}{app.accounts.length > 1 ? ` · ${app.account(row.account_id)?.label ?? ""}` : ""}</span>
            {#each row.tags as t (t)}{@const x = app.tags.find((y) => y.id === t)}{#if x}<button class="tg" style:--c={x.color} title={tr("Retirer")} onclick={() => mail.act({ kind: "untag", tag: x.id }, [row.id])}>{x.name} ×</button>{/if}{/each}
            {#if row.snooze_until}<span class="lab"><Icon name="clock" size={11} /> {tr("Reporté : {when}", { when: soon(row.snooze_until) })}</span>{/if}
            {#if row.watch_until}<span class="lab"><Icon name="eye" size={11} /> {tr("Réponse attendue avant {when}", { when: soon(row.watch_until) })}</span>{/if}
          </div>
        </header>
        {#each before as m (m.id)}{@render fold(m)}{/each}
        <div class="who">
          <div class="names">
            <div><button class="lk" onclick={() => app.set("person", true)}><b>{showAddr(row.from)}</b></button>{#if row.from.name}<span class="muted"> &lt;{row.from.addr}&gt;</span>{/if}</div>
            <div class="muted to">{tr("À")} {row.to.slice(0, more ? 999 : 3).map(more ? fullAddr : showAddr).join(", ") || "—"}{r.cc.length ? ` · Cc ${r.cc.slice(0, more ? 999 : 3).map(more ? fullAddr : showAddr).join(", ")}` : ""}{r.bcc.length ? ` · ${tr("Cci")} ${r.bcc.map(showAddr).join(", ")}` : ""}
              <button class="lk" onclick={() => (more = !more)}>{more ? tr("moins") : tr("détails")}</button></div>
            {#if more}<div class="muted">{r.reply_to.length ? `${tr("Réponse à")} ${r.reply_to.map(fullAddr).join(", ")} · ` : ""}{size(row.size)}{r.auth_results ? ` · ${r.auth_results}` : ""}</div>{/if}
          </div>
          <span class="muted dt">{fullDate(row.date)}</span>
        </div>
        {#each r.warnings as w (w)}<div class="band bad"><Icon name="warning" /> <span>{w}</span></div>{/each}
        {#if r.crypto_info}<div class="band" class:good={r.crypto_ok} class:bad={!r.crypto_ok && r.crypto !== "encrypted"}><Icon name={r.crypto_ok ? "shield" : "lock"} /> <span>{r.crypto.includes("enc") ? tr("Message chiffré.") + " " : ""}{r.crypto_info}</span></div>{:else if r.crypto.includes("enc")}<div class="band good"><Icon name="lock" /> <span>{tr("Message chiffré.")}</span></div>{/if}
        {#if row.note}<button class="band note" onclick={() => mail.note([row.id])}><Icon name="note" /> <span class="pre">{row.note}</span></button>{/if}
        {#if working}<div class="band"><Icon name="ai" /> <span>{tr("L'assistant travaille…")}</span></div>{/if}
        {#if summary}<div class="band"><Icon name="ai" /> <span class="pre">{summary}</span><button class="x" aria-label={tr("Fermer")} onclick={() => (summary = "")}>✕</button></div>{/if}
        {#if r.invite}
          {@const ev = r.invite.event}
          <div class="invite">
            <Icon name="calendar" size={34} />
            <div>
              <b>{ev.title}</b>
              <div>{when(ev)}</div>
              {#if ev.location}<div class="muted">{ev.location}</div>{/if}
              {#if ev.attendees.length}<div class="muted">{ev.attendees.slice(0, 8).map((a) => `${a.name || a.email}${PART[a.status] ? ` (${PART[a.status]()})` : ""}`).join(", ")}</div>{/if}
              {#if r.invite.method === "CANCEL"}<p class="bad">{tr("Cet événement est annulé.")} <button onclick={() => answer("")}>{tr("Retirer de l'agenda")}</button></p>
              {:else if r.invite.method === "REPLY"}<p>{tr("Réponse à votre invitation.")} <button onclick={() => answer("")}>{tr("Noter dans l'agenda")}</button></p>
              {:else}
                <div class="btns">
                  <button class="primary" onclick={() => answer("ACCEPTED")}>{tr("Accepter")}</button>
                  <button onclick={() => answer("TENTATIVE")}>{tr("Peut-être")}</button>
                  <button onclick={() => answer("DECLINED")}>{tr("Refuser")}</button>
                  <button onclick={() => app.open("calendar")}>{tr("Voir l'agenda")}</button>
                </div>
              {/if}
            </div>
          </div>
        {/if}
        {#if r.receipt_to}<div class="band"><Icon name="check" /> <span>{tr("L'expéditeur demande un accusé de lecture.")}</span><button onclick={() => app.run(async () => { await api.receipt(row.id); r!.receipt_to = ""; })}>{tr("Envoyer")}</button><button onclick={() => (r!.receipt_to = "")}>{tr("Ignorer")}</button></div>{/if}
        {#if r.remote && !images && !trusted}
          <div class="band"><Icon name="image" /> <span>{tr("{n} image(s) distante(s) bloquée(s).", { n: r.remote })}{r.trackers.length ? " " + tr("{n} mouchard(s) : {list}", { n: r.trackers.length, list: r.trackers.slice(0, 3).join(", ") }) : ""}</span>
            <button disabled={busy} onclick={() => showImages()}>{tr("Afficher")}</button><button disabled={busy} onclick={() => showImages(true)}>{tr("Toujours pour cet expéditeur")}</button></div>
        {:else if r.trackers.length}
          <div class="band"><Icon name="shield" /> <span>{tr("{n} mouchard(s) bloqué(s) : {list}", { n: r.trackers.length, list: r.trackers.slice(0, 3).join(", ") })}</span></div>
        {/if}
        {#if r.unsubscribe}<div class="band"><Icon name="news" /> <span>{tr("Lettre d'information.")}</span><button onclick={unsubscribe}>{tr("Se désabonner")}</button></div>{/if}
        {#if files.length}
          <div class="files">
            {#each files as a (a.idx)}
              <button class="file" title="{a.name} — {a.mime}" onclick={() => (preview(a) ? peek(a) : openAtt(a))} oncontextmenu={(e) => attMenu(e, a)}><Icon name={a.mime.startsWith("image/") ? "image" : "file"} size={20} /><span>{a.name}</span><span class="muted">{size(a.size)}</span></button>
              <button class="sv" title={tr("Enregistrer sous…")} aria-label={tr("Enregistrer sous…")} onclick={() => saveAtt(a)}><Icon name="save" size={14} /></button>
            {/each}
            {#if files.length > 1}<button class="lk" onclick={saveAll}>{tr("Tout enregistrer…")}</button>{/if}
          </div>
        {/if}
        {#key `${shown}-${images}`}<MailFrame html={r.html} dark={app.prefs.darkMail} find={mail.search} />{/key}
        {#each after as m (m.id)}{@render fold(m)}{/each}
        {#if !row.draft && app.account(row.account_id)?.smtp_host}
          <form class="quick" onsubmit={(e) => { e.preventDefault(); sendQuick(); }}>
            <textarea bind:value={quick} rows={quick ? 4 : 1} placeholder={tr("Réponse rapide à {name}…", { name: app.mailAccounts.some((a) => a.email.toLowerCase() === row.from.addr.toLowerCase()) && row.to[0] ? showAddr(row.to[0]) : showAddr(row.from) })} onkeydown={(e) => { e.stopPropagation(); if (e.key === "Enter" && e.ctrlKey) sendQuick(); }}></textarea>
            {#if quick.trim()}<button class="primary" disabled={busy}>{tr("Envoyer")}</button><button type="button" onclick={() => { const h = quick; quick = ""; app.reply(row.id, "reply", `<p>${h.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/\n/g, "<br>")}</p>`); }}>{tr("Rédaction complète")}</button>{/if}
          </form>
        {/if}
      </div>
    {:else}
      <p class="muted load">{tr("Chargement…")}</p>
    {/if}
  </article>
  {#if app.prefs.person && row}<PersonPanel addr={row.from.addr} name={row.from.name} />{/if}
</div>

{#if image}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="light" onclick={() => (image = null)}><img src={image.src} alt={image.name} /><span>{image.name}</span></div>
{/if}
<svelte:body onkeydown={(e) => image && e.key === "Escape" && ((image = null), e.stopPropagation())} />

<style>
  .wrap { display: flex; height: 100%; min-width: 0; min-height: 0; }
  .reader { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--panel); }
  .bar { display: flex; align-items: center; gap: 1px; padding: 3px 6px; background: var(--chrome); border-bottom: 1px solid var(--chrome-border); container-type: inline-size; overflow: hidden; }
  .bar button { display: flex; align-items: center; gap: 5px; border: 1px solid transparent; background: none; padding: 3px 6px; border-radius: 2px; white-space: nowrap; }
  .bar button:hover:not(:disabled) { background: var(--hover); border-color: var(--hover-border); }
  .bar button.on { background: var(--selected); }
  .bar i { width: 1px; height: 18px; background: var(--chrome-border-dark); margin: 0 4px; }
  @container (max-width: 560px) { .bar span:not(.grow) { display: none; } }
  .grow { flex: 1; }
  .scroll { flex: 1; overflow: auto; min-height: 0; }
  header { padding: 12px 16px 4px; }
  h1 { font-size: 18px; font-weight: 600; margin: 0 0 4px; overflow-wrap: anywhere; user-select: text; }
  .tags { display: flex; flex-wrap: wrap; gap: 4px; align-items: center; }
  .lab { display: inline-flex; gap: 3px; align-items: center; font-size: 11px; color: var(--muted); border: 1px solid var(--chrome-border); border-radius: 3px; padding: 0 5px; }
  .tg { font-size: 11px; font-weight: 600; padding: 0 6px; border-radius: 3px; border: 1px solid transparent; background: color-mix(in srgb, var(--c) 22%, var(--panel)); color: color-mix(in srgb, var(--c) 65%, var(--text)); }
  .fold { display: flex; gap: 10px; width: 100%; align-items: center; padding: 5px 16px; border: none; border-top: 1px solid var(--row-border); border-radius: 0; background: var(--chrome); text-align: left; font-size: 12px; }
  .fold b { flex: 0 0 auto; max-width: 180px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 400; }
  .fold.new b { font-weight: 700; }
  .sn { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--muted); }
  .who { display: flex; gap: 10px; padding: 8px 16px; border-top: 1px solid var(--row-border); user-select: text; }
  .names { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .to { font-size: 12px; }
  .dt { font-size: 12px; white-space: nowrap; }
  .lk { border: none; background: none; padding: 0; color: inherit; }
  .lk:hover { text-decoration: underline; background: none !important; }
  .to .lk, .files .lk { color: var(--accent); }
  .band { display: flex; align-items: center; gap: 8px; width: 100%; box-sizing: border-box; padding: 5px 16px; background: var(--chrome); border: none; border-top: 1px solid var(--row-border); border-radius: 0; font-size: 12px; text-align: left; color: var(--text); }
  .band > span { flex: 1; min-width: 0; overflow-wrap: anywhere; user-select: text; }
  .band.bad { background: var(--warn-bg); border-color: var(--warn-border); }
  .band.good { background: var(--ok-bg); border-color: var(--ok-border); }
  .band.note { background: var(--warn-bg); }
  .band button { padding: 1px 8px; font-size: 12px; }
  .pre { white-space: pre-wrap; }
  .x { border: none; background: none; }
  .invite { display: flex; gap: 14px; margin: 8px 16px; padding: 12px; border: 1px solid var(--chrome-border-dark); background: var(--chrome); border-left: 3px solid var(--accent); }
  .btns { display: flex; gap: 6px; margin-top: 8px; flex-wrap: wrap; }
  .files { display: flex; flex-wrap: wrap; gap: 6px 0; padding: 8px 16px; border-top: 1px solid var(--row-border); align-items: stretch; }
  .file { display: flex; align-items: center; gap: 6px; max-width: 280px; padding: 3px 8px; }
  .file span:first-of-type { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .file .muted { font-size: 11px; white-space: nowrap; }
  .sv { border-left: none; padding: 3px 5px; margin-right: 8px; }
  .quick { display: flex; gap: 6px; padding: 12px 16px; align-items: flex-end; }
  .quick textarea { flex: 1; resize: vertical; font: inherit; }
  .err { padding: 20px; color: var(--danger); }
  .bad { color: var(--danger); }
  .band.bad { color: var(--text); }
  .load { padding: 20px; }
  .light { position: fixed; inset: 0; z-index: 60; background: rgba(0, 0, 0, 0.8); display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; color: #fff; }
  .light img { max-width: 92vw; max-height: 88vh; }
</style>
