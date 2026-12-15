// The message list: what it shows, what is selected, and the actions on messages.
import { save as saveDialog, open as openDialog } from "@tauri-apps/plugin-dialog";
import { api, errText, type Action, type ListQuery, type MsgRow, type QuickAction } from "./api";
import { app } from "./app.svelte";
import { tr } from "./i18n.svelte";
import type { MenuItem } from "./MenuBar.svelte";
import { findDate, later, soon, unix } from "./when";

const PAGE = 200;
export interface Place {
  /** one of: a folder, a view (all accounts), a tag, a saved search */
  folder?: number;
  view?: string;
  tag?: number;
  account?: string;
  smart?: string;
  title: string;
  icon: string;
}
export const VIEWS: { id: string; icon: string; label: string }[] = [
  { id: "inbox", icon: "inbox", get label() { return tr("Réception"); } },
  { id: "unread", icon: "mail", get label() { return tr("Non lus"); } },
  { id: "flagged", icon: "star", get label() { return tr("Suivis"); } },
  { id: "snoozed", icon: "clock", get label() { return tr("Reportés"); } },
  { id: "watching", icon: "eye", get label() { return tr("En attente de réponse"); } },
  { id: "pinned", icon: "pin", get label() { return tr("Épinglés"); } },
  { id: "notes", icon: "note", get label() { return tr("Avec une note"); } },
  { id: "newsletters", icon: "news", get label() { return tr("Lettres d'information"); } },
  { id: "drafts", icon: "draft", get label() { return tr("Brouillons"); } },
  { id: "sent", icon: "send", get label() { return tr("Envoyés"); } },
  { id: "archive", icon: "archive", get label() { return tr("Archives"); } },
  { id: "junk", icon: "junk", get label() { return tr("Indésirables"); } },
  { id: "trash", icon: "trash", get label() { return tr("Corbeille"); } },
  { id: "all", icon: "stack", get label() { return tr("Tout le courrier"); } },
];

class Mail {
  place: Place = $state({ view: "inbox", get title() { return tr("Réception"); }, icon: "inbox" });
  search = $state("");
  unreadOnly = $state(false);
  rows: MsgRow[] = $state([]);
  total = $state(0);
  loading = $state(false);
  error = $state("");
  /** conversations unfolded in the list → their messages */
  unfolded: Record<number, MsgRow[]> = $state({});
  sel: number[] = $state([]);
  cur: number | null = $state(null);
  /** asks the list to show the current row */
  reveal = $state(0);

  /** every row on screen, conversations unfolded included */
  flat = $derived(this.rows.flatMap((r) => (this.unfolded[r.id] ? [r, ...this.unfolded[r.id].filter((x) => x.id !== r.id)] : [r])));
  row = (id: number | null) => this.flat.find((r) => r.id === id);
  current = $derived(this.row(this.cur));
  threaded = $derived(app.prefs.threaded && !["drafts", "snoozed", "watching", "notes"].includes(this.place.view ?? ""));

  query(): ListQuery {
    const p = this.place;
    const smart = p.smart ? (app.lib.smart.find((s) => s.id === p.smart)?.search ?? "") : "";
    const search = [smart, this.search.trim()].filter(Boolean).join(" ");
    return {
      folder_id: p.folder, tag: p.tag, account_id: p.account, view: p.view ?? (p.smart ? "all" : undefined), profile: app.prefs.profile || undefined, search,
      sort: app.prefs.sort, asc: app.prefs.asc, threaded: this.threaded, unread_only: this.unreadOnly,
    };
  }

