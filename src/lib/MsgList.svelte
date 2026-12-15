<script lang="ts">
  // List of messages: only the rows on screen exist (fixed heights, so positions are computed).
  import { untrack } from "svelte";
  import { showAddr, type MsgRow } from "./api";
  import { app } from "./app.svelte";
  import { drag } from "./drag.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { folderLabel, mail } from "./mail.svelte";
  import { dateGroup, shortDate, soon } from "./when";

  let { wide = false }: { wide?: boolean } = $props();
  let box: HTMLDivElement | undefined = $state();
  let input: HTMLInputElement | undefined = $state();
  let top = $state(0);
  let height = $state(600);
  let text = $state("");
  $effect(() => void (text = mail.search));

  const RH = $derived(wide ? { compact: 26, normal: 30, large: 36 }[app.prefs.density]! : { compact: 44, normal: 62, large: 76 }[app.prefs.density]!);
  const GH = 24;
  type Line = { y: number; h: number; group?: string; row?: MsgRow; child?: boolean };
  const lines = $derived.by(() => {
    const out: Line[] = [];
    let y = 0;
    let last = "";
    const grouped = app.prefs.groups && app.prefs.sort === "date" && !mail.search;
    for (const r of mail.rows) {
      if (grouped) {
        const g = r.pinned ? tr("Épinglés") : dateGroup(r.date);
        if (g !== last) {
          out.push({ y, h: GH, group: g });
          y += GH;
          last = g;
        }
      }
      out.push({ y, h: RH, row: r });
      y += RH;
      for (const k of mail.unfolded[r.id] ?? []) {
        if (k.id === r.id) continue;
        out.push({ y, h: RH, row: k, child: true });
        y += RH;
      }
    }
    return { out, total: y };
  });
  const seen = $derived(lines.out.filter((l) => l.y + l.h > top - 300 && l.y < top + height + 300));

  $effect(() => {
    void mail.reveal;
    untrack(() => {
      const l = lines.out.find((x) => x.row?.id === mail.cur);
      if (!l || !box) return;
      if (l.y < box.scrollTop + (app.prefs.groups ? GH : 0)) box.scrollTop = l.y - GH;
      else if (l.y + l.h > box.scrollTop + height) box.scrollTop = l.y + l.h - height;
    });
  });
  // another place: back to the top
  $effect(() => {
    void mail.place;
    if (box) box.scrollTop = 0;
  });
  // the next page when the end comes near
  $effect(() => {
    if (top + height > lines.total - 600 && mail.rows.length < mail.total && !mail.loading && mail.rows.length) untrack(() => mail.load(true));
  });

  let timer: ReturnType<typeof setTimeout>;
  function search() {
    clearTimeout(timer);
    timer = setTimeout(() => {
      mail.search = text;
      mail.load();
    }, 250);
  }
  export const focusSearch = () => (input?.focus(), input?.select());

  // most of the time an address in the "Envoyés" folder is mine: show who it was for
  const outgoing = $derived(["sent", "drafts"].includes(mail.place.view ?? app.folder(mail.place.folder)?.role ?? ""));
  const who = (r: MsgRow) => (outgoing ? r.to.map(showAddr).join(", ") || tr("(sans destinataire)") : showAddr(r.from));
  const unread = (r: MsgRow, child?: boolean) => (child || r.count < 2 ? !r.seen : r.unread > 0);
  const hue = (s: string) => [...s].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7);
  const initials = (s: string) => s.replace(/[^\p{L}\p{N} ]/gu, "").split(/\s+/).filter(Boolean).slice(0, 2).map((w) => w[0].toUpperCase()).join("") || "?";
  const several = $derived(!mail.place.folder && app.shown.filter((a) => a.kind !== "dav").length > 1);

  function down(e: PointerEvent, r: MsgRow) {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    if (!mail.sel.includes(r.id) || e.ctrlKey || e.shiftKey || e.metaKey) mail.select(r.id, e);
    drag.start(e, "msg", () => (mail.sel.length > 1 ? tr("{n} messages", { n: mail.sel.length }) : r.subject || tr("(sans objet)")), (t, m) => {
      const [k, id] = t.split("-");
      if (k === "folder") mail.act({ kind: m.ctrlKey ? "copy" : "move", folder_id: Number(id) });
      if (k === "tag") mail.act({ kind: "tag", tag: Number(id) });
    });
  }
  function open(r: MsgRow) {
    if (r.draft) app.reply(r.id, "edit");
    else app.openMessage(r.id, r.subject);
  }
  function context(e: MouseEvent, r: MsgRow) {
    e.preventDefault();
    if (!mail.sel.includes(r.id)) mail.select(r.id);
    app.ctx = { x: e.clientX, y: e.clientY, items: mail.menu() };
  }
  const SORTS = [["date", () => tr("Date")], ["from", () => tr("Expéditeur")], ["subject", () => tr("Objet")], ["size", () => tr("Taille")], ["unread", () => tr("Non lus d'abord")]] as const;
  function sortMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const set = (f: () => void) => () => (f(), app.savePrefs(), mail.load());
    app.ctx = {
      x: r.left, y: r.bottom + 2,
      items: [
        ...SORTS.map(([id, l]) => ({ label: l(), checked: app.prefs.sort === id, action: set(() => (app.prefs.sort = id)) })),
        { sep: true },
        { label: tr("Ordre croissant"), checked: app.prefs.asc, action: set(() => (app.prefs.asc = !app.prefs.asc)) },
        { label: tr("Grouper par conversation"), checked: app.prefs.threaded, action: set(() => (app.prefs.threaded = !app.prefs.threaded)) },
        { label: tr("Titres par date"), checked: app.prefs.groups, action: set(() => (app.prefs.groups = !app.prefs.groups)) },
        { sep: true },
        ...([["compact", tr("Lignes serrées")], ["normal", tr("Lignes normales")], ["large", tr("Lignes hautes")]] as const).map(([id, label]) => ({ label, checked: app.prefs.density === id, action: () => app.set("density", id) })),
      ],
    };
  }
