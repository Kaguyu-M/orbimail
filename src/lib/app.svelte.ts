// State shared by the whole window: accounts, folders, tabs, dialogs, preferences.
import { listen } from "@tauri-apps/api/event";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, emptyDraft, emptyEvent, errKind, errText, type Account, type Cal, type CalEvent, type Contact, type Draft, type Folder, type Lib, type Status, type Tag, type Update } from "./api";
import { i18n, resolveLang, tr } from "./i18n.svelte";
import type { MenuItem } from "./MenuBar.svelte";
import { loadPrefs, type Prefs } from "./prefs";
import { unix } from "./when";

export type TabKind = "home" | "mail" | "calendar" | "contacts" | "tasks" | "notes" | "files" | "outbox" | "message" | "compose" | "chat";
export interface Tab {
  key: string;
  kind: TabKind;
  title: string;
  icon: string;
  /** message shown */
  msg?: number;
  draft?: Draft;
  url?: string;
  dirty?: boolean;
}
export type Side = "mail" | "calendar" | "contacts" | "tools";

interface Toast {
  id: number;
  text: string;
  error?: boolean;
  action?: { label: string; run: () => void };
  /** end of the countdown (ms), for "undo" */
  until?: number;
}
interface FieldAsk {
  title: string;
  label: string;
  value: string;
  kind?: "text" | "password" | "area" | "color";
  resolve: (v: string | null) => void;
}

const FIXED: Tab[] = [
  { key: "home", kind: "home", get title() { return tr("Accueil"); }, icon: "home" },
  { key: "mail", kind: "mail", get title() { return tr("Courrier"); }, icon: "mail" },
];
const SINGLE: Partial<Record<TabKind, { icon: string; title: () => string }>> = {
  calendar: { icon: "calendar", title: () => tr("Agenda") },
  contacts: { icon: "contacts", title: () => tr("Contacts") },
  tasks: { icon: "task", title: () => tr("Tâches") },
  notes: { icon: "note", title: () => tr("Notes") },
  files: { icon: "attach", title: () => tr("Pièces jointes") },
  outbox: { icon: "outbox", title: () => tr("Boîte d'envoi") },
};

class App {
  ready = $state(false);
  prefs: Prefs = $state(loadPrefs(null));
  version = $state("");
  dir = $state("");
  oauth: string[] = $state([]);
  accounts: Account[] = $state([]);
  folders: Folder[] = $state([]);
  tags: Tag[] = $state([]);
  cals: Cal[] = $state([]);
  lib: Lib = $state({ signature: [], template: [], quicktext: [], rule: [], quickaction: [], smart: [], chat: [], note: [] });
  status: Record<string, Status> = $state({});
  waiting = $state(0);

  tabs: Tab[] = $state([...FIXED]);
  activeKey = $state("mail");
  side: Side = $state("mail");
  active = $derived(this.tabs.find((t) => t.key === this.activeKey) ?? this.tabs[0]);

  // changed each time the data of the backend moved: views reload on it
  mailTick = $state(0);
  calTick = $state(0);
  outTick = $state(0);

  ctx: { x: number; y: number; items: MenuItem[] } | null = $state(null);
  menuOpen = $state(false);
  toasts: Toast[] = $state([]);
  ask: FieldAsk | null = $state(null);
  confirmAsk: { text: string; ok: string; resolve: (v: boolean) => void } | null = $state(null);
  info: { title: string; text: string; mono?: boolean } | null = $state(null);
  pick: { title: string; items: { label: string; icon?: string; color?: string; hint?: string; run: () => void }[]; free?: (text: string) => { label: string; run: () => void } | null } | null = $state(null);
  accountDlg: Partial<Account> | null = $state(null);
  settings: string | null = $state(null);
  eventDlg: { event: CalEvent; at: number } | null = $state(null);
  contactDlg: Contact | null = $state(null);
  choice: { text: string; options: string[]; resolve: (n: number | null) => void } | null = $state(null);
  palette = $state(false);
  about = $state(false);
  /** new version offered */
  update: Update | null = $state(null);
  /** import from Thunderbird or Outlook; path: file already chosen */
  migrate: { path?: string } | null = $state(null);
  reminders: { id: number; title: string; start: number; location: string }[] = $state([]);