  private turn = 0;
  async load(more = false) {
    const turn = ++this.turn;
    this.loading = true;
    try {
      const n = more ? PAGE : Math.max(PAGE, Math.min(this.rows.length, 2000));
      const r = await api.list({ ...this.query(), offset: more ? this.rows.length : 0, limit: n });
      if (turn !== this.turn) return;
      this.rows = more ? [...this.rows, ...r.rows.filter((x) => !this.rows.some((y) => y.id === x.id))] : r.rows;
      this.total = r.total;
      this.error = "";
      for (const id of Object.keys(this.unfolded).map(Number)) {
        if (!this.rows.some((x) => x.id === id && x.count > 1)) delete this.unfolded[id];
        else this.unfolded[id] = await api.thread(id);
      }
      const ids = new Set(this.flat.map((x) => x.id));
      this.sel = this.sel.filter((x) => ids.has(x));
    } catch (e) {
      if (turn === this.turn) this.error = errText(e);
    } finally {
      if (turn === this.turn) this.loading = false;
    }
  }
  go(p: Place, search = "") {
    this.place = p;
    this.search = search;
    this.rows = [];
    this.sel = [];
    this.cur = null;
    this.unfolded = {};
    app.currentFolder = p.folder;
    app.activate("mail");
    if (p.folder) api.folderOpen(p.folder).catch(() => {});
    this.load();
  }
  goView(id: string) {
    const v = VIEWS.find((x) => x.id === id)!;
    this.go({ view: id, get title() { return v.label; }, icon: v.icon });
  }
  find(text: string) {
    if (this.place.view !== "all") this.go({ view: "all", get title() { return tr("Tout le courrier"); }, icon: "stack" }, text);
    else {
      this.search = text;
      app.activate("mail");
      this.load();
    }
  }
  async unfold(r: MsgRow) {
    if (this.unfolded[r.id]) delete this.unfolded[r.id];
    else this.unfolded[r.id] = await api.thread(r.id);
  }

  // ---- selection

  select(id: number, e?: { ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }) {
    if (e?.shiftKey && this.cur !== null) {
      const l = this.flat.map((r) => r.id);
      const [a, b] = [l.indexOf(this.cur), l.indexOf(id)].sort((x, y) => x - y);
      this.sel = l.slice(Math.max(0, a), b + 1);
    } else if (e && (e.ctrlKey || e.metaKey)) {
      this.sel = this.sel.includes(id) ? this.sel.filter((x) => x !== id) : [...this.sel, id];
      this.cur = id;
    } else {
      this.sel = [id];
      this.cur = id;
    }
  }
  move(step: number, extend = false) {
    const l = this.flat;
    if (!l.length) return;
    const i = l.findIndex((r) => r.id === this.cur);
    const n = l[Math.max(0, Math.min(l.length - 1, i < 0 ? 0 : i + step))];
    if (extend) this.sel = [...new Set([...this.sel, n.id])];
    else this.sel = [n.id];
    this.cur = n.id;
    this.reveal++;
  }
  /** Messages the actions apply to: a folded conversation counts whole. */
  async targets(ids = this.sel): Promise<number[]> {
    const out = new Set<number>();
    for (const id of ids) {
      out.add(id);
      const r = this.rows.find((x) => x.id === id);
      if (r && r.count > 1 && !this.unfolded[id]) {
        const own = (await api.thread(id)).filter((x) => x.folder_id === r.folder_id);
        own.forEach((x) => out.add(x.id));
      }
    }
    return [...out];
  }

  // ---- actions

