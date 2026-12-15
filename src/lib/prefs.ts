// Preferences of the interface, kept by the backend (one JSON object, saved with the store).
import { tr } from "./i18n.svelte";
import type { LangPref } from "./i18n.svelte";
import type { KeyMap } from "./shortcuts";

export type UiTheme = "modern" | "modern-light" | "modern-dark" | "system" | "light" | "dark" | "graphite" | "graphite-light" | "cyber" | "ascii";
export const UI_THEMES: { id: UiTheme; label: string }[] = [
  { id: "modern", get label() { return tr("Moderne"); } },
  { id: "modern-light", get label() { return tr("Moderne clair"); } },
  { id: "modern-dark", get label() { return tr("Moderne sombre"); } },
  { id: "system", get label() { return tr("Système"); } },
  { id: "light", get label() { return tr("Crème"); } },
  { id: "dark", get label() { return tr("Brun"); } },
  { id: "graphite", get label() { return tr("Gris sombre"); } },
  { id: "graphite-light", get label() { return tr("Gris clair"); } },
  { id: "cyber", get label() { return "Cyberpunk"; } },
  { id: "ascii", get label() { return "ASCII"; } },
];

export interface Quiet {
  on: boolean;
  from: string;
  to: string;
  weekend: boolean;
}

export const DEFAULTS = {
  lang: "auto" as LangPref,
  uiTheme: "system" as UiTheme,
  sidebar: true,
  sidebarWidth: 250,
  toolbar: true,
  menubar: true,
  statusbar: true,
  /** "" every profile */
  profile: "",
  /** where the message is shown: right | bottom | none (opens in a tab) */
  layout: "right",
  listWidth: 400,
  listHeight: 280,
  density: "normal",
  threaded: true,
  sort: "date",
  asc: false,
  groups: true,
  person: false,
  /** seconds before a displayed message is marked as read (-1: never) */
  markRead: 1,
  /** after archiving or deleting: next | prev | none */
  afterMove: "next",
  images: "ask",
  images_from: [] as string[],
  darkMail: false,
  confirmDelete: false,
  undo_seconds: 10,
  font: "Calibri, Carlito, sans-serif",
  fontSize: 15,
  plain: false,
  spell: true,
  attachWarn: true,
  signReply: true,
  quiet: {} as Record<string, Quiet>,
  week: 1,
  workFrom: 8,
  workTo: 19,
  calView: "week",
  reminder: 15,
  close_to_tray: false,
  backup_days: 1,
  oauth_google_id: "",
  oauth_microsoft_id: "",
  keys: {} as KeyMap,
  /** folders folded in the tree (ids of accounts and folders) */
  folded: [] as string[],
};
export type Prefs = typeof DEFAULTS;

/** Stored preferences over the defaults; a value of the wrong type is ignored. */
export function loadPrefs(v: Record<string, unknown> | null): Prefs {
  const p = structuredClone(DEFAULTS) as Record<string, unknown>;
  for (const [k, d] of Object.entries(DEFAULTS)) {
    const x = v?.[k];
    if (x !== undefined && x !== null && typeof x === typeof d && Array.isArray(x) === Array.isArray(d)) p[k] = x;
  }
  return p as Prefs;
}