  /** something covers the window: native webviews (chats) must step aside */
  overlay = $derived(
    !!(this.ctx || this.menuOpen || this.ask || this.confirmAsk || this.info || this.pick || this.accountDlg || this.settings !== null || this.eventDlg || this.contactDlg || this.palette || this.about || this.update || this.migrate || this.reminders.length || this.toasts.length || this.choice),
  );
  /** a dialog has the keyboard */
  modal = $derived(
    !!(this.ask || this.confirmAsk || this.info || this.pick || this.accountDlg || this.settings !== null || this.eventDlg || this.contactDlg || this.palette || this.about || this.update || this.migrate || this.choice),
  );

  async addFeed() {
    const u = await this.askText(tr("S'abonner à un flux"), tr("Adresse du site ou du flux (RSS, Atom)"), "https://");
    if (u?.trim() && (await this.run(() => api.feedAdd(u.trim()))) !== undefined) this.accounts = (await api.boot()).accounts;
  }

  // ---- start

  async boot() {
    const b = await api.boot();
    this.prefs = loadPrefs(b.prefs);
    i18n.lang = resolveLang(this.prefs.lang);
    this.version = b.version;
    this.dir = b.dir;
    this.oauth = b.oauth;
    this.accounts = b.accounts;
    for (const s of b.statuses) this.status[s.account] = s;
    await api.setLang(i18n.lang);
    await Promise.all([this.loadFolders(), this.loadTags(), this.loadLib(), this.loadCals(), this.loadOutbox()]);
    if (!this.mailAccounts.length) this.activeKey = "home";
    this.ready = true;
    this.listen();
    // messages that were being written when the program stopped
    for (const d of await api.draftsKept().catch(() => [])) this.compose(d, false);
    this.openArgs(b.args);
    const look = () => this.prefs.updateCheck && this.checkUpdate(false);
    setTimeout(look, 10_000);
    setInterval(look, 24 * 3600_000);
  }

  /** Looks for a new version; `asked`: by the user, who gets an answer in every case. */
  async checkUpdate(asked = true) {
    let u: Update;
    try {
      u = await api.updateCheck();
    } catch (e) {
      if (asked) this.toast(tr("Vérification impossible : {msg}", { msg: errText(e) }), true);
      return;
    }
    if (!u.newer) {
      if (asked) this.toast(tr("Orbimail est à jour ({v}).", { v: this.version }));
    } else if (asked) this.update = u;
    else if (u.latest !== this.prefs.updateSkip) this.toast(tr("Orbimail {v} est disponible.", { v: u.latest }), false, { label: tr("Mettre à jour…"), run: () => (this.update = u) }, 30_000);
  }

  private listen() {
    let t: ReturnType<typeof setTimeout> | undefined;
    listen("mail-changed", () => {
      clearTimeout(t);
      t = setTimeout(() => {
        this.mailTick++;
        this.loadFolders();
        this.loadTags();
      }, 120);
    });
    listen("cal-changed", () => {
      this.calTick++;
      this.loadCals();
    });
    listen("outbox-changed", () => {
      this.outTick++;
      this.loadOutbox();
    });
    listen<Status>("sync-status", (e) => (this.status[e.payload.account] = e.payload));
    listen<{ error: boolean; text: string }>("toast", (e) => this.toast(e.payload.text, e.payload.error));
    listen<{ id: number; title: string; start: number; location: string }>("reminder", (e) => {
      if (!this.reminders.some((r) => r.id === e.payload.id && r.start === e.payload.start)) this.reminders.push(e.payload);
    });
    listen<{ id: number; subject: string; to: string }>("watch-due", (e) =>
      this.toast(tr("Toujours pas de réponse de {to} : « {subject} »", e.payload), false, {
        label: tr("Relancer"),
        run: () => this.reply(e.payload.id, "reply"),
      }),
    );
    listen<string>("tray", (e) => {
      if (e.payload === "compose") this.compose();
      if (e.payload === "sync") this.sync();
    });
    listen<string[]>("open-args", (e) => this.openArgs(e.payload));
  }