  private leaves = new Set(["archive", "junk", "notjunk", "trash", "delete", "move", "snooze", "unsnooze"]);
  /** what the notice says of a move that can be taken back */
  private moved: Record<string, () => string> = {
    archive: () => tr("{n} message(s) archivé(s)."), junk: () => tr("{n} message(s) classé(s) indésirable(s)."), notjunk: () => tr("{n} message(s) remis dans la réception."),
    trash: () => tr("{n} message(s) à la corbeille."), move: () => tr("{n} message(s) déplacé(s)."),
  };
  async act(action: Action, ids: number[] = this.sel, undo?: { text: string; action: Action }) {
    if (!ids.length) return;
    const all = await this.targets(ids);
    // where each message comes from, to put it back
    const from = new Map<number, number[]>();
    if (this.moved[action.kind])
      for (const id of ids) {
        const f = this.row(id)?.folder_id ?? 0;
        const group = (await this.targets([id])).filter((x) => all.includes(x));
        if (f) from.set(f, [...(from.get(f) ?? []), ...group]);
      }
    if (this.leaves.has(action.kind) && ids.includes(this.cur ?? -1) && app.active.kind === "mail") {
      // the neighbour takes the place of what goes away
      const l = this.flat.map((r) => r.id);
      const gone = new Set([...ids, ...all]);
      const i = l.indexOf(this.cur!);
      const after = l.slice(i + 1).find((x) => !gone.has(x));
      const before = l.slice(0, Math.max(0, i)).reverse().find((x) => !gone.has(x));
      const n = app.prefs.afterMove === "none" ? undefined : app.prefs.afterMove === "prev" ? (before ?? after) : (after ?? before);
      this.sel = n ? [n] : [];
      this.cur = n ?? null;
      this.rows = this.rows.filter((r) => !gone.has(r.id));
    }
    const ok = await app.run(async () => (await api.act(all, action), true));
    this.load();
    if (ok && undo) app.toast(undo.text, false, { label: tr("Annuler"), run: () => this.act(undo.action, all) }, 7000);
    else if (ok && from.size)
      app.toast(this.moved[action.kind]().replace("{n}", String(all.length)), false, {
        label: tr("Annuler"),
        run: async () => {
          for (const [folder_id, l] of from) await app.run(() => api.act(l, { kind: "move", folder_id }));
          this.load();
        },
      }, 7000);
    return ok;
  }
  private rowsOf = (ids: number[]) => ids.map((i) => this.row(i)).filter((r): r is MsgRow => !!r);

  archive = (ids = this.sel) => this.act({ kind: "archive" }, ids);
  async remove(ids = this.sel) {
    if (!ids.length) return;
    const f = app.folder(this.rowsOf(ids)[0]?.folder_id);
    const forever = f?.role === "trash" || f?.role === "junk";
    if ((forever || app.prefs.confirmDelete) && !(await app.confirm(forever ? tr("Supprimer définitivement {n} message(s) ?", { n: ids.length }) : tr("Mettre {n} message(s) à la corbeille ?", { n: ids.length })))) return;
    return this.act({ kind: forever ? "delete" : "trash" }, ids);
  }
  junk(ids = this.sel) {
    const f = app.folder(this.rowsOf(ids)[0]?.folder_id);
    return this.act({ kind: f?.role === "junk" ? "notjunk" : "junk" }, ids);
  }
  toggle(on: string, off: string, test: (r: MsgRow) => boolean, ids = this.sel) {
    const l = this.rowsOf(ids);
    return this.act({ kind: l.length && l.every(test) ? off : on }, ids);
  }
  read = (ids = this.sel) => this.toggle("read", "unread", (r) => (r.count > 1 ? !r.unread : r.seen), ids);
  star = (ids = this.sel) => this.toggle("star", "unstar", (r) => r.flagged, ids);
  pin = (ids = this.sel) => this.toggle("pin", "unpin", (r) => r.pinned, ids);
  mute = (ids = this.sel) => this.toggle("mute", "unmute", (r) => r.muted, ids);

