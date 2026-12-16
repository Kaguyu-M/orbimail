// Types shared with the backend (src-tauri/src/model.rs, ical.rs, dav.rs) and its commands.
import { invoke } from "@tauri-apps/api/core";

export const IS_WINDOWS = typeof navigator !== "undefined" && /Windows/.test(navigator.userAgent);

/** last version published */
export interface Update {
  latest: string;
  newer: boolean;
  url: string;
  kind: string;
  file: string;
  hint: string;
}
export interface MigrateSource {
  kind: "thunderbird" | "outlook";
  path: string;
  name: string;
}
export interface MigrateScan {
  accounts: Account[];
  folders: { id: string; name: string; count: number; size: number; remote: boolean }[];
  contacts: number;
  events: number;
}
export interface MigrateDone {
  mails: number;
  contacts: number;
  events: number;
  known: number;
  lost: number;
  cancelled: boolean;
}
export interface Account {
  id: string;
  kind: string;
  label: string;
  name: string;
  email: string;
  profile: string;
  color: string;
  login: string;
  auth: string;
  provider: string;
  in_host: string;
  in_port: number;
  in_security: string;
  smtp_host: string;
  smtp_port: number;
  smtp_security: string;
  smtp_login: string;
  insecure_tls: boolean;
  aliases: string[];
  enabled: boolean;
  save_sent: boolean;
  offline_days: number;
  poll_minutes: number;
  notify: boolean;
  signature: string;
  signature_reply: string;
  pop_delete: boolean;
  dav_url: string;
  pos: number;
}
export interface Folder {
  id: number;
  account_id: string;
  path: string;
  name: string;
  role: string;
  delim: string;
  unread: number;
  total: number;
  fav: boolean;
  selectable: boolean;
}
export interface Addr {
  name: string;
  addr: string;
}
export interface MsgRow {
  id: number;
  account_id: string;
  folder_id: number;
  uid: number;
  mid: string;
  thread: string;
  subject: string;
  from: Addr;
  to: Addr[];
  date: number;
  seen: boolean;
  flagged: boolean;
  answered: boolean;
  forwarded: boolean;
  draft: boolean;
  has_attach: boolean;
  size: number;
  snippet: string;
  newsletter: boolean;
  priority: number;
  snooze_until: number;
  pinned: boolean;
  muted: boolean;
  note: string;
  watch_until: number;
  tags: number[];
  count: number;
  unread: number;
}
export interface ListQuery {
  folder_id?: number;
  view?: string;
  tag?: number;
  account_id?: string;
  profile?: string;
  search?: string;
  sort?: string;
  asc?: boolean;
  threaded?: boolean;
  unread_only?: boolean;
  offset?: number;
  limit?: number;
}
export interface Attachment {
  idx: number;
  name: string;
  mime: string;
  size: number;
  cid: string;
  inline: boolean;
}
export interface Attendee {
  name: string;
  email: string;
  status: string;
}
export interface CalEvent {
  id: number;
  cal_id: number;
  uid: string;
  title: string;
  start: number;
  end: number;
  allday: boolean;
  location: string;
  description: string;
  url: string;
  rrule: string;
  status: string;
  organizer: Addr;
  attendees: Attendee[];
  reminders: number[];
  categories: string[];
  sequence: number;
  todo: boolean;
  completed: number;
  percent: number;
  priority: number;
  recurrence: number;
}
export interface Reading {
  row: MsgRow;
  cc: Addr[];
  bcc: Addr[];
  reply_to: Addr[];
  html: string;
  text: string;
  attachments: Attachment[];
  remote: number;
  trackers: string[];
  unsubscribe: { url: string; mailto: string; one_click: boolean } | null;
  invite: { method: string; event: CalEvent } | null;
  receipt_to: string;
  crypto: string;
  crypto_info: string;
  crypto_ok: boolean;
  smime: boolean;
  auth_results: string;
  warnings: string[];
}
export interface DraftFile {
  name: string;
  mime: string;
  size: number;
  data: string;
  cid: string;
}
export interface Draft {
  id: string;
  account_id: string;
  from: string;
  to: string[];
  cc: string[];
  bcc: string[];
  subject: string;
  html: string;
  plain: boolean;
  attachments: DraftFile[];
  in_reply_to: string;
  references: string[];
  reply_id: number | null;
  forward: boolean;
  priority: number;
  receipt: boolean;
  encrypt: boolean;
  sign: boolean;
  smime: boolean;
  send_at: number;
  watch_days: number;
  mass: boolean;
  ics: string;
  ics_method: string;
  server_draft: number | null;
  saved_at: number;
}
export interface OutItem {
  id: number;
  account_id: string;
  subject: string;
  to: string;
  send_at: number;
  state: string;
  error: string;
  group: string;
}
export interface Action {
  kind: string;
  folder_id?: number;
  tag?: number;
  until?: number;
  relative?: boolean;
  text?: string;
}
export interface Cond {
  field: string;
  op: string;
  value: string;
}
export interface Rule {
  id: string;
  name: string;
  enabled: boolean;
  all: boolean;
  conds: Cond[];
  actions: Action[];
  stop: boolean;
  account_id: string;
  pos?: number;
}
export interface Tag {
  id: number;
  name: string;
  color: string;
  keyword: string;
}
export interface Cal {
  id: number;
  account_id: string;
  kind: string;
  url: string;
  name: string;
  color: string;
  visible: boolean;
  readonly: boolean;
  comps: string;
  last_sync: number;
  error: string;
}
export interface Field {
  kind: string;
  value: string;
}
export interface Contact {
  id: number;
  cal_id: number;
  uid: string;
  name: string;
  first: string;
  last: string;
  org: string;
  job: string;
  emails: Field[];
  phones: Field[];
  address: string;
  birthday: string;
  url: string;
  note: string;
  photo: string;
  categories: string[];
  group: boolean;
  members: string[];
}
export interface TextItem {
  id: string;
  name: string;
  html: string;
  subject?: string;
  key?: string;
  pos?: number;
}
export interface QuickAction {
  id: string;
  name: string;
  actions: Action[];
  pos?: number;
}
export interface Smart {
  id: string;
  name: string;
  search: string;
  pos?: number;
}
export interface Chat {
  id: string;
  name: string;
  url: string;
  pos?: number;
}
export interface Note {
  id: string;
  title: string;
  text: string;
  updated: number;
  pinned?: boolean;
  pos?: number;
}
export interface Lib {
  signature: TextItem[];
  template: TextItem[];
  quicktext: TextItem[];
  rule: Rule[];
  quickaction: QuickAction[];
  smart: Smart[];
  chat: Chat[];
  note: Note[];
}
export interface Translation {
  html: string;
  from: string;
  cut: boolean;
}
export interface SpamState {
  spam: number;
  ham: number;
  ready: boolean;
}
export interface CertInfo {
  fpr: string;
  email: string;
  name: string;
  issuer: string;
  secret: boolean;
  ends: number;
}
export interface KeyInfo {
  fpr: string;
  email: string;
  uid: string;
  secret: boolean;
  created: number;
}
export interface FileRow {
  msg: number;
  idx: number;
  name: string;
  mime: string;
  size: number;
  subject: string;
  from: Addr;
  date: number;
}
export interface Person {
  contact: Contact | null;
  messages: MsgRow[];
  total: number;
  events: CalEvent[];
}
export interface Suggestion {
  name: string;
  addr: string;
  members?: string[];
}
export interface Status {
  account: string;
  state: string;
  text: string;
  at: number;
}
export interface Boot {
  prefs: Record<string, unknown> | null;
  accounts: Account[];
  statuses: Status[];
  /** providers whose browser sign-in needs no setting */
  oauth: string[];
  version: string;
  dir: string;
  args: string[];
}