  /** "mailto:…", .eml / .ics / .vcf files, --compose */
  async openArgs(args: string[]) {
    for (const a of args) {
      if (/^mailto:/i.test(a)) this.mailto(a);
      else if (a === "--compose") this.compose();
      else if (/\.(eml|mbox|ics|vcf|csv)$/i.test(a)) await this.importPaths([a]);
    }
  }

  // ---- data

  mailAccounts = $derived(this.accounts.filter((a) => a.kind === "imap" || a.kind === "pop3"));
  /** accounts of the current profile */
  shown = $derived(this.accounts.filter((a) => a.enabled && (!this.prefs.profile || a.profile === this.prefs.profile)));
  profiles = $derived([...new Set(this.accounts.map((a) => a.profile).filter(Boolean))].sort());
  account = (id: string) => this.accounts.find((a) => a.id === id);
  folder = (id: number | undefined) => this.folders.find((f) => f.id === id);
  unread = $derived(this.folders.filter((f) => f.role === "inbox" && this.shown.some((a) => a.id === f.account_id)).reduce((n, f) => n + f.unread, 0));

  loadFolders = async () => {
    const l = await api.folders();
    // an import creates the local account
    if (l.some((f) => !this.accounts.some((a) => a.id === f.account_id))) this.accounts = (await api.boot()).accounts;
    this.folders = l;
  };
  loadTags = async () => void (this.tags = await api.tags());
  loadLib = async () => void (this.lib = await api.lib());
  loadCals = async () => void (this.cals = await api.cals());
  loadOutbox = async () => void (this.waiting = (await api.outbox()).length);

