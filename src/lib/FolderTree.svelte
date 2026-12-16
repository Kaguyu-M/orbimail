<script lang="ts">
  // Folders: unified views, favourites, saved searches, tags, then each account.
  import { api, type Account, type Folder } from "./api";
  import { app } from "./app.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { COLORS, folderLabel, mail, roleIcon, VIEWS, type Place } from "./mail.svelte";
  import type { MenuItem } from "./MenuBar.svelte";
  import { drag } from "./drag.svelte";
  import { hm } from "./when";

  let { filter = "" }: { filter?: string } = $props();

  const folded = (id: string) => app.prefs.folded.includes(id);
  const fold = (id: string) => app.set("folded", folded(id) ? app.prefs.folded.filter((x) => x !== id) : [...app.prefs.folded, id]);
  const MAIN = ["inbox", "unread", "flagged", "snoozed", "drafts", "sent"];
  const accounts = $derived(app.shown.filter((a) => a.kind !== "dav"));
  const many = $derived(accounts.length > 1);
  const counts = $derived.by(() => {
    const ids = new Set(app.shown.map((a) => a.id));
    const own = app.folders.filter((f) => ids.has(f.account_id));
    return (v: string) => (v === "inbox" || v === "unread" ? own.filter((f) => v === "unread" ? !["trash", "junk"].includes(f.role) : f.role === "inbox").reduce((n, f) => n + f.unread, 0) : v === "drafts" ? own.filter((f) => f.role === "drafts").reduce((n, f) => n + f.total, 0) : 0);
  });

  interface Node { f: Folder; depth: number; label: string; kids: boolean }
  const ORDER = ["inbox", "drafts", "sent", "archive", "junk", "trash"];
  /** tree of the folders of an account: usual ones first, then by name */
  function nodes(a: Account): Node[] {
    const all = app.folders.filter((f) => f.account_id === a.id);
    const byName = new Map(all.map((f) => [f.name, f]));
    const parent = (f: Folder) => {
      const i = f.delim ? f.name.lastIndexOf(f.delim) : -1;
      return i > 0 ? byName.get(f.name.slice(0, i)) : undefined;
    };
    const kids = new Map<number, Folder[]>();
    for (const f of all) {
      const p = parent(f)?.id ?? 0;
      kids.set(p, [...(kids.get(p) ?? []), f]);
    }
    const rank = (f: Folder) => (ORDER.indexOf(f.role) + 1 || 99);
    const out: Node[] = [];
    const walk = (p: number, depth: number) => {
      for (const f of (kids.get(p) ?? []).sort((x, y) => rank(x) - rank(y) || x.name.localeCompare(y.name))) {
        const has = kids.has(f.id);
        const up = parent(f);
        const own = up ? f.name.slice(up.name.length + f.delim.length) : f.name;
        const label = folderLabel(own, f.role);
        if (!filter || label.toLowerCase().includes(filter.toLowerCase())) out.push({ f, depth: filter ? 0 : depth, label, kids: has });
        if (has && (filter || !folded(`f${f.id}`))) walk(f.id, depth + 1);
      }
    };
    walk(0, 0);
    return out;
  }
  const at = (p: Place) => mail.place.folder === p.folder && mail.place.view === p.view && mail.place.tag === p.tag && mail.place.smart === p.smart && mail.place.account === p.account;
  const openFolder = (f: Folder, label: string) => f.selectable && mail.go({ folder: f.id, title: label, icon: app.account(f.account_id)?.kind === "rss" ? "rss" : roleIcon(f.role) });

  function menu(e: MouseEvent, items: MenuItem[]) {
    e.preventDefault();
    app.ctx = { x: e.clientX, y: e.clientY, items };
  }
  async function create(account: string, parent: number | null) {
    if (app.account(account)?.kind === "rss") return addFeed();
    const n = await app.askText(tr("Nouveau dossier"), tr("Nom"));
    if (n?.trim()) app.run(() => api.folderCreate(account, parent, n.trim()));
  }
  async function dedupe(account: string, folder: number) {
    const ids = await app.run(() => api.dupes(account, folder));
    if (!ids) return;
    if (!ids.length) return void app.toast(tr("Aucun message en double."));
    if (await app.confirm(tr("{n} message(s) présent(s) plusieurs fois dans un même dossier. Garder un seul exemplaire de chacun et mettre les autres à la corbeille ?", { n: ids.length }), tr("Mettre à la corbeille")))
      if (await app.run(async () => (await api.act(ids, { kind: "trash" }), true))) app.toast(tr("{n} doublon(s) supprimé(s).", { n: ids.length }));
  }
  const addFeed = () => app.addFeed();
  function folderMenu(f: Folder, label: string): MenuItem[] {
    const rss = app.account(f.account_id)?.kind === "rss";
    const own = !f.role || rss;
    return [
      { label: tr("Tout marquer comme lu"), icon: "mail_open", disabled: !f.unread, action: () => app.run(() => api.folderAllRead(f.id)) },
      { label: tr("Favori"), icon: "star", checked: f.fav, action: () => app.run(async () => { await api.folderFav(f.id, !f.fav); await app.loadFolders(); }) },
      { sep: true },
      { label: rss ? tr("S'abonner à un flux…") : tr("Nouveau sous-dossier…"), icon: "newfolder", action: () => create(f.account_id, rss ? null : f.id) },
      { label: tr("Renommer…"), icon: "edit", disabled: !own, action: async () => {
        const n = await app.askText(tr("Renommer le dossier"), tr("Nom"), label);
        if (n?.trim() && n !== label) app.run(() => api.folderRename(f.id, n.trim()));
      } },
      { label: rss ? tr("Se désabonner") : tr("Supprimer le dossier"), icon: "trash", disabled: !own, action: async () => {
        if (await app.confirm(tr("Supprimer « {name} » et tous ses messages ?", { name: label }))) {
          if ((await app.run(async () => (await api.folderDelete(f.id), true))) && mail.place.folder === f.id) mail.goView("inbox");
        }
      } },
      ...(f.role === "trash" || f.role === "junk" ? [{ label: tr("Vider"), icon: "trash", disabled: !f.total, action: async () => {
        if (await app.confirm(tr("Supprimer définitivement les {n} messages de « {name} » ?", { n: f.total, name: label }), tr("Vider"))) app.run(() => api.folderEmpty(f.id));
      } } as MenuItem] : []),
      { sep: true },
      { label: tr("Appliquer les règles maintenant"), icon: "rule", disabled: !app.lib.rule.length, action: async () => {
        const n = await app.run(() => api.rulesRun(f.id, null));
        if (n !== undefined) app.toast(tr("{n} message(s) traité(s).", { n }));
      } },
      { label: tr("Supprimer les doublons…"), icon: "trash", disabled: rss || f.role === "trash" || f.total < 2, action: () => dedupe(f.account_id, f.id) },
      { label: tr("Importer dans ce dossier…"), icon: "download", disabled: rss, action: () => app.importDialog(f.id) },
      { label: tr("Exporter le dossier (mbox)…"), icon: "upload", action: () => app.exportDialog("folder", f.id, label, "mbox") },
    ];
  }
  function accountMenu(a: Account): MenuItem[] {
    if (a.kind === "rss") return [{ label: tr("S'abonner à un flux…"), icon: "plus", action: addFeed }, { label: tr("Actualiser"), icon: "refresh", action: () => app.sync(a.id) }];
    return [
      { label: tr("Envoyer et recevoir"), icon: "refresh", action: () => app.sync(a.id) },
      { label: tr("Nouveau dossier…"), icon: "newfolder", action: () => create(a.id, null) },
      { label: tr("Supprimer les doublons…"), icon: "trash", action: () => dedupe(a.id, 0) },
      { sep: true },
      { label: tr("Paramètres du compte…"), icon: "settings", disabled: a.kind === "local", action: () => (app.accountDlg = { ...a }) },
    ];
  }
  function viewMenu(id: string): MenuItem[] {
    return id === "inbox"
      ? [{ label: tr("Tout marquer comme lu"), icon: "mail_open", action: () => app.folders.filter((f) => f.role === "inbox" && f.unread && app.shown.some((a) => a.id === f.account_id)).forEach((f) => app.run(() => api.folderAllRead(f.id))) }]
      : [{ label: tr("Actualiser"), icon: "refresh", action: () => app.sync() }];
  }
  async function newSmart() {
    const s = await app.askText(tr("Nouveau dossier intelligent"), tr("Recherche (ex. : de:marie avec:pj après:30j)"), mail.search);
    if (!s?.trim()) return;
    const n = await app.askText(tr("Nouveau dossier intelligent"), tr("Nom"), s);
    if (!n?.trim()) return;
    await app.run(() => api.libSave("smart", { id: crypto.randomUUID(), name: n.trim(), search: s.trim(), pos: app.lib.smart.length }));
    app.loadLib();
  }
  async function newTag() {
    const n = await app.askText(tr("Nouvelle étiquette"), tr("Nom"));
    if (n?.trim()) await app.run(() => api.tagSave(0, n.trim(), COLORS[app.tags.length % COLORS.length]));
    app.loadTags();
  }
  const dot = (a: Account) => {
    const s = app.status[a.id]?.state;
    return s === "error" || s === "auth" ? "bad" : s === "sync" || s === "connect" ? "busy" : s === "ok" ? "ok" : "";
  };
  const hover = (id: number) => drag.on && drag.kind === "msg" && drag.over === `folder-${id}`;