  /** Dates offered, or typed freely. */
  askDate(title: string, run: (t: number) => void) {
    app.pick = {
      title,
      items: later().map((x) => ({ label: x.label, hint: soon(unix(x.at)), icon: "clock", run: () => run(unix(x.at)) })),
      free: (text) => {
        const f = findDate(text);
        if (!f) return null;
        if (!f.timed) f.start.setHours(8, 0);
        const t = unix(f.start);
        return t > Date.now() / 1000 ? { label: soon(t), run: () => run(t) } : null;
      },
    };
  }
  snooze(ids = this.sel) {
    if (ids.length)
      this.askDate(tr("Reporter jusqu'à… (tapez aussi « jeudi 14h », « dans 3 jours »)"), (t) =>
        this.act({ kind: "snooze", until: t }, ids, { text: tr("Reporté : {when}", { when: soon(t) }), action: { kind: "unsnooze" } }),
      );
  }
  tagPick(ids = this.sel) {
    if (!ids.length) return;
    const l = this.rowsOf(ids);
    app.pick = {
      title: tr("Étiqueter"),
      items: app.tags.map((t) => {
        const on = l.length > 0 && l.every((r) => r.tags.includes(t.id));
        return { label: t.name, color: t.color, hint: on ? tr("retirer") : "", run: () => this.act({ kind: on ? "untag" : "tag", tag: t.id }, ids) };
      }),
      free: (text) => ({
        label: tr("Créer l'étiquette « {name} »", { name: text }),
        run: async () => {
          await app.run(() => api.tagSave(0, text, COLORS[app.tags.length % COLORS.length]));
          await app.loadTags();
          const t = app.tags.find((x) => x.name === text);
          if (t) this.act({ kind: "tag", tag: t.id }, ids);
        },
      }),
    };
  }
  folderPick(title: string, run: (folder: number) => void, account?: string) {
    app.pick = {
      title,
      items: app.folders
        .filter((f) => f.selectable && (!account || f.account_id === account))
        .map((f) => ({ label: folderLabel(f.name, f.role), hint: app.account(f.account_id)?.label, icon: roleIcon(f.role), run: () => run(f.id) })),
    };
  }
  movePick(ids = this.sel, kind = "move") {
    if (ids.length) this.folderPick(kind === "move" ? tr("Déplacer vers") : tr("Copier vers"), (f) => this.act({ kind, folder_id: f }, ids));
  }
  async note(ids = this.sel) {
    const r = this.rowsOf(ids)[0];
    if (!r) return;
    const t = await app.askText(tr("Note sur le message"), tr("Visible de vous seul, gardée sur cet ordinateur."), r.note, "area");
    if (t !== null) this.act({ kind: "note", text: t.trim() }, [r.id]);
  }
  watch(ids = this.sel) {
    const l = this.rowsOf(ids);
    if (l.some((r) => r.watch_until)) return this.act({ kind: "watch", until: 0 }, ids);
    this.askDate(tr("M'alerter si personne n'a répondu avant…"), (t) => this.act({ kind: "watch", until: t }, ids));
  }
  async quick(q: QuickAction, ids = this.sel) {
    if (!ids.length) return;
    const all = await this.targets(ids);
    for (const a of q.actions) if ((await app.run(async () => (await api.act(all, $state.snapshot(a)), true))) === undefined) break;
    this.load();
  }
  async saveAs(ids = this.sel) {
    const l = this.rowsOf(ids);
    if (!l.length) return;
    const name = (r: MsgRow) => `${(r.subject || "message").replace(/[\\/:*?"<>|\r\n]/g, "_").slice(0, 100)}`;
    if (l.length === 1) {
      const p = await saveDialog({ defaultPath: `${name(l[0])}.eml`, filters: [{ name: "Message", extensions: ["eml"] }] });
      if (p) await app.run(() => api.msgSave(l[0].id, p));
      return;
    }
    const dir = await openDialog({ directory: true });
    if (typeof dir !== "string") return;
    for (const r of l) if ((await app.run(async () => (await api.msgSave(r.id, `${dir}/${name(r)} (${r.id}).eml`), true))) === undefined) return;
    app.toast(tr("{n} message(s) enregistré(s).", { n: l.length }));
  }