  private timer: ReturnType<typeof setTimeout> | undefined;
  savePrefs = () => {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.run(() => api.prefsSave($state.snapshot(this.prefs))), 150);
  };
  set<K extends keyof Prefs>(k: K, v: Prefs[K]) {
    this.prefs[k] = v;
    this.savePrefs();
  }

  sync = (account: string | null = null) => this.run(() => api.sync(account));

  // ---- dialogs

  private n = 0;
  toast(text: string, error = false, action?: Toast["action"], ms = error ? 9000 : action ? 12000 : 4000) {
    const id = ++this.n;
    this.toasts.push({ id, text, error, action, until: action && ms > 5000 ? Date.now() + ms : undefined });
    if (this.toasts.length > 4) this.toasts.shift();
    setTimeout(() => this.closeToast(id), ms);
    return id;
  }
  closeToast = (id: number) => void (this.toasts = this.toasts.filter((t) => t.id !== id));

  /** Runs an action and shows its error, if any. */
  async run<T>(f: () => Promise<T>): Promise<T | undefined> {
    try {
      return await f();
    } catch (e) {
      console.error(e);
      this.toast(errText(e), true);
      return undefined;
    }
  }
  confirm = (text: string, ok = tr("Supprimer")) => new Promise<boolean>((resolve) => (this.confirmAsk = { text, ok, resolve }));
  askText = (title: string, label: string, value = "", kind: FieldAsk["kind"] = "text") =>
    new Promise<string | null>((resolve) => (this.ask = { title, label, value, kind, resolve }));

  openLink(url: string) {
    if (/^mailto:/i.test(url)) return this.mailto(url);
    if (/^(https?|tel):/i.test(url)) this.run(() => openUrl(url));
  }

  // ---- tabs

  open(kind: TabKind) {
    if (!this.tabs.some((t) => t.key === kind)) {
      const s = SINGLE[kind];
      if (!s) return;
      this.tabs.push({ key: kind, kind, icon: s.icon, get title() { return s.title(); } });
    }
    this.activate(kind);
  }
  activate(key: string) {
    this.activeKey = key;
    const k = this.active.kind;
    if (k === "mail") this.side = "mail";
    if (k === "calendar") this.side = "calendar";
    if (k === "contacts") this.side = "contacts";
  }
  cycle(step: number) {
    const i = this.tabs.findIndex((t) => t.key === this.activeKey);
    this.activate(this.tabs[(i + step + this.tabs.length) % this.tabs.length].key);
  }
  openMessage(id: number, title: string) {
    const key = `msg-${id}`;
    if (!this.tabs.some((t) => t.key === key)) this.tabs.push({ key, kind: "message", title: title || tr("(sans objet)"), icon: "mail_open", msg: id });
    this.activate(key);
  }
  openChat(id: string) {
    const c = this.lib.chat.find((x) => x.id === id);
    if (!c) return;
    const key = `chat-${id}`;
    if (!this.tabs.some((t) => t.key === key)) this.tabs.push({ key, kind: "chat", title: c.name, icon: "chat", url: c.url });
    this.activate(key);
  }
  /** Removes a tab, without question. */
  drop(key: string) {
    const i = this.tabs.findIndex((t) => t.key === key);
    if (i < FIXED.length) return;
    const t = this.tabs[i];
    this.tabs.splice(i, 1);
    if (t.kind === "chat") api.browserClose(`browser-${key}`).catch(() => {});
    if (this.activeKey === key) this.activate((this.tabs[i] ?? this.tabs[i - 1]).key);
  }
  async close(key: string) {
    const t = this.tabs.find((x) => x.key === key);
    if (!t) return;
    if (t.kind === "compose" && t.draft) {
      if (t.dirty) {
        this.activate(key);
        const save = await this.choose(tr("Que faire de ce message ?"), [tr("Enregistrer le brouillon"), tr("Supprimer le brouillon")]);
        if (save === null) return;
        if ((await this.run(async () => (await api.draftClose($state.snapshot(t.draft!) as Draft, save === 0), true))) === undefined) return;
      } else await this.run(() => api.draftClose($state.snapshot(t.draft!) as Draft, !!t.draft!.server_draft));
    }
    this.drop(key);
  }
  choose = (text: string, options: string[]) => new Promise<number | null>((resolve) => (this.choice = { text, options, resolve }));

  // ---- writing

  defaultAccount(): Account | undefined {
    const f = this.folder(this.currentFolder);
    const a = f && this.account(f.account_id);
    if (a && a.smtp_host) return a;
    return this.shown.find((x) => x.smtp_host) ?? this.accounts.find((x) => x.smtp_host);
  }
  currentFolder: number | undefined = $state(undefined);

  compose(d?: Partial<Draft>, signed = true) {
    const a = this.account(d?.account_id ?? "") ?? this.defaultAccount();
    if (!a) {
      this.toast(tr("Ajoutez d'abord un compte de messagerie."), true, { label: tr("Ajouter un compte"), run: () => (this.accountDlg = {}) });
      return;
    }
    const draft: Draft = { ...emptyDraft(a.id), plain: this.prefs.plain, ...d };
    if (!draft.account_id) draft.account_id = a.id;
    if (signed) draft.html = this.sign(draft.html || "<p><br></p>", a, !!draft.reply_id);
    const key = `new-${draft.id}`;
    if (!this.tabs.some((t) => t.key === key)) this.tabs.push({ key, kind: "compose", title: draft.subject || tr("Nouveau message"), icon: "compose", draft });
    this.activate(key);
  }
  /** Puts the signature of the account between what will be typed and the quoted message. */
  sign(html: string, a: Account, reply: boolean): string {
    const id = reply ? (this.prefs.signReply ? a.signature_reply || a.signature : "") : a.signature;
    const s = this.lib.signature.find((x) => x.id === id);
    if (!s) return html;
    const block = `<div class="orbi-sign">${s.html}</div>`;
    const i = html.search(/<(div class="orbi-quote"|blockquote)/);
    return i < 0 ? html + block : html.slice(0, i) + block + html.slice(i);
  }
  async reply(id: number, mode: string, html = "") {
    const d = await this.run(() => api.draftFrom(id, mode));
    if (!d) return;
    if (html) d.html = html + d.html;
    this.compose(d, mode !== "edit");
  }
  mailto(url: string) {
    try {
      const u = new URL(url);
      const p = u.searchParams;
      const list = (s: string | null) => (s ?? "").split(",").map((x) => x.trim()).filter(Boolean);
      const body = (p.get("body") ?? "").replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/\r?\n/g, "<br>");
      this.compose({
        to: [...list(decodeURIComponent(u.pathname)), ...list(p.get("to"))], cc: list(p.get("cc")), bcc: list(p.get("bcc")),
        subject: p.get("subject") ?? "", html: body ? `<p>${body}</p>` : "",
      });
    } catch {
      // not a usable address
    }
  }

  // ---- calendar and contacts

  eventCals = $derived(this.cals.filter((c) => (c.kind === "caldav" || c.kind === "local") && !c.readonly));
  books = $derived(this.cals.filter((c) => c.kind === "carddav" || c.kind === "localbook"));
  newEvent(start?: Date, minutes = 60, over: Partial<CalEvent> = {}) {
    const c = this.eventCals.find((x) => x.visible) ?? this.eventCals[0];
    if (!c) return this.toast(tr("Aucun agenda modifiable."), true);
    const s = start ?? new Date(Math.ceil(Date.now() / 1800000) * 1800000);
    this.eventDlg = {
      at: 0,
      event: { ...emptyEvent(c.id), start: unix(s), end: unix(s) + minutes * 60, reminders: this.prefs.reminder >= 0 ? [this.prefs.reminder] : [], ...over },
    };
  }
  newTask(title = "", over: Partial<CalEvent> = {}) {
    const c = this.eventCals.find((x) => x.comps.includes("VTODO")) ?? this.eventCals[0];
    if (!c) return this.toast(tr("Aucun agenda modifiable."), true);
    this.eventDlg = { at: 0, event: { ...emptyEvent(c.id), todo: true, title, ...over } };
  }

  // ---- files

  async importPaths(paths: string[], folder: number | null = null, cal: number | null = null) {
    const pst = paths.find((p) => /\.pst$/i.test(p));
    if (pst) this.migrate = { path: pst };
    paths = paths.filter((p) => !/\.pst$/i.test(p));
    if (!paths.length) return;
    const n = await this.run(() => api.importFiles(paths, folder, cal));
    if (n !== undefined) this.toast(tr("{n} élément(s) importé(s).", { n }));
  }
  async importDialog(folder: number | null = null, cal: number | null = null) {
    const p = await openDialog({ multiple: true, filters: [{ name: tr("Courrier, agendas, contacts"), extensions: ["eml", "mbox", "mbx", "ics", "vcf", "csv", "pst"] }] });
    if (p) await this.importPaths(Array.isArray(p) ? p : [p], folder, cal);
  }
  async exportDialog(what: "folder" | "cal", id: number, name: string, ext: string) {
    const path = await saveDialog({ defaultPath: `${name.replace(/[\\/:*?"<>|]/g, "_")}.${ext}` });
    if (!path) return;
    const n = await this.run(() => api.exportFile(what, id, path));
    if (n !== undefined) this.toast(tr("{n} élément(s) exporté(s).", { n }));
  }
  async backupDialog() {
    const path = await saveDialog({ defaultPath: `orbimail-${new Date().toISOString().slice(0, 10)}.zip`, filters: [{ name: "Zip", extensions: ["zip"] }] });
    if (path && (await this.run(async () => (await api.backup(path), true)))) this.toast(tr("Sauvegarde terminée."));
  }
  async restoreDialog() {
    const path = await openDialog({ filters: [{ name: "Zip", extensions: ["zip"] }] });
    if (typeof path !== "string") return;
    if (!(await this.confirm(tr("Remplacer toutes les données d'Orbimail par cette sauvegarde ? Elle sera appliquée au prochain démarrage."), tr("Restaurer")))) return;
    let key: string | null = null;
    for (;;) {
      try {
        await api.restore(path, key);
        break;
      } catch (e) {
        // encrypted on another computer, or with a former key
        if (errKind(e) !== "auth" && key === null) return this.toast(errText(e), true);
        if (key !== null) this.toast(errText(e), true);
        key = await this.askText(tr("Sauvegarde chiffrée"), tr("Clé de secours"), "", "password");
        if (!key?.trim()) return;
      }
    }
    this.toast(tr("Sauvegarde prête : redémarrez Orbimail pour l'appliquer."), false, { label: tr("Quitter"), run: () => api.quit() });
  }
}

export const app = new App();
