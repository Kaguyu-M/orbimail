<script lang="ts">
  import { onMount } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import AccountDialog from "$lib/AccountDialog.svelte";
  import { api, showAddr } from "$lib/api";
  import { app } from "$lib/app.svelte";
  import BrowserView from "$lib/BrowserView.svelte";
  import CalendarView from "$lib/CalendarView.svelte";
  import Compose from "$lib/Compose.svelte";
  import ContactDialog from "$lib/ContactDialog.svelte";
  import ContactsView from "$lib/ContactsView.svelte";
  import ContextMenu from "$lib/ContextMenu.svelte";
  import EventDialog from "$lib/EventDialog.svelte";
  import FilesView from "$lib/FilesView.svelte";
  import HomeTab from "$lib/HomeTab.svelte";
  import { tr } from "$lib/i18n.svelte";
  import Icon from "$lib/Icon.svelte";
  import Logo from "$lib/Logo.svelte";
  import { mail, showSource } from "$lib/mail.svelte";
  import MenuBar, { type Menu, type MenuItem } from "$lib/MenuBar.svelte";
  import Modal from "$lib/Modal.svelte";
  import MsgList from "$lib/MsgList.svelte";
  import NotesView from "$lib/NotesView.svelte";
  import OutboxView from "$lib/OutboxView.svelte";
  import Palette from "$lib/Palette.svelte";
  import { UI_THEMES, otherForm, themeOf, type UiTheme } from "$lib/themes";
  import Prompts from "$lib/Prompts.svelte";
  import Reader from "$lib/Reader.svelte";
  import SettingsDialog from "$lib/SettingsDialog.svelte";
  import { actionOf, comboOf, menuLabel, quickIndex, type ActionId } from "$lib/shortcuts";
  import Sidebar from "$lib/Sidebar.svelte";
  import TasksView from "$lib/TasksView.svelte";
  import MigrateDialog from "$lib/MigrateDialog.svelte";
  import UpdateDialog from "$lib/UpdateDialog.svelte";
  import { theme } from "$lib/theme.svelte";
  import Toolbar, { type ToolButton } from "$lib/Toolbar.svelte";
  import { emptyContact } from "$lib/api";
  import { hm } from "$lib/when";
  import Locked from "$lib/Locked.svelte";
  // after the components: the global styles keep coming after theirs
  import "$lib/theme.css";
  import "$lib/modern-base.css";
  import "$lib/modern.css";

  let list: MsgList | undefined = $state();
  let failed = $state("");
  let locked = $state("");

  onMount(() => {
    const fail = (e: { message?: string }) => void (failed = e?.message ?? String(e));
    api.vaultLocked().then((why) => {
      if (why) locked = why;
      else app.boot().then(() => mail.load(), fail);
    }, fail);
  });
  // the list follows the store
  $effect(() => {
    if (app.mailTick) mail.load();
  });
  let profile = "";
  $effect(() => {
    if (app.prefs.profile !== profile) {
      profile = app.prefs.profile;
      if (app.ready) mail.goView("inbox");
    }
  });

  // ---- theme
  let systemDark = $state(matchMedia("(prefers-color-scheme: dark)").matches);
  onMount(() => {
    const m = matchMedia("(prefers-color-scheme: dark)");
    const f = () => (systemDark = m.matches);
    m.addEventListener("change", f);
    return () => m.removeEventListener("change", f);
  });
  $effect(() => {
    const t = themeOf(app.prefs.uiTheme);
    const dark = t.dark ?? systemDark;
    const root = document.documentElement;
    root.dataset.theme = dark ? "dark" : "light";
    if (t.skin) root.dataset.skin = t.skin;
    else delete root.dataset.skin;
    if (t.modern) root.dataset.form = "modern";
    else delete root.dataset.form;
    theme.dark = dark;
    theme.modern = t.modern;
    getCurrentWindow().setTheme(t.dark === null ? null : dark ? "dark" : "light").catch(() => {});
  });
  // switching the form and back returns to the same theme, violet included
  let before: UiTheme | null = null;
  function switchForm() {
    const now = app.prefs.uiTheme;
    const to = before && otherForm(before) === now ? before : otherForm(now);
    before = now;
    app.set("uiTheme", to);
  }
  $effect(() => {
    getCurrentWindow().setTitle(`${app.unread ? `(${app.unread}) ` : ""}${app.active.title} — Orbimail`).catch(() => {});
  });

  // ---- actions
  /** message the actions are about: the one of the tab, or the selection of the list */
  const inMail = $derived(app.active.kind === "mail");
  const ids = $derived(app.active.kind === "message" ? [app.active.msg!] : inMail ? mail.sel : []);
  const one = $derived(ids.length === 1 ? ids[0] : null);
  async function fullscreen() {
    const w = getCurrentWindow();
    await w.setFullscreen(!(await w.isFullscreen()));
  }
  function run(a: ActionId) {
    const need = (f: () => void) => ids.length && f();
    const msg = (mode: string) => one && app.reply(one, mode);
    const gone = (f: () => unknown) => need(async () => {
      const key = app.active.kind === "message" ? app.active.key : "";
      if ((await f()) && key) app.drop(key);
    });
    switch (a) {
      case "compose": return app.compose();
      case "reply": return msg("reply");
      case "replyAll": return msg("replyall");
      case "forward": return msg("forward");
      case "archive": return gone(() => mail.archive(ids));
      case "delete": return gone(() => mail.remove(ids));
      case "junk": return gone(() => mail.junk(ids));
      case "read": return need(() => mail.read(ids));
      case "star": return need(() => mail.star(ids));
      case "pin": return need(() => mail.pin(ids));
      case "snooze": return need(() => mail.snooze(ids));
      case "tag": return need(() => mail.tagPick(ids));
      case "move": return need(() => mail.movePick(ids));
      case "next": return mail.move(1);
      case "prev": return mail.move(-1);
      case "open": return void (one && inMail && app.openMessage(one, mail.current?.subject ?? ""));
      case "sync": return void app.sync();
      case "search": {
        if (!inMail) app.activate("mail");
        return void setTimeout(() => list?.focusSearch(), 20);
      }
      case "palette": return void (app.palette = true);
      case "send": return void window.dispatchEvent(new Event("orbimail-send"));
      case "sendLater": return void window.dispatchEvent(new Event("orbimail-later"));
      case "closeTab": return void app.close(app.activeKey);
      case "nextTab": return app.cycle(1);
      case "prevTab": return app.cycle(-1);
      case "mail": return app.activate("mail");
      case "calendar": return app.open("calendar");
      case "contacts": return app.open("contacts");
      case "tasks": return app.open("tasks");
      case "newEvent": return app.newEvent();
      case "newTask": return app.newTask();
      case "newContact": return void (app.books[0] && (app.contactDlg = emptyContact(app.books[0].id)));
      case "print": return void window.dispatchEvent(new Event("orbimail-print"));
      case "source": return void (one && showSource(one));
      case "sidebar": return app.set("sidebar", !app.prefs.sidebar);
      case "settings": return void (app.settings = "general");
      case "fullscreen": return void fullscreen();
    }
  }
  const LIST_ONLY: ActionId[] = ["next", "prev", "open"];
  const WRITING: ActionId[] = ["send", "sendLater"];
  function key(e: KeyboardEvent) {
    if (e.defaultPrevented || locked) return;
    const a = actionOf(app.prefs.keys, e);
    const t = e.target as HTMLElement | null;
    const typing = t instanceof HTMLElement && !!t.closest("input:not([type=checkbox],[type=radio]),textarea,select,[contenteditable]");
    if (app.modal) return;
    const c = comboOf(e);
    if (!e.ctrlKey && !e.metaKey && !e.altKey && !/^F\d/.test(e.key) && (typing || app.active.kind === "compose" || app.ctx || app.menuOpen)) return;
    if (c === "Escape" && mail.sel.length > 1) return mail.select(mail.cur ?? mail.sel[0]);
    if (inMail && c === "Ctrl+KeyA" && !typing) {
      e.preventDefault();
      mail.sel = mail.flat.map((r) => r.id);
      return;
    }
    if (inMail && (c === "Shift+ArrowDown" || c === "Shift+ArrowUp")) return e.preventDefault(), mail.move(c.endsWith("Down") ? 1 : -1, true);
    const q = quickIndex(c);
    if (q >= 0 && ids.length && app.lib.quickaction[q]) return e.preventDefault(), void mail.quick(app.lib.quickaction[q], ids);
    if (!a || (LIST_ONLY.includes(a) && (!inMail || t?.closest?.("button"))) || (WRITING.includes(a) && app.active.kind !== "compose")) return;
    // the message being written keeps its own Ctrl+U, Ctrl+J…
    if (app.active.kind === "compose" && ["read", "reply", "replyAll", "forward", "junk", "print"].includes(a)) return;
    e.preventDefault();
    run(a);
  }

  // ---- menus
  const sc = (a: ActionId) => menuLabel(app.prefs.keys, a);
  const it = (a: ActionId, label: string, icon = "", disabled = false): MenuItem => ({ label, icon, shortcut: sc(a), disabled, action: () => run(a) });
  const none = $derived(!ids.length);
  const menus: Menu[] = $derived([
    { label: tr("Fichier"), items: () => [
      it("compose", tr("Nouveau message"), "compose"), it("newEvent", tr("Nouvel événement"), "calendar"), it("newTask", tr("Nouvelle tâche"), "task"), it("newContact", tr("Nouveau contact"), "contacts"), { sep: true },
      { label: tr("Ajouter un compte…"), icon: "plus", action: () => (app.accountDlg = {}) }, { label: tr("S'abonner à un flux…"), icon: "rss", action: () => app.addFeed() }, it("sync", tr("Envoyer et recevoir"), "refresh"), { sep: true },
      { label: tr("Importer…"), icon: "download", action: () => app.importDialog() }, { label: tr("Venir de Thunderbird ou d'Outlook…"), icon: "download", action: () => (app.migrate = {}) }, { label: tr("Sauvegarder…"), icon: "save", action: () => app.backupDialog() }, { label: tr("Restaurer…"), icon: "upload", action: () => app.restoreDialog() }, { sep: true },
      it("print", tr("Imprimer…"), "print", one === null), it("closeTab", tr("Fermer l'onglet"), "close", ["home", "mail"].includes(app.active.kind)), { label: tr("Quitter"), icon: "exit", action: () => api.quit() },
    ] },
    { label: tr("Message"), items: () => [
      it("reply", tr("Répondre"), "reply", one === null), it("replyAll", tr("Répondre à tous"), "reply_all", one === null), it("forward", tr("Transférer"), "forward_mail", one === null), { sep: true },
      it("read", tr("Lu / non lu"), "mail", none), it("star", tr("Suivi"), "star", none), it("pin", tr("Épingler"), "pin", none), it("tag", tr("Étiqueter…"), "tag", none), it("snooze", tr("Reporter…"), "clock", none), { label: tr("Attendre une réponse"), icon: "eye", disabled: none, action: () => mail.watch(ids) }, { sep: true },
      it("archive", tr("Archiver"), "archive", none), it("move", tr("Déplacer vers…"), "folder", none), it("junk", tr("Indésirable"), "junk", none), it("delete", tr("Supprimer"), "trash", none), { sep: true },
      it("source", tr("Source du message"), "file", one === null),
    ] },
    { label: tr("Aller à"), items: () => [
      it("mail", tr("Courrier"), "mail"), it("calendar", tr("Agenda"), "calendar"), it("contacts", tr("Contacts"), "contacts"), it("tasks", tr("Tâches"), "task"),
      { label: tr("Notes"), icon: "note", action: () => app.open("notes") }, { label: tr("Pièces jointes"), icon: "attach", action: () => app.open("files") }, { label: tr("Boîte d'envoi"), icon: "outbox", action: () => app.open("outbox") }, { label: tr("Accueil"), icon: "home", action: () => app.activate("home") },
      ...(app.lib.chat.length ? [{ sep: true } as MenuItem, ...app.lib.chat.map((c) => ({ label: c.name, icon: "chat", action: () => app.openChat(c.id) }))] : []), { sep: true },
      it("search", tr("Rechercher"), "search"), it("palette", tr("Palette de commandes"), "bolt"),
    ] },
    { label: tr("Affichage"), items: () => [
      ...([["right", tr("Message à droite")], ["bottom", tr("Message en dessous")], ["none", tr("Message dans un onglet")]] as const).map(([id, label]) => ({ label, checked: app.prefs.layout === id, action: () => app.set("layout", id) })), { sep: true },
      { label: tr("Grouper par conversation"), checked: app.prefs.threaded, action: () => { app.set("threaded", !app.prefs.threaded); mail.load(); } }, { label: tr("Panneau de la personne"), checked: app.prefs.person, action: () => app.set("person", !app.prefs.person) }, { sep: true },
      { ...it("sidebar", tr("Barre latérale")), checked: app.prefs.sidebar } as MenuItem, { label: tr("Barre d'outils"), checked: app.prefs.toolbar && !theme.modern, disabled: theme.modern, action: () => app.set("toolbar", !app.prefs.toolbar) }, { label: tr("Barre d'état"), checked: app.prefs.statusbar, action: () => app.set("statusbar", !app.prefs.statusbar) }, { sep: true },
      { label: tr("Style moderne"), checked: theme.modern, action: switchForm },
      ...UI_THEMES.filter((t) => t.modern === theme.modern).map((t) => ({ label: tr("Thème : {name}", { name: t.label }), checked: app.prefs.uiTheme === t.id, action: () => app.set("uiTheme", t.id) })), { sep: true },
      it("fullscreen", tr("Plein écran"), "view"),
    ] },
    { label: tr("Outils"), items: () => [
      { label: tr("Règles…"), icon: "rule", action: () => (app.settings = "rules") }, { label: tr("Actions rapides…"), icon: "bolt", action: () => (app.settings = "quick") }, { label: tr("Signatures…"), icon: "sign", action: () => (app.settings = "signatures") }, { label: tr("Modèles et textes rapides…"), icon: "draft", action: () => (app.settings = "texts") }, { label: tr("Chiffrement et certificats…"), icon: "key", action: () => (app.settings = "security") }, { sep: true },
      { label: tr("Comptes…"), icon: "mail", action: () => (app.settings = "accounts") }, it("settings", tr("Paramètres…"), "settings"),
    ] },
    { label: tr("Aide"), items: () => [
      { label: tr("Raccourcis clavier…"), icon: "keyboard", action: () => (app.settings = "keys") }, { label: tr("Page du projet"), icon: "browser", action: () => app.openLink("https://github.com/Kaguyu-M/orbimail") }, { label: tr("Rechercher les mises à jour…"), icon: "download", action: () => void app.checkUpdate() }, { sep: true }, { label: tr("À propos d'Orbimail"), icon: "info", action: () => (app.about = true) },
    ] },
  ]);
  function below(e: MouseEvent, items: MenuItem[]) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    app.ctx = { x: r.left, y: r.bottom + 2, items };
  }
  const profileName = (id: string) => (id === "pro" ? tr("Pro") : id === "perso" ? tr("Perso") : id);
  const tb = (a: ActionId, label: string, icon: string, disabled = false): ToolButton => ({ id: a, label, icon, disabled, title: `${label}${sc(a) ? ` (${sc(a)})` : ""}`, action: () => run(a) });
  // "Moderne" has no toolbar: the menu bar comes on demand, the rest is in the rail, the list and the message
  let menuShown = $state(false);
  const left: ToolButton[] = $derived([
    tb("compose", tr("Écrire"), "compose"), tb("sync", tr("Relever"), "refresh"), { sep: true },
    tb("reply", tr("Répondre"), "reply", one === null), tb("replyAll", tr("À tous"), "reply_all", one === null), tb("forward", tr("Transférer"), "forward_mail", one === null), { sep: true },
    tb("archive", tr("Archiver"), "archive", none), tb("delete", tr("Supprimer"), "trash", none), tb("junk", tr("Indésirable"), "junk", none), tb("snooze", tr("Reporter"), "clock", none), tb("tag", tr("Étiqueter"), "tag", none), tb("move", tr("Déplacer"), "folder", none),
    ...(app.lib.quickaction.length ? [{ id: "quick", label: tr("Actions"), icon: "bolt", disabled: none, action: (e: MouseEvent) => below(e, app.lib.quickaction.map((q, i) => ({ label: q.name, icon: "bolt", shortcut: i < 9 ? `Ctrl+${i + 1}` : "", action: () => void mail.quick(q, ids) }))) } as ToolButton] : []),
    { sep: true }, tb("newEvent", tr("Événement"), "calendar"), tb("newTask", tr("Tâche"), "task"),
  ]);
  const profileTool: ToolButton[] = $derived([
    ...(app.profiles.length > 1 ? [{ id: "profile", label: app.prefs.profile ? profileName(app.prefs.profile) : tr("Tout"), icon: app.prefs.profile === "perso" ? "home" : "briefcase", active: !!app.prefs.profile, title: tr("Profil affiché"), action: (e: MouseEvent) => below(e, [{ label: tr("Tous les profils"), checked: !app.prefs.profile, action: () => app.set("profile", "") }, ...app.profiles.map((p) => ({ label: profileName(p), checked: app.prefs.profile === p, action: () => app.set("profile", p) }))]) } as ToolButton] : []),
  ]);
  const rail: ToolButton[] = $derived([
    ...profileTool, tb("sync", tr("Envoyer et recevoir"), "refresh"), tb("palette", tr("Palette de commandes"), "bolt"), tb("settings", tr("Paramètres"), "settings"),
    { id: "menu", label: tr("Menu"), icon: "menu", active: menuShown, action: () => void (menuShown = !menuShown) },
  ]);
  const right: ToolButton[] = $derived([
    ...profileTool, tb("palette", tr("Chercher"), "search"), tb("settings", tr("Paramètres"), "settings"), { id: "quit", label: tr("Quitter"), icon: "exit", action: () => void api.quit() },
  ]);

  // ---- sizes
  function resize(e: PointerEvent, k: "sidebarWidth" | "listWidth" | "listHeight") {
    e.preventDefault();
    const y = k === "listHeight";
    const from = y ? e.clientY : e.clientX;
    const was = app.prefs[k];
    const [lo, hi] = k === "sidebarWidth" ? [160, 480] : k === "listWidth" ? [260, 900] : [120, 700];
    document.body.classList.add("dragging");
    const move = (m: PointerEvent) => (app.prefs[k] = Math.max(lo, Math.min(hi, was + (y ? m.clientY : m.clientX) - from)));
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      document.body.classList.remove("dragging");
      app.savePrefs();
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }
  function tabMenu(e: MouseEvent, k: string) {
    e.preventDefault();
    const others = app.tabs.filter((t) => t.key !== k && !["home", "mail"].includes(t.kind));
    app.ctx = { x: e.clientX, y: e.clientY, items: [
      { label: tr("Fermer"), icon: "close", disabled: ["home", "mail"].includes(k), action: () => app.close(k) },
      { label: tr("Fermer les autres onglets"), disabled: !others.length, action: async () => { for (const t of others) await app.close(t.key); } },
    ] };
  }
  const trouble = $derived(app.accounts.filter((a) => ["error", "auth"].includes(app.status[a.id]?.state)));
  const working = $derived(Object.values(app.status).some((s) => s.state === "sync" || s.state === "connect"));
  const lastSync = $derived(Math.max(0, ...Object.values(app.status).map((s) => s.at || 0)));