  menu(): MenuItem[] {
    const l = this.rowsOf(this.sel);
    const r = l[0];
    if (!r) return [];
    const one = l.length === 1;
    const f = app.folder(r.folder_id);
    return [
      ...(one
        ? [
            { label: tr("Ouvrir dans un onglet"), icon: "mail_open", action: () => app.openMessage(r.id, r.subject) },
            { label: tr("Répondre"), icon: "reply", action: () => app.reply(r.id, "reply") },
            { label: tr("Répondre à tous"), icon: "reply_all", action: () => app.reply(r.id, "replyall") },
            { label: tr("Transférer"), icon: "forward_mail", action: () => app.reply(r.id, "forward") },
            { label: tr("Transférer en pièce jointe"), action: () => app.reply(r.id, "attach") },
            { label: tr("Modifier comme nouveau"), icon: "edit", action: () => app.reply(r.id, "edit") },
            { sep: true } as MenuItem,
          ]
        : []),
      { label: l.every((x) => x.seen) ? tr("Marquer comme non lu") : tr("Marquer comme lu"), icon: "mail", action: () => this.read() },
      { label: tr("Suivi"), icon: "star", checked: l.every((x) => x.flagged), action: () => this.star() },
      { label: tr("Épingler"), icon: "pin", checked: l.every((x) => x.pinned), action: () => this.pin() },
      { label: tr("Étiqueter…"), icon: "tag", action: () => this.tagPick() },
      { label: tr("Note…"), icon: "note", disabled: !one, action: () => this.note() },
      { sep: true },
      r.snooze_until ? { label: tr("Ne plus reporter"), icon: "clock", action: () => this.act({ kind: "unsnooze" }) } : { label: tr("Reporter…"), icon: "clock", action: () => this.snooze() },
      { label: tr("Attendre une réponse"), icon: "eye", checked: l.some((x) => x.watch_until > 0), action: () => this.watch() },
      { label: tr("Ignorer la conversation"), icon: "mute", checked: l.every((x) => x.muted), action: () => this.mute() },
      { sep: true },
      { label: tr("Archiver"), icon: "archive", action: () => this.archive() },
      { label: tr("Déplacer vers…"), icon: "folder", action: () => this.movePick() },
      { label: tr("Copier vers…"), icon: "copy", action: () => this.movePick(this.sel, "copy") },
      { label: f?.role === "junk" ? tr("Ce n'est pas un indésirable") : tr("Indésirable"), icon: "junk", action: () => this.junk() },
      { label: tr("Supprimer"), icon: "trash", action: () => this.remove() },
      ...(app.lib.quickaction.length ? [{ sep: true } as MenuItem, ...app.lib.quickaction.map((q, i) => ({ label: q.name, icon: "bolt", shortcut: i < 9 ? `Ctrl+${i + 1}` : "", action: () => void this.quick(q) }))] : []),
      { sep: true },
      { label: tr("Créer une règle pour cet expéditeur…"), icon: "rule", disabled: !one, action: () => newRule(r.from.addr) },
      { label: tr("Créer un événement"), icon: "calendar", disabled: !one, action: () => app.newEvent(undefined, 60, { title: r.subject, attendees: [{ name: r.from.name, email: r.from.addr, status: "" }] }) },
      { label: tr("Créer une tâche"), icon: "task", disabled: !one, action: () => app.newTask(r.subject, { description: `${r.from.name || r.from.addr} — ${r.snippet}` }) },
      { label: tr("Tous les messages de cette personne"), icon: "search", disabled: !one, action: () => this.find(`de:${r.from.addr}`) },
      { label: tr("Enregistrer sous…"), icon: "save", action: () => this.saveAs() },
      { label: tr("Source du message"), icon: "file", disabled: !one, action: () => showSource(r.id) },
    ];
  }
}
export const mail = new Mail();

export const COLORS = ["#c0392b", "#d35400", "#b7950b", "#3c8d40", "#16808a", "#2e6fbd", "#7d4bc4", "#b03a7a", "#6e6656", "#34495e"];

export async function showSource(id: number) {
  const s = await app.run(() => api.source(id));
  if (s !== undefined) app.info = { title: tr("Source du message"), text: s, mono: true };
}
export function newRule(from: string) {
  app.lib.rule.push({
    id: crypto.randomUUID(), name: tr("Messages de {from}", { from }), enabled: true, all: true, conds: [{ field: "from", op: "contains", value: from }], actions: [], stop: false, account_id: "",
    pos: app.lib.rule.length,
  });
  app.settings = "rules";
}

const ROLES: Record<string, [string, () => string]> = {
  inbox: ["inbox", () => tr("Réception")],
  sent: ["send", () => tr("Envoyés")],
  drafts: ["draft", () => tr("Brouillons")],
  archive: ["archive", () => tr("Archives")],
  junk: ["junk", () => tr("Indésirables")],
  trash: ["trash", () => tr("Corbeille")],
  feed: ["news", () => ""],
};
export const roleIcon = (role: string) => ROLES[role]?.[0] ?? "folder";
/** Usual folders carry the name of the interface, whatever the server calls them. */
export const folderLabel = (name: string, role: string) => ROLES[role]?.[1]() || name;
