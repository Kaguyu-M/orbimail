<script lang="ts">
  // Vertical tabs, as in Orbiterm: mail, calendar, contacts, tools. A click on the open one folds the panel.
  import { api, emptyContact, type Cal } from "./api";
  import { app, type Side } from "./app.svelte";
  import { calendar } from "./calendar.svelte";
  import { book, nameOf } from "./contacts.svelte";
  import FolderTree from "./FolderTree.svelte";
  import { locale, tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import Logo from "./Logo.svelte";
  import { COLORS } from "./mail.svelte";
  import { theme } from "./theme.svelte";
  import type { ToolButton } from "./Toolbar.svelte";
  import { addDays, midnight, sameDay, weekNumber, weekStart } from "./when";

  /** buttons at the foot of the icon rail ("Moderne" theme, which has no toolbar) */
  let { tools }: { tools: ToolButton[] } = $props();
  let filter = $state("");
  const TABS: { id: Side; label: () => string; icon: string }[] = [
    { id: "mail", label: () => tr("Courrier"), icon: "mail" },
    { id: "calendar", label: () => tr("Agenda"), icon: "calendar" },
    { id: "contacts", label: () => tr("Contacts"), icon: "contacts" },
    { id: "tools", label: () => tr("Outils"), icon: "tools" },
  ];
  function tab(id: Side) {
    // folded by a second click, unless the click is there to come back from another view
    if (app.side === id && app.prefs.sidebar && (id === "tools" || app.active.kind === id)) return app.set("sidebar", false);
    app.side = id;
    if (!app.prefs.sidebar) app.set("sidebar", true);
    if (id === "mail" && app.active.kind !== "mail") app.activate("mail");
    if (id === "calendar" || id === "contacts") app.open(id);
  }

  const create = $derived(
    app.side === "calendar" ? { label: tr("Nouvel événement"), run: () => app.newEvent() }
    : app.side === "contacts" && app.books[0] ? { label: tr("Nouveau contact"), run: () => (app.contactDlg = emptyContact(app.books[0].id)) }
    : { label: tr("Nouveau message"), run: () => app.compose() },
  );

  // ---- small calendar
  let month = $state(new Date());
  $effect(() => void (month = new Date(calendar.day.getFullYear(), calendar.day.getMonth(), 1)));
  const cells = $derived.by(() => {
    const s = weekStart(month, app.prefs.week);
    return Array.from({ length: 42 }, (_, i) => addDays(s, i));
  });
  const kinds = $derived(app.cals.filter((c) => c.kind === "caldav" || c.kind === "local" || c.kind === "ics"));
  const saveCal = async (c: Cal) => (await app.run(() => api.calSave($state.snapshot(c) as Cal)), app.loadCals());
  function calMenu(e: MouseEvent, c: Cal) {
    e.preventDefault();
    const cardlike = c.kind === "carddav" || c.kind === "localbook";
    app.ctx = {
      x: e.clientX, y: e.clientY,
      items: [
        { label: tr("Renommer…"), icon: "edit", action: async () => { const n = await app.askText(tr("Renommer"), tr("Nom"), c.name); if (n?.trim()) saveCal({ ...c, name: n.trim() }); } },
        ...(cardlike ? [] : [{ label: tr("Couleur…"), icon: "palette", action: async () => { const x = await app.askText(c.name, tr("Couleur"), c.color, "color"); if (x) saveCal({ ...c, color: x }); } }]),
        { label: tr("Actualiser"), icon: "refresh", disabled: c.kind.startsWith("local"), action: () => app.sync(c.account_id || null) },
        { sep: true },
        { label: tr("Importer…"), icon: "download", disabled: c.readonly, action: () => app.importDialog(null, c.id) },
        { label: tr("Exporter…"), icon: "upload", action: () => app.exportDialog("cal", c.id, c.name, cardlike ? "vcf" : "ics") },
        { label: tr("Retirer d'Orbimail"), icon: "trash", action: async () => {
          const local = c.kind.startsWith("local");
          if (await app.confirm(local ? tr("Supprimer « {name} » et tout son contenu ?", { name: c.name }) : tr("Retirer « {name} » d'Orbimail ? Rien n'est supprimé sur le serveur.", { name: c.name }), tr("Retirer"))) { await app.run(() => api.calDelete(c.id)); app.loadCals(); }
        } },
      ],
    };
  }
  const color = () => COLORS[app.cals.length % COLORS.length];
  const blank = (kind: string, name: string, url = ""): Cal => ({ id: 0, account_id: "", kind, url, name, color: color(), visible: true, readonly: kind === "ics", comps: kind === "localbook" ? "VCARD" : kind === "ics" ? "VEVENT" : "VEVENT,VTODO", last_sync: 0, error: "" });
  function addMenu(e: MouseEvent, books: boolean) {
    const dav = app.accounts.filter((a) => a.kind !== "rss" && a.kind !== "local");
    app.ctx = {
      x: e.clientX, y: e.clientY,
      items: [
        { label: books ? tr("Nouveau carnet local…") : tr("Nouvel agenda local…"), icon: "plus", action: async () => { const n = await app.askText(books ? tr("Nouveau carnet") : tr("Nouvel agenda"), tr("Nom")); if (n?.trim()) saveCal(blank(books ? "localbook" : "local", n.trim())); } },
        ...(books ? [] : [{ label: tr("S'abonner à un agenda en ligne (ICS)…"), icon: "link", action: async () => {
          const u = await app.askText(tr("Agenda en ligne"), tr("Adresse (https:// ou webcal://)"), "https://");
          if (!u?.trim()) return;
          const n = await app.askText(tr("Agenda en ligne"), tr("Nom"), tr("Agenda en ligne"));
          if (n?.trim()) saveCal(blank("ics", n.trim(), u.trim().replace(/^webcal:/i, "https:")));
        } }]),
        { sep: true },
        ...dav.map((a) => ({ label: tr("Chercher les agendas et carnets de {name}…", { name: a.label }), icon: "refresh", action: () => discover(a.id) })),
        { label: tr("Compte CalDAV / CardDAV (Nextcloud…)…"), icon: "plus", action: () => (app.accountDlg = { kind: "dav" }) },
      ],
    };
  }
  async function discover(id: string) {
    const a = app.account(id)!;
    const u = await app.askText(a.label, tr("Adresse du serveur CalDAV / CardDAV (vide : recherche automatique)"), a.dav_url);
    if (u === null) return;
    const n = await app.run(() => api.davDiscover(id, u));
    if (n !== undefined) (app.toast(tr("{n} agenda(s) et carnet(s) ajouté(s).", { n })), app.loadCals());
  }
  const TOOLS = [
    { icon: "task", label: () => tr("Tâches"), run: () => app.open("tasks") },
    { icon: "note", label: () => tr("Notes"), run: () => app.open("notes") },
    { icon: "attach", label: () => tr("Pièces jointes"), run: () => app.open("files") },
    { icon: "outbox", label: () => tr("Boîte d'envoi"), run: () => app.open("outbox") },
  ];
  const KNOWN: [string, string][] = [["Microsoft Teams", "https://teams.microsoft.com"], ["Slack", "https://app.slack.com/client"], ["WhatsApp", "https://web.whatsapp.com"], ["Google Chat", "https://chat.google.com"], ["Telegram", "https://web.telegram.org"], ["Discord", "https://discord.com/app"], ["Messenger", "https://www.messenger.com"], ["Element", "https://app.element.io"]];
  function addChat() {
    const save = async (name: string, url: string) => {
      const id = crypto.randomUUID();
      await app.run(() => api.libSave("chat", { id, name, url, pos: app.lib.chat.length }));
      await app.loadLib();
      app.openChat(id);
    };
    app.pick = {
      title: tr("Ajouter une messagerie"),
      items: KNOWN.map(([n, u]) => ({ label: n, hint: new URL(u).host, icon: "chat", run: () => save(n, u) })),
      free: (t) => (/^\S+\.\S+$/.test(t) ? { label: tr("Ouvrir {url}", { url: t }), run: () => save(t.replace(/^https?:\/\//, "").split("/")[0], /^https?:/.test(t) ? t : `https://${t}`) } : null),
    };
  }
</script>

<div class="sidebar">
  {#if theme.modern}
    <nav class="rail">
      <button class="logo" title={tr("Accueil")} aria-label={tr("Accueil")} onclick={() => app.activate("home")}><Logo size={34} /></button>
      {#if !app.prefs.sidebar}<button class="primary add" title={create.label} aria-label={create.label} onclick={create.run}><Icon name="plus" size={20} /></button>{/if}
      {#each TABS as t (t.id)}
        <button class:on={app.side === t.id && app.active.kind !== "home"} title={t.label()} aria-label={t.label()} onclick={() => tab(t.id)}><Icon name={t.icon} size={22} />{#if t.id === "mail" && app.unread}<b>{app.unread > 99 ? "99+" : app.unread}</b>{/if}</button>
      {/each}
      <span class="grow"></span>
      {#each tools as b, i (i)}{#if !b.sep}<button class:on={b.active} title={b.title ?? b.label} aria-label={b.label} disabled={b.disabled} onclick={b.action}><Icon name={b.icon} size={20} /></button>{/if}{/each}
    </nav>
  {:else}
  <div class="vtabs">
    {#each TABS as t (t.id)}
      <button class="vtab" class:on={app.side === t.id && app.prefs.sidebar} onclick={() => tab(t.id)}><span><Icon name={t.icon} size={15} /> {t.label()}</span></button>
    {/each}
  </div>
  {/if}
  {#if app.prefs.sidebar}
    <div class="panel" style:width="{app.prefs.sidebarWidth}px">
      {#if theme.modern}<button class="primary new" onclick={create.run}><Icon name="plus" size={18} /> {create.label}</button>{/if}
      {#if app.side === "mail"}
        {#if !theme.modern || app.folders.length > 12 || filter}<div class="mini">
          <button title={tr("Nouveau message")} onclick={() => app.compose()}><Icon name="compose" /></button>
          <button title={tr("Envoyer et recevoir")} onclick={() => app.sync()}><Icon name="refresh" /></button>
          <button title={tr("S'abonner à un flux…")} onclick={() => app.addFeed()}><Icon name="rss" /></button>
          <input bind:value={filter} placeholder={tr("Filtrer les dossiers")} aria-label={tr("Filtrer les dossiers")} />
        </div>{/if}
        <div class="scroll"><FolderTree {filter} /></div>
      {:else if app.side === "calendar"}
        <div class="mc">
          <div class="mt"><button aria-label={tr("Précédent")} onclick={() => (month = new Date(month.getFullYear(), month.getMonth() - 1, 1))}><Icon name="back" size={11} /></button><b>{month.toLocaleDateString(locale(), { month: "long", year: "numeric" })}</b><button aria-label={tr("Suivant")} onclick={() => (month = new Date(month.getFullYear(), month.getMonth() + 1, 1))}><Icon name="forward" size={11} /></button></div>
          <div class="md">
            <span></span>{#each cells.slice(0, 7) as d (d.getTime())}<span class="muted">{d.toLocaleDateString(locale(), { weekday: "narrow" })}</span>{/each}
            {#each cells as d, i (d.getTime())}
              {#if i % 7 === 0}<span class="wk">{weekNumber(addDays(d, 3))}</span>{/if}
              <button class:out={d.getMonth() !== month.getMonth()} class:today={sameDay(d, new Date())} class:on={sameDay(d, calendar.day)} onclick={() => { calendar.day = midnight(d); app.open("calendar"); }}>{d.getDate()}</button>
            {/each}
          </div>
        </div>
        <div class="scroll">
          <div class="group">{tr("Agendas")}<button title={tr("Ajouter")} onclick={(e) => addMenu(e, false)}><Icon name="plus" size={12} /></button></div>
          {#each kinds as c (c.id)}
            <label class="cr" oncontextmenu={(e) => calMenu(e, c)} title={c.error || c.name}>
              <input type="checkbox" checked={c.visible} onchange={() => saveCal({ ...c, visible: !c.visible })} style:accent-color={c.color} /><span class="cn">{c.name}</span>
              {#if c.error}<Icon name="warning" size={13} />{/if}{#if c.readonly}<Icon name="lock" size={12} />{/if}
              <button title={tr("Menu")} onclick={(e) => calMenu(e, c)}><Icon name="more" size={12} /></button>
            </label>
          {/each}
          <div class="group">{tr("Tâches")}</div>
          <button class="tool" onclick={() => app.open("tasks")}><Icon name="task" size={18} /><span>{tr("Ouvrir les tâches")}</span></button>
        </div>
      {:else if app.side === "contacts"}
        <div class="scroll">
          <button class="tool" class:on={book.at === null} onclick={() => { book.at = null; app.open("contacts"); }}><Icon name="contacts" size={18} /><span>{tr("Tous les contacts")}</span></button>
          <button class="tool" class:on={book.at === "groups"} onclick={() => { book.at = "groups"; app.open("contacts"); }}><Icon name="people" size={18} /><span>{tr("Listes de diffusion")}</span></button>
          <button class="tool" class:on={book.at === "birthdays"} onclick={() => { book.at = "birthdays"; app.open("contacts"); }}><Icon name="star" size={18} /><span>{tr("Anniversaires")}</span></button>
          <div class="group">{tr("Carnets d'adresses")}<button title={tr("Ajouter")} onclick={(e) => addMenu(e, true)}><Icon name="plus" size={12} /></button></div>
          {#each app.books as c (c.id)}
            <button class="tool" class:on={book.at === c.id} title={c.error || c.name} onclick={() => { book.at = c.id; app.open("contacts"); }} oncontextmenu={(e) => calMenu(e, c)}><Icon name="contacts" /><span>{c.name}</span>{#if c.error}<Icon name="warning" size={13} />{/if}</button>
          {/each}
          {#if book.categories.length}
            <div class="group">{tr("Catégories")}</div>
            {#each book.categories as k (k)}<button class="tool" class:on={book.at === `cat:${k}`} onclick={() => { book.at = `cat:${k}`; app.open("contacts"); }}><Icon name="tag" /><span>{k}</span></button>{/each}
          {/if}
          {#if !book.all.length}<p class="muted pad">{tr("Aucun contact.")}</p>{:else}<p class="muted pad">{tr("{n} contact(s)", { n: book.all.length })}</p>{/if}
        </div>
      {:else}
        <div class="scroll">
          <div class="group">{tr("Organisation")}</div>
          {#each TOOLS as t (t.icon)}<button class="tool" onclick={t.run}><Icon name={t.icon} size={18} /><span>{t.label()}</span>{#if t.icon === "outbox" && app.waiting}<b class="n">{app.waiting}</b>{/if}</button>{/each}
          <div class="group">{tr("Messageries")}<button title={tr("Ajouter")} onclick={addChat}><Icon name="plus" size={12} /></button></div>
          {#each app.lib.chat as c (c.id)}
            <button class="tool" onclick={() => app.openChat(c.id)} oncontextmenu={(e) => { e.preventDefault(); app.ctx = { x: e.clientX, y: e.clientY, items: [
              { label: tr("Renommer…"), icon: "edit", action: async () => { const n = await app.askText(tr("Renommer"), tr("Nom"), c.name); if (n?.trim()) { await app.run(() => api.libSave("chat", { ...c, name: n.trim() })); app.loadLib(); } } },
              { label: tr("Retirer"), icon: "trash", action: async () => { app.drop(`chat-${c.id}`); await app.run(() => api.libDelete("chat", c.id)); app.loadLib(); } },
            ] }; }}><Icon name="chat" size={18} /><span>{c.name}</span></button>
          {:else}<button class="tool" onclick={addChat}><Icon name="plus" size={14} /><span>{tr("Teams, Slack, WhatsApp…")}</span></button>{/each}
          <div class="group">{tr("Automatisation")}</div>
          <button class="tool" onclick={() => (app.settings = "rules")}><Icon name="rule" size={18} /><span>{tr("Règles")}</span></button>
          <button class="tool" onclick={() => (app.settings = "quick")}><Icon name="bolt" size={18} /><span>{tr("Actions rapides")}</span></button>
          <button class="tool" onclick={() => (app.settings = "texts")}><Icon name="draft" size={18} /><span>{tr("Modèles et textes rapides")}</span></button>
          <div class="group">{tr("Données")}</div>
          <button class="tool" onclick={() => app.importDialog()}><Icon name="download" size={18} /><span>{tr("Importer…")}</span></button>
          <button class="tool" onclick={() => app.backupDialog()}><Icon name="save" size={18} /><span>{tr("Sauvegarder…")}</span></button>
          <button class="tool" onclick={() => app.restoreDialog()}><Icon name="upload" size={18} /><span>{tr("Restaurer…")}</span></button>
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .sidebar { display: flex; min-height: 0; height: 100%; background: var(--panel); }
  .rail { display: flex; flex-direction: column; align-items: center; gap: 4px; width: 60px; flex: 0 0 auto; padding: 12px 0; box-sizing: border-box; overflow: hidden auto; }
  .rail button { position: relative; flex: 0 0 auto; width: 42px; height: 42px; padding: 0; justify-content: center; border: none; border-radius: 12px; background: none; color: var(--muted); }
  .rail button:hover { background: var(--hover); color: var(--text); }
  .rail button.on { background: var(--selected); color: var(--accent); }
  .rail .add { background: var(--accent); color: var(--accent-text); margin-bottom: 8px; }
  .rail .logo { margin-bottom: 8px; }
  .rail b { position: absolute; top: 1px; right: 0; min-width: 16px; box-sizing: border-box; padding: 0 4px; border-radius: 8px; background: var(--accent); color: var(--accent-text); font-size: 10px; line-height: 16px; font-weight: 600; text-align: center; }
  .grow { flex: 1; }
  .new { margin: 14px 12px 6px; padding: 9px 14px; justify-content: center; gap: 8px; font-weight: 600; flex: 0 0 auto; }
  .vtabs { display: flex; flex-direction: column; width: 24px; background: var(--chrome); border-right: 1px solid var(--chrome-border); padding-top: 2px; }
  /* on a span: WebKitGTK ignores the vertical writing mode of a button */
  .vtab span { writing-mode: vertical-rl; transform: rotate(180deg); display: flex; align-items: center; gap: 6px; white-space: nowrap; }
  .vtab { display: flex; justify-content: center; padding: 10px 0; margin: 1px 0; border: 1px solid transparent; border-radius: 0; background: none; color: var(--text); font-size: 12px; width: 23px; }
  .vtab :global(svg) { transform: rotate(90deg); }
  .vtab:hover { background: var(--hover); }
  .vtab.on { background: var(--panel); border-color: var(--chrome-border); border-right-color: var(--panel); font-weight: 600; box-shadow: inset 3px 0 0 var(--accent); }
  .panel { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .mini { display: flex; align-items: center; gap: 1px; padding: 3px 4px; border-bottom: 1px solid var(--chrome-border); }
  .mini button { padding: 2px 3px; border: 1px solid transparent; border-radius: 2px; background: none; display: flex; }
  .mini button:hover { background: var(--hover); border-color: var(--hover-border); }
  .mini input { flex: 1; margin-left: 4px; min-width: 40px; padding: 2px 5px; font-size: 12px; }
  .scroll { flex: 1; overflow: auto; min-height: 0; }
  .group { display: flex; justify-content: space-between; align-items: center; font-weight: 600; padding: 8px 8px 3px; color: var(--brand); border-bottom: 1px solid var(--chrome-border); margin-bottom: 2px; }
  .group button { border: none; background: none; padding: 2px 4px; display: flex; }
  .group button:hover { background: var(--hover); }
  .tool { display: flex; align-items: center; gap: 8px; width: 100%; padding: 3px 10px; border: 1px solid transparent; border-radius: 0; background: none; text-align: left; min-height: 26px; }
  .tool:hover { background: var(--hover); }
  .tool.on { background: var(--selected); }
  .tool span { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .n { color: var(--accent); font-size: 11px; }
  .mc { padding: 8px; border-bottom: 1px solid var(--chrome-border); }
  .mt { display: flex; align-items: center; justify-content: space-between; }
  .mt button { border: none; background: none; display: flex; padding: 4px; }
  .mt b::first-letter { text-transform: uppercase; }
  .md button { justify-content: center; }
  .md { display: grid; grid-template-columns: 20px repeat(7, 1fr); text-align: center; font-size: 11.5px; align-items: center; }
  .md button { border: none; background: none; padding: 3px 0; border-radius: 3px; font-size: 11.5px; }
  .md button:hover { background: var(--hover); }
  .md .out { color: var(--text-disabled); }
  .md .on { background: var(--selected); }
  .md .today { background: var(--accent); color: var(--accent-text); }
  .wk { color: var(--text-disabled); font-size: 10px; }
  .cr { display: flex; align-items: center; gap: 7px; padding: 3px 8px 3px 10px; }
  .cr:hover { background: var(--hover); }
  .cr button { border: none; background: none; display: flex; padding: 1px 3px; }
  .cn { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pad { padding: 8px 10px; font-size: 12px; }
</style>