</script>

<svelte:window onkeydown={key} oncontextmenu={(e) => !(e.target as HTMLElement).closest("input,textarea") && e.preventDefault()} />

{#if locked}<Locked reason={locked} />{/if}
<div class="app" class:gone={!!locked}>
  {#if theme.modern ? menuShown : app.prefs.menubar}<MenuBar {menus} />{/if}
  {#if app.prefs.toolbar && !theme.modern}<Toolbar {left} {right} />{/if}
  <div class="work">
    <Sidebar tools={rail} />
    {#if app.prefs.sidebar}<div class="split" role="separator" onpointerdown={(e) => resize(e, "sidebarWidth")}></div>{/if}
    <main>
      {#if !theme.modern || app.tabs.some((t) => ["message", "compose", "chat"].includes(t.kind))}<div class="tabbar" role="tablist">
        {#each app.tabs as t (t.key)}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div class="tab" class:home={t.kind === "home"} class:on={t.key === app.activeKey} role="tab" tabindex="-1" aria-selected={t.key === app.activeKey} title={t.title} onpointerdown={(e) => e.button === 0 && !(e.target as HTMLElement).closest(".x") && app.activate(t.key)} onauxclick={(e) => e.button === 1 && app.close(t.key)} oncontextmenu={(e) => tabMenu(e, t.key)}>
            <Icon name={t.icon} size={15} />{#if t.kind !== "home"}<span class="tn">{t.title}</span>{/if}
            {#if t.kind === "mail" && app.unread}<b class="n">{app.unread}</b>{/if}
            {#if !["home", "mail"].includes(t.kind)}<button class="x" aria-label={tr("Fermer")} onclick={() => app.close(t.key)}><Icon name="close" size={10} /></button>{:else}<span class="pad"></span>{/if}
          </div>
        {/each}
        <button class="tab plus" title={tr("Nouveau message")} aria-label={tr("Nouveau message")} onclick={() => app.compose()}><Icon name="plus" size={13} /></button>
      </div>{/if}
      <div class="views">
        {#if failed}<p class="fail">{failed}</p>
        {:else if app.ready}
          {#each app.tabs as t (t.key)}
            <div class="view" class:hide={t.key !== app.activeKey}>
              {#if t.kind === "mail"}
                <div class="mail {app.prefs.layout}">
                  <div class="ls" style:width={app.prefs.layout === "right" ? `${app.prefs.listWidth}px` : undefined} style:height={app.prefs.layout === "bottom" ? `${app.prefs.listHeight}px` : undefined}><MsgList bind:this={list} wide={app.prefs.layout !== "right"} /></div>
                  {#if app.prefs.layout !== "none"}
                    <div class={app.prefs.layout === "right" ? "split" : "hsplit"} role="separator" onpointerdown={(e) => resize(e, app.prefs.layout === "right" ? "listWidth" : "listHeight")}></div>
                    <div class="rd">
                      {#if mail.sel.length > 1}
                        <div class="many"><Icon name="stack" size={48} /><p>{tr("{n} messages sélectionnés", { n: mail.sel.length })}</p>
                          <div class="bt"><button onclick={() => run("read")}>{tr("Lu / non lu")}</button><button onclick={() => run("archive")}>{tr("Archiver")}</button><button onclick={() => run("tag")}>{tr("Étiqueter…")}</button><button onclick={() => run("move")}>{tr("Déplacer vers…")}</button><button onclick={() => run("delete")}>{tr("Supprimer")}</button></div>
                          <div class="muted sm">{mail.flat.filter((r) => mail.sel.includes(r.id)).slice(0, 6).map((r) => `${showAddr(r.from)} — ${r.subject}`).join("\n")}</div></div>
                      {:else if mail.cur !== null}<Reader id={mail.cur} visible={t.key === app.activeKey && !app.modal} />
                      {:else}<div class="many"><Logo size={110} /><p class="muted">{tr("Choisissez un message.")}</p></div>{/if}
                    </div>
                  {/if}
                </div>
              {:else if t.kind === "message"}<Reader id={t.msg!} visible={t.key === app.activeKey} tab />
              {:else if t.kind === "compose"}<Compose tab={t} visible={t.key === app.activeKey} />
              {:else if t.kind === "chat"}<BrowserView tab={t} visible={t.key === app.activeKey} />
              {:else if t.key === app.activeKey}
                {#if t.kind === "home"}<HomeTab />{:else if t.kind === "calendar"}<CalendarView />{:else if t.kind === "contacts"}<ContactsView />{:else if t.kind === "tasks"}<TasksView />{:else if t.kind === "notes"}<NotesView />{:else if t.kind === "files"}<FilesView />{:else if t.kind === "outbox"}<OutboxView />{/if}
              {/if}
            </div>
          {/each}
        {/if}
      </div>
    </main>
  </div>
  {#if app.prefs.statusbar && (!theme.modern || trouble.length || app.waiting)}
    <footer>
      <button onclick={() => app.sync()} title={tr("Envoyer et recevoir")}>{working ? tr("Synchronisation…") : lastSync ? tr("À jour ({time})", { time: hm(lastSync) }) : tr("Prêt")}</button>
      {#each trouble as a (a.id)}<button class="bad" title={app.status[a.id].text} onclick={() => (app.accountDlg = $state.snapshot(a))}><Icon name="warning" size={13} /> {a.label} : {app.status[a.id].state === "auth" ? tr("mot de passe refusé") : tr("hors ligne")}</button>{/each}
      <span class="grow"></span>
      {#if app.waiting}<button onclick={() => app.open("outbox")}><Icon name="outbox" size={13} /> {tr("{n} en attente d'envoi", { n: app.waiting })}</button>{/if}
      <span>{tr("{n} non lu(s)", { n: app.unread })}</span>
      <span class="muted">Orbimail {app.version}</span>
    </footer>
  {/if}
</div>

{#if app.settings !== null}<SettingsDialog />{/if}
{#if app.accountDlg}{#key app.accountDlg}<AccountDialog />{/key}{/if}
{#if app.eventDlg}{#key app.eventDlg}<EventDialog />{/key}{/if}
{#if app.contactDlg}{#key app.contactDlg}<ContactDialog />{/key}{/if}
{#if app.palette}<Palette {run} />{/if}
{#if app.migrate}<MigrateDialog />{/if}
{#if app.update}<UpdateDialog info={app.update} />{/if}
{#if app.about}
  <Modal title={tr("À propos d'Orbimail")} onclose={() => (app.about = false)} width="420px">
    <div class="about"><Logo size={84} /><h2>Orbimail {app.version}</h2><p>{tr("Courrier, agenda, contacts et messageries dans une seule fenêtre.")}</p><p class="muted">{tr("Logiciel libre, licence MIT.")}</p></div>
    {#snippet actions()}<button onclick={() => ((app.about = false), app.checkUpdate())}>{tr("Rechercher les mises à jour…")}</button><button class="primary" onclick={() => (app.about = false)}>{tr("Fermer")}</button>{/snippet}
  </Modal>
{/if}
<Prompts />
<ContextMenu />

<style>
  .app { display: flex; flex-direction: column; height: 100vh; user-select: none; }
  .work { flex: 1; display: flex; min-height: 0; }
  main { flex: 1; display: flex; flex-direction: column; min-width: 0; }
  .split { width: 4px; flex: 0 0 auto; cursor: col-resize; background: var(--chrome); border: 1px solid var(--chrome-border); border-width: 0 1px; }
  .hsplit { height: 4px; flex: 0 0 auto; cursor: row-resize; background: var(--chrome); border: 1px solid var(--chrome-border); border-width: 1px 0; }
  .tabbar { display: flex; align-items: flex-end; gap: 2px; background: var(--chrome); border-bottom: 1px solid var(--chrome-border); overflow: auto hidden; height: 32px; padding: 4px 4px 0; flex: 0 0 auto; box-sizing: border-box; }
  .tabbar::-webkit-scrollbar { height: 0; }
  .tab { display: flex; align-items: center; gap: 5px; height: 27px; padding: 0 4px 0 10px; border: 1px solid transparent; border-bottom: none; border-radius: 6px 6px 0 0; background: none; cursor: default; white-space: nowrap; box-sizing: border-box; flex: 0 0 auto; }
  .tab:hover { background: var(--hover); }
  .tab.on { background: var(--panel); border-color: var(--chrome-border); margin-bottom: -1px; height: 28px; box-shadow: inset 0 -2px 0 var(--accent); }
  .tab.plus { padding: 0 8px; }
  .tn { max-width: 190px; overflow: hidden; text-overflow: ellipsis; }
  .n { font-size: 11px; color: var(--accent); }
  .pad { width: 4px; }
  .x { border: none; background: none; padding: 3px; border-radius: 2px; color: var(--muted); }
  .x:hover:not(:disabled) { background: var(--danger); color: #fff; }
  .views { position: relative; flex: 1; min-height: 0; background: var(--panel); }
  .view { position: absolute; inset: 0; }
  .mail { display: flex; height: 100%; }
  .mail.bottom { flex-direction: column; }
  .ls { flex: 0 0 auto; min-width: 0; min-height: 0; }
  .none .ls { flex: 1; }
  .rd { flex: 1; min-width: 0; min-height: 0; }
  .many { height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; }
  .bt { display: flex; gap: 6px; flex-wrap: wrap; justify-content: center; }
  .sm { white-space: pre-wrap; font-size: 12px; text-align: center; margin-top: 10px; }
  .gone { display: none; }
  .fail { padding: 30px; color: var(--danger); user-select: text; }
  footer { display: flex; align-items: center; gap: 12px; height: 22px; padding: 0 10px; background: var(--chrome); border-top: 1px solid var(--chrome-border); font-size: 12px; flex: 0 0 auto; }
  footer button { border: none; background: none; padding: 0 4px; font-size: 12px; border-radius: 0; }
  footer .bad { color: var(--danger); }
  .grow { flex: 1; }
  .about { text-align: center; }
  h2 { font-weight: 400; margin: 6px 0; }
</style>