/** Text of an error of the backend ({ kind, message }) or of the interface. */
export function errText(e: unknown): string {
  return (e as { message?: string })?.message ?? String(e);
}
export const errKind = (e: unknown): string => (e as { kind?: string })?.kind ?? "";

export const api = {
  boot: () => invoke<Boot>("boot"),
  setLang: (lang: string) => invoke<void>("set_lang", { lang }),
  prefsSave: (prefs: unknown) => invoke<void>("prefs_save", { prefs }),
  secretSet: (id: string, value: string) => invoke<void>("secret_set", { id, value }),
  secretHas: (id: string) => invoke<boolean>("secret_has", { id }),
  autostart: () => invoke<boolean>("autostart_get"),
  autostartSet: (on: boolean) => invoke<void>("autostart_set", { on }),
  defaultMail: () => invoke<void>("default_mail"),
  quit: () => invoke<void>("quit"),

  discover: (email: string, password: string) => invoke<Account>("account_discover", { email, password }),
  accountSave: (account: Account, password: string | null, smtpPassword: string | null, test: boolean) =>
    invoke<Account>("account_save", { account, password, smtpPassword, test }),
  accountOauth: (account: Account) => invoke<Account>("account_oauth", { account }),
  accountDelete: (id: string) => invoke<void>("account_delete", { id }),
  accountsOrder: (ids: string[]) => invoke<void>("accounts_order", { ids }),
  sync: (account: string | null = null) => invoke<void>("sync_now", { account }),

  folders: () => invoke<Folder[]>("folders_list"),
  folderOpen: (id: number) => invoke<void>("folder_open", { id }),
  folderCreate: (account: string, parent: number | null, name: string) => invoke<void>("folder_create", { account, parent, name }),
  folderRename: (id: number, name: string) => invoke<void>("folder_rename", { id, name }),
  folderDelete: (id: number) => invoke<void>("folder_delete", { id }),
  folderFav: (id: number, fav: boolean) => invoke<void>("folder_fav", { id, fav }),
  folderAllRead: (id: number) => invoke<void>("folder_all_read", { id }),
  folderEmpty: (id: number) => invoke<number>("folder_empty", { id }),

  list: (query: ListQuery) => invoke<{ rows: MsgRow[]; total: number }>("msg_list", { query }),
  thread: (id: number) => invoke<MsgRow[]>("msg_thread", { id }),
  read: (id: number, images = false) => invoke<Reading>("msg_read", { id, images }),
  source: (id: number) => invoke<string>("msg_source", { id }),
  act: (ids: number[], action: Action) => invoke<void>("msg_act", { ids, action }),
  msgSave: (id: number, path: string) => invoke<void>("msg_save", { id, path }),
  translate: (id: number, images: boolean, to: string) => invoke<Translation>("msg_translate", { id, images, to }),
  dupes: (account: string, folder: number) => invoke<number[]>("dupes", { account, folder }),
  spamState: () => invoke<SpamState>("spam_state"),
  spamLearn: () => invoke<SpamState>("spam_learn"),
  spamForget: () => invoke<void>("spam_forget"),
  rulesRun: (folder: number, rule: string | null) => invoke<number>("rules_run", { folder, rule }),
  attSave: (id: number, idx: number | null, path: string) => invoke<number>("att_save", { id, idx, path }),
  attOpen: (id: number, idx: number) => invoke<void>("att_open", { id, idx }),
  attData: (id: number, idx: number) => invoke<string>("att_data", { id, idx }),
  attList: (search: string, limit: number) => invoke<FileRow[]>("att_list", { search, limit }),
  unsubscribe: (id: number) => invoke<string>("unsubscribe", { id }),
  receipt: (id: number) => invoke<void>("receipt_send", { id }),

  draftFrom: (id: number, mode: string) => invoke<Draft>("draft_from", { id, mode }),
  filesRead: (paths: string[]) => invoke<DraftFile[]>("files_read", { paths }),
  draftKeep: (draft: Draft) => invoke<void>("draft_keep", { draft }),
  draftsKept: () => invoke<Draft[]>("drafts_kept"),
  draftClose: (draft: Draft, save: boolean) => invoke<void>("draft_close", { draft, save }),
  send: (draft: Draft) => invoke<string>("send", { draft }),
  unsend: (group: string) => invoke<Draft | null>("unsend", { group }),
  outbox: () => invoke<OutItem[]>("outbox_list"),
  outboxNow: (id: number) => invoke<void>("outbox_now", { id }),
  complete: (text: string) => invoke<Suggestion[]>("addr_complete", { text }),

  tags: () => invoke<Tag[]>("tags_list"),
  tagSave: (id: number, name: string, color: string) => invoke<void>("tag_save", { id, name, color }),
  tagDelete: (id: number) => invoke<void>("tag_delete", { id }),
  lib: () => invoke<Lib>("lib_all"),
  libSave: (kind: keyof Lib, item: unknown) => invoke<void>("lib_save", { kind, item }),
  libDelete: (kind: keyof Lib, id: string) => invoke<void>("lib_delete", { kind, id }),
  feedAdd: (url: string) => invoke<number>("feed_add", { url }),


  updateCheck: () => invoke<Update>("update_check"),
  updateDownload: (version: string) => invoke<void>("update_download", { version }),
  updateInstall: () => invoke<void>("update_install"),

  migrateSources: () => invoke<MigrateSource[]>("migrate_sources"),
  migrateScan: (kind: string, path: string, password: string) => invoke<MigrateScan>("migrate_scan", { kind, path, password }),
  migrateRun: (kind: string, path: string, password: string, want: { folders: string[]; contacts: boolean; events: boolean }) => invoke<MigrateDone>("migrate_run", { kind, path, password, want }),
  migrateStop: () => invoke<void>("migrate_stop"),

  pgpList: () => invoke<KeyInfo[]>("pgp_list"),
  pgpGenerate: (name: string, email: string) => invoke<void>("pgp_generate", { name, email }),
  pgpImport: (text: string, pass: string) => invoke<number>("pgp_import", { text, pass }),
  pgpExport: (fpr: string) => invoke<string>("pgp_export", { fpr }),
  pgpDelete: (fpr: string) => invoke<void>("pgp_delete", { fpr }),
  pgpMissing: (to: string[]) => invoke<string[]>("pgp_missing", { to }),

  smimeList: () => invoke<CertInfo[]>("smime_list"),
  smimeImport: (path: string, pass: string) => invoke<number>("smime_import", { path, pass }),
  smimeExport: (fpr: string, path: string) => invoke<void>("smime_export", { fpr, path }),
  smimeDelete: (fpr: string) => invoke<void>("smime_delete", { fpr }),
  smimeMissing: (to: string[]) => invoke<string[]>("smime_missing", { to }),

  vaultLocked: () => invoke<string | null>("vault_locked"),
  vaultUnlock: (key: string | null) => invoke<void>("vault_unlock", { key }),
  vaultOn: () => invoke<boolean>("vault_on"),
  vaultKey: () => invoke<string>("vault_key"),
  vaultSet: (on: boolean) => invoke<string>("vault_set", { on }),

  importFiles: (paths: string[], folder: number | null, cal: number | null) => invoke<number>("import_files", { paths, folder, cal }),
  exportFile: (what: string, id: number, path: string) => invoke<number>("export_file", { what, id, path }),
  backup: (path: string) => invoke<void>("backup_now", { path }),
  restore: (path: string, key: string | null = null) => invoke<void>("restore", { path, key }),
  htmlClean: (html: string) => invoke<string>("html_clean", { html }),

  cals: () => invoke<Cal[]>("cals_list"),
  calSave: (cal: Cal) => invoke<number>("cal_save", { cal }),
  calDelete: (id: number) => invoke<void>("cal_delete", { id }),
  davDiscover: (account: string, url: string) => invoke<number>("dav_discover", { account, url }),
  events: (from: number, to: number) => invoke<CalEvent[]>("events", { from, to }),
  eventsFind: (text: string) => invoke<CalEvent[]>("events_find", { text }),
  event: (id: number) => invoke<CalEvent>("event_get", { id }),
  tasks: () => invoke<CalEvent[]>("tasks"),
  eventSave: (event: CalEvent, at: number, notify: boolean) => invoke<number>("event_save", { event, at, notify }),
  eventDelete: (id: number, at: number, notify: boolean) => invoke<void>("event_delete", { id, at, notify }),
  inviteAnswer: (id: number, status: string, cal: number) => invoke<void>("invite_answer", { id, status, cal }),
  contacts: () => invoke<Contact[]>("contacts"),
  contactSave: (contact: Contact) => invoke<number>("contact_save", { contact }),
  contactDelete: (ids: number[]) => invoke<void>("contact_delete", { ids }),
  person: (addr: string) => invoke<Person>("person", { addr }),

  browserOpen: (label: string, url: string, x: number, y: number, w: number, h: number) => invoke<string>("browser_open", { label, url, x, y, w, h }),
  browserBounds: (label: string, x: number, y: number, w: number, h: number, visible: boolean) =>
    invoke<void>("browser_bounds", { label, x, y, w, h, visible }),
  browserNavigate: (label: string, url: string) => invoke<string>("browser_navigate", { label, url }),
  browserAction: (label: string, action: string) => invoke<void>("browser_action", { label, action }),
  browserClose: (label: string) => invoke<void>("browser_close", { label }),
};