</script>

{#snippet head(id: string, label: string, add?: () => void)}
  <div class="group">
    <button class="gt" onclick={() => fold(id)}><span class="ar" class:shut={folded(id)}><Icon name="caret" size={9} /></span>{label}</button>
    {#if add}<button class="add" title={tr("Ajouter")} aria-label={tr("Ajouter")} onclick={add}><Icon name="plus" size={12} /></button>{/if}
  </div>
{/snippet}
{#snippet row(label: string, icon: string, n: number, on: boolean, go: () => void, ctx: (e: MouseEvent) => void, depth = 0, color = "", bold = false)}
  <button class="row" class:on class:bold style:padding-left="{10 + depth * 14}px" onclick={go} oncontextmenu={ctx} title={label}>
    {#if color}<span class="sw" style:background={color}></span>{:else}<Icon name={icon} size={16} />{/if}
    <span class="lb">{label}</span>
    {#if n}<span class="n">{n}</span>{/if}
  </button>
{/snippet}

<div class="tree">
  {#if !filter}
    {@render head("views", many ? tr("Tous les comptes") : tr("Vues"))}
    {#if !folded("views")}
      {#each VIEWS.filter((v) => MAIN.includes(v.id) || folded("+views")) as v (v.id)}
        {@render row(v.label, v.icon, counts(v.id), at({ view: v.id, title: "", icon: "" }), () => mail.goView(v.id), (e) => menu(e, viewMenu(v.id)), 0, "", v.id === "inbox" && counts("inbox") > 0)}
      {/each}
      <button class="more" onclick={() => fold("+views")}>{folded("+views") ? tr("Moins de vues") : tr("Plus de vues…")}</button>
    {/if}
    {#if app.folders.some((f) => f.fav)}
      {@render head("fav", tr("Favoris"))}
      {#if !folded("fav")}
        {#each app.folders.filter((f) => f.fav) as f (f.id)}
          {@const label = folderLabel(f.name, f.role)}
          {@render row(label, roleIcon(f.role), f.unread, at({ folder: f.id, title: "", icon: "" }), () => openFolder(f, label), (e) => menu(e, folderMenu(f, label)))}
        {/each}
      {/if}
    {/if}
    {@render head("smart", tr("Dossiers intelligents"), newSmart)}
    {#if !folded("smart")}
      {#each app.lib.smart as s (s.id)}
        {@render row(s.name, "filter", 0, at({ smart: s.id, title: "", icon: "" }), () => mail.go({ smart: s.id, title: s.name, icon: "filter" }), (e) => menu(e, [
          { label: tr("Modifier la recherche…"), icon: "edit", action: async () => {
            const q = await app.askText(s.name, tr("Recherche (ex. : de:marie avec:pj après:30j)"), s.search);
            if (q?.trim()) { await app.run(() => api.libSave("smart", { ...s, search: q.trim() })); await app.loadLib(); mail.load(); }
          } },
          { label: tr("Supprimer"), icon: "trash", action: async () => { await app.run(() => api.libDelete("smart", s.id)); app.loadLib(); } },
        ]))}
      {/each}
    {/if}
    {@render head("tags", tr("Étiquettes"), newTag)}
    {#if !folded("tags")}
      {#each app.tags as t (t.id)}
        <div data-drop="tag-{t.id}" class:drop={drag.on && drag.over === `tag-${t.id}`}>
          {@render row(t.name, "", 0, at({ tag: t.id, title: "", icon: "" }), () => mail.go({ tag: t.id, title: t.name, icon: "tag" }), (e) => menu(e, [
            { label: tr("Renommer…"), icon: "edit", action: async () => { const n = await app.askText(tr("Étiquette"), tr("Nom"), t.name); if (n?.trim()) { await app.run(() => api.tagSave(t.id, n.trim(), t.color)); app.loadTags(); } } },
            { label: tr("Couleur…"), icon: "palette", action: async () => { const c = await app.askText(t.name, tr("Couleur"), t.color, "color"); if (c) { await app.run(() => api.tagSave(t.id, t.name, c)); app.loadTags(); } } },
            { label: tr("Supprimer"), icon: "trash", action: async () => { if (await app.confirm(tr("Supprimer l'étiquette « {name} » ?", { name: t.name }))) { await app.run(() => api.tagDelete(t.id)); app.loadTags(); } } },
          ]), 0, t.color)}
        </div>
      {/each}
    {/if}
  {/if}

  {#each accounts as a (a.id)}
    {@const list = nodes(a)}
    {#if a.kind !== "local" || list.some((n) => n.f.total)}
      {#if !filter || list.length}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="group" oncontextmenu={(e) => menu(e, accountMenu(a))}>
          <button class="gt" onclick={() => fold(a.id)} title={app.status[a.id] ? `${app.status[a.id].text} ${app.status[a.id].at ? hm(app.status[a.id].at) : ""}` : a.email}>
            <span class="ar" class:shut={folded(a.id)}><Icon name="caret" size={9} /></span>
            <span class="bar" style:background={a.color || "var(--accent)"}></span><span class="an">{a.label || a.email}</span>
            {#if dot(a)}<span class="dot {dot(a)}"></span>{/if}
          </button>
          <button class="add" title={tr("Menu du compte")} aria-label={tr("Menu du compte")} onclick={(e) => menu(e, accountMenu(a))}><Icon name="more" size={13} /></button>
        </div>
        {#if filter || !folded(a.id)}
          {#each list as n (n.f.id)}
            <div class="fl" data-drop={n.f.selectable ? `folder-${n.f.id}` : undefined} class:drop={hover(n.f.id)}>
              {#if n.kids && !filter}<button class="ex" style:left="{n.depth * 14}px" aria-label={tr("Plier")} onclick={() => fold(`f${n.f.id}`)}><span class="ar" class:shut={folded(`f${n.f.id}`)}><Icon name="caret" size={8} /></span></button>{/if}
              {@render row(n.label, a.kind === "rss" ? "rss" : roleIcon(n.f.role), n.f.role === "drafts" ? n.f.total : n.f.role === "trash" || n.f.role === "sent" ? 0 : n.f.unread, at({ folder: n.f.id, title: "", icon: "" }), () => openFolder(n.f, n.label), (e) => menu(e, folderMenu(n.f, n.label)), n.depth, "", n.f.unread > 0 && n.f.role !== "junk" && n.f.role !== "trash")}
            </div>
          {/each}
        {/if}
      {/if}
    {/if}
  {/each}
  {#if !accounts.some((a) => a.kind === "imap" || a.kind === "pop3")}
    <button class="more" onclick={() => (app.accountDlg = {})}>+ {tr("Ajouter un compte")}</button>
  {/if}
</div>

<style>
  .tree { padding-bottom: 12px; }
  .group { display: flex; align-items: center; border-bottom: 1px solid var(--chrome-border); margin: 6px 0 2px; }
  .gt { flex: 1; min-width: 0; display: flex; align-items: center; gap: 5px; padding: 3px 4px 3px 5px; border: none; background: none; font-weight: 600; color: var(--brand); text-align: left; }
  .gt:hover { background: none; text-decoration: underline; }
  .an { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ar { display: inline-flex; width: 10px; justify-content: center; }
  .ar.shut { transform: rotate(-90deg); }
  .bar { width: 4px; height: 12px; border-radius: 2px; flex: 0 0 auto; }
  .add { border: none; background: none; padding: 2px 5px; display: flex; color: var(--muted); }
  .add:hover { background: var(--hover); }
  .row { display: flex; align-items: center; gap: 7px; width: 100%; padding: 2px 8px 2px 10px; border: 1px solid transparent; border-radius: 0; background: none; text-align: left; min-height: 24px; }
  .row:hover { background: var(--hover); border-color: transparent; }
  .row.on { background: var(--selected); }
  .row.bold .lb { font-weight: 600; }
  .lb { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .n { font-size: 11px; color: var(--accent); font-weight: 600; }
  .sw { width: 10px; height: 10px; border-radius: 3px; margin: 0 3px; flex: 0 0 auto; }
  .more { border: none; background: none; color: var(--muted); font-size: 11px; padding: 3px 10px 3px 33px; text-align: left; }
  .more:hover { text-decoration: underline; background: none; }
  .fl { position: relative; }
  .ex { position: absolute; top: 0; height: 24px; width: 12px; padding: 0; border: none; background: none; z-index: 1; }
  .drop { outline: 2px solid var(--accent); outline-offset: -2px; background: var(--hover); }
  .dot { width: 7px; height: 7px; border-radius: 50%; margin-left: auto; flex: 0 0 auto; }
  .dot.ok { background: var(--ok); }
  .dot.busy { background: var(--warn); }
  .dot.bad { background: var(--danger); }
</style>