</script>

<section class="list">
  <div class="top">
    <label class="find">
      <Icon name="search" size={14} />
      <input bind:this={input} bind:value={text} oninput={search} data-search
        onkeydown={(e) => {
          if (e.key === "Escape") { text = ""; search(); input?.blur(); e.stopPropagation(); }
          if (e.key === "ArrowDown" || e.key === "Enter") { e.preventDefault(); input?.blur(); if (mail.cur === null) mail.move(0); }
        }}
        placeholder={tr("Rechercher : mots, de:, sujet:, avec:pj…")} spellcheck="false"
        title={tr("Opérateurs : de: à: sujet: corps: dossier: compte: tag: pj: avec:pj est:nonlu est:suivi avant:2026-01-31 après:7j plus:5M /expression/ et « - » devant un terme pour l'exclure")} />
      {#if text}<button class="clr" aria-label={tr("Effacer")} onclick={() => { text = ""; search(); }}><Icon name="close" size={10} /></button>{/if}
    </label>
    <button class="ib" class:on={mail.unreadOnly} title={tr("Non lus seulement")} onclick={() => { mail.unreadOnly = !mail.unreadOnly; mail.load(); }}><Icon name="mail" size={16} /></button>
    <button class="ib" title={tr("Tri et affichage")} onclick={sortMenu}><Icon name="sort" size={16} /></button>
  </div>
  <div class="cap">
    <Icon name={mail.place.icon} size={14} /><b>{mail.place.title}</b>
    <span class="muted">{mail.total}</span>
    {#if mail.sel.length > 1}<span class="muted">· {tr("{n} sélectionnés", { n: mail.sel.length })}</span>{/if}
    {#if mail.loading}<span class="spin"><Icon name="refresh" size={12} /></span>{/if}
  </div>
  <div class="scroll" class:wide bind:this={box} bind:clientHeight={height} onscroll={() => (top = box!.scrollTop)} role="listbox" tabindex="-1" aria-label={mail.place.title}>
    <div style:height="{lines.total}px" style:position="relative">
      {#each seen as l (l.group ? `g${l.y}` : `${l.row!.id}${l.child ? "c" : ""}`)}
        {#if l.group}
          <div class="g" style:top="{l.y}px" style:height="{l.h}px">{l.group}</div>
        {:else if l.row}
          {@const r = l.row}
          {@const name = who(r)}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div
            class="m" class:on={mail.sel.includes(r.id)} class:cur={mail.cur === r.id} class:new={unread(r, l.child)} class:child={l.child} data-msg={r.id}
            style:top="{l.y}px" style:height="{l.h}px" role="option" tabindex="-1" aria-selected={mail.sel.includes(r.id)}
            onpointerdown={(e) => down(e, r)} onclick={(e) => !e.ctrlKey && !e.shiftKey && !e.metaKey && !(e.target as HTMLElement).closest("button") && mail.select(r.id)}
            ondblclick={() => open(r)} oncontextmenu={(e) => context(e, r)}
          >
            {#if several}<span class="acc" style:background={app.account(r.account_id)?.color || "var(--accent)"} title={app.account(r.account_id)?.label}></span>{/if}
            {#if wide}
              <button class="st" class:lit={r.flagged} title={tr("Suivi")} aria-label={tr("Suivi")} onclick={() => mail.star([r.id])}>{r.flagged ? "★" : "☆"}</button>
              <span class="who">{name}</span>
              {@render thread(r, l.child)}
              <span class="sub">{@render tags(r)}{r.subject || tr("(sans objet)")} <span class="sn">{r.snippet}</span></span>
              {@render marks(r)}
              <span class="dt">{shortDate(r.date)}</span>
            {:else}
              {#if app.prefs.density !== "compact"}<span class="av" style:--h={hue(name)}>{initials(name)}</span>{/if}
              <div class="tx">
                <div class="l1"><span class="who">{name}</span>{@render thread(r, l.child)}{@render marks(r)}<span class="dt">{shortDate(r.date)}</span></div>
                <div class="l2">
                  <span class="sub">{@render tags(r)}{r.subject || tr("(sans objet)")}{#if app.prefs.density === "compact"}<span class="sn"> {r.snippet}</span>{/if}</span>
                  <button class="st" class:lit={r.flagged} title={tr("Suivi")} aria-label={tr("Suivi")} onclick={() => mail.star([r.id])}>{r.flagged ? "★" : "☆"}</button>
                </div>
                {#if app.prefs.density !== "compact"}
                  <div class="l3">
                    {#if r.snooze_until}<span class="lab"><Icon name="clock" size={11} /> {soon(r.snooze_until)}</span>{/if}
                    {#if mail.search && !mail.place.folder}<span class="lab">{folderLabel(app.folder(r.folder_id)?.name ?? "", app.folder(r.folder_id)?.role ?? "")}</span>{/if}
                    <span class="sn">{r.snippet}</span>
                  </div>
                {/if}
              </div>
            {/if}
          </div>
        {/if}
      {/each}
    </div>
    {#if mail.error}
      <p class="empty bad">{mail.error}</p>
    {:else if !mail.rows.length && !mail.loading}
      <div class="empty">
        <Icon name={mail.search ? "search" : "mail_open"} size={44} />
        <p>{mail.search ? tr("Aucun message ne correspond.") : mail.place.view === "inbox" || app.folder(mail.place.folder)?.role === "inbox" ? tr("Tout est traité.") : tr("Aucun message ici.")}</p>
      </div>
    {/if}
  </div>
</section>

{#snippet thread(r: MsgRow, child?: boolean)}
  {#if r.count > 1 && !child}
    <button class="cnt" title={mail.unfolded[r.id] ? tr("Replier la conversation") : tr("Déplier la conversation")} onclick={() => mail.unfold(r)}>{r.count} {mail.unfolded[r.id] ? "▴" : "▾"}</button>
  {/if}
{/snippet}
{#snippet tags(r: MsgRow)}
  {#each r.tags as t (t)}{@const x = app.tags.find((y) => y.id === t)}{#if x}<span class="tg" style:--c={x.color}>{x.name}</span>{/if}{/each}
{/snippet}
{#snippet marks(r: MsgRow)}
  <span class="mk">
    {#if r.priority === 1}<span class="hi" title={tr("Importance haute")}>!</span>{/if}
    {#if r.pinned}<Icon name="pin" size={12} title={tr("Épinglé")} />{/if}
    {#if r.muted}<Icon name="mute" size={12} title={tr("Conversation ignorée")} />{/if}
    {#if r.watch_until}<Icon name="eye" size={12} title={tr("En attente de réponse")} />{/if}
    {#if r.note}<Icon name="note" size={12} title={r.note} />{/if}
    {#if r.answered}<Icon name="reply" size={12} title={tr("Répondu")} />{/if}
    {#if r.forwarded}<Icon name="forward_mail" size={12} title={tr("Transféré")} />{/if}
    {#if r.has_attach}<Icon name="attach" size={12} title={tr("Pièce jointe")} />{/if}
  </span>
{/snippet}

<style>
  .list { display: flex; flex-direction: column; min-width: 0; min-height: 0; height: 100%; background: var(--panel); }
  .top { display: flex; gap: 2px; padding: 4px; align-items: center; }
  .find { flex: 1; min-width: 0; display: flex; align-items: center; gap: 6px; padding: 0 6px; border: 1px solid var(--chrome-border-dark); background: var(--input-bg); }
  .find:focus-within { border-color: var(--accent); }
  .find input { flex: 1; min-width: 0; border: none; outline: none; background: none; padding: 4px 0; box-shadow: none; }
  .clr { border: none; background: none; padding: 2px; display: flex; }
  .ib { padding: 3px 4px; border: 1px solid transparent; background: none; display: flex; }
  .ib.on { background: var(--selected); border-color: var(--hover-border); }
  .cap { display: flex; align-items: center; gap: 6px; padding: 1px 8px 4px; border-bottom: 1px solid var(--chrome-border); font-size: 12px; white-space: nowrap; overflow: hidden; }
  .scroll { flex: 1; overflow: auto; min-height: 0; position: relative; outline: none; }
  .g { position: absolute; left: 0; right: 0; box-sizing: border-box; padding: 6px 10px 2px; font-size: 11px; font-weight: 600; color: var(--brand); background: var(--chrome); border-bottom: 1px solid var(--row-border); }
  .m { position: absolute; left: 0; right: 0; box-sizing: border-box; display: flex; align-items: center; gap: 8px; padding: 4px 8px 4px 10px; border-bottom: 1px solid var(--row-border); cursor: default; user-select: none; overflow: hidden; }
  .m:hover { background: var(--hover); }
  .m.on { background: var(--selected); }
  .m.cur { box-shadow: inset 3px 0 0 var(--accent); }
  .m.child { padding-left: 28px; }
  .acc { position: absolute; right: 0; top: 4px; bottom: 4px; width: 3px; border-radius: 2px 0 0 2px; }
  .av { width: 32px; height: 32px; border-radius: 50%; flex: 0 0 auto; display: flex; align-items: center; justify-content: center; font-size: 12px; font-weight: 600; color: #fff; background: hsl(var(--h) 32% 44%); }
  .tx { flex: 1; min-width: 0; }
  .l1, .l2, .l3 { display: flex; align-items: center; gap: 5px; white-space: nowrap; line-height: 18px; }
  .l3 { overflow: hidden; }
  .who { overflow: hidden; text-overflow: ellipsis; flex: 0 1 auto; }
  .l1 .dt { margin-left: auto; }
  .new .who, .new .sub { font-weight: 700; }
  .new .sn { font-weight: 400; }
  .new .dt { color: var(--accent); font-weight: 600; }
  .sub { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .sn { color: var(--muted); font-size: 12px; overflow: hidden; text-overflow: ellipsis; }
  .dt { color: var(--muted); font-size: 11px; flex: 0 0 auto; }
  .mk { display: flex; gap: 2px; align-items: center; flex: 0 0 auto; }
  .hi { color: var(--danger); font-weight: 800; }
  .st { border: none; background: none; padding: 0 2px; font-size: 14px; line-height: 16px; color: var(--text-disabled); opacity: 0; }
  .m:hover .st, .st.lit, .wide .st { opacity: 1; }
  .st.lit { color: var(--warn); }
  .st:hover { background: none !important; border: none; color: var(--warn); }
  .cnt { font-size: 10px; padding: 0 5px; border-radius: 8px; border: 1px solid var(--chrome-border-dark); background: var(--chrome); color: var(--muted); line-height: 14px; }
  .tg { --t: color-mix(in srgb, var(--c) 22%, var(--panel)); display: inline-block; font-size: 10.5px; font-weight: 600; line-height: 14px; padding: 0 5px; margin-right: 4px; border-radius: 3px; background: var(--t); color: color-mix(in srgb, var(--c) 65%, var(--text)); vertical-align: 1px; }
  .lab { display: inline-flex; gap: 3px; align-items: center; font-size: 10.5px; color: var(--muted); border: 1px solid var(--chrome-border); border-radius: 3px; padding: 0 4px; line-height: 14px; flex: 0 0 auto; }
  .wide .m { gap: 8px; }
  .wide .who { flex: 0 0 180px; white-space: nowrap; }
  .wide .sub { white-space: nowrap; }
  .empty { position: absolute; inset: 60px 20px auto; text-align: center; color: var(--muted); }
  .bad { color: var(--danger); }
  .spin { animation: turn 1s linear infinite; display: inline-flex; margin-left: auto; }
  @keyframes turn { to { transform: rotate(360deg); } }
</style>