export function emptyDraft(account_id: string): Draft {
  return {
    id: crypto.randomUUID(), account_id, from: "", to: [], cc: [], bcc: [], subject: "", html: "", plain: false, attachments: [], in_reply_to: "",
    references: [], reply_id: null, forward: false, priority: 0, receipt: false, encrypt: false, sign: false, smime: false, send_at: 0, watch_days: 0, mass: false,
    ics: "", ics_method: "", server_draft: null, saved_at: 0,
  };
}
export function emptyEvent(cal_id: number): CalEvent {
  return {
    id: 0, cal_id, uid: "", title: "", start: 0, end: 0, allday: false, location: "", description: "", url: "", rrule: "", status: "",
    organizer: { name: "", addr: "" }, attendees: [], reminders: [], categories: [], sequence: 0, todo: false, completed: 0, percent: 0, priority: 0, recurrence: 0,
  };
}
export function emptyContact(cal_id: number): Contact {
  return {
    id: 0, cal_id, uid: "", name: "", first: "", last: "", org: "", job: "", emails: [], phones: [], address: "", birthday: "", url: "", note: "",
    photo: "", categories: [], group: false, members: [],
  };
}
export const showAddr = (a: Addr) => a.name || a.addr;
export const fullAddr = (a: Addr) => (a.name ? `${a.name} <${a.addr}>` : a.addr);
