// Keyboard shortcuts, changeable in "Aide → Raccourcis clavier". Written
// "Ctrl+Alt+Shift+Meta+<code>" with the physical key's `KeyboardEvent.code` (same key whatever
// the layout) — except letters, read by what they print: "R" is R on AZERTY and QWERTY.
import { tr } from "./i18n.svelte";

export type ActionId =
  | "compose" | "reply" | "replyAll" | "forward" | "archive" | "delete" | "junk" | "read" | "star" | "snooze" | "tag" | "move" | "pin"
  | "next" | "prev" | "open" | "sync" | "search" | "palette" | "send" | "sendLater" | "closeTab" | "nextTab" | "prevTab"
  | "mail" | "calendar" | "contacts" | "tasks" | "newEvent" | "newTask" | "newContact" | "print" | "sidebar" | "fullscreen" | "settings" | "source" | "summary";

export interface ActionDef {
  id: ActionId;
  label: string;
  keys: string[];
}
export const ACTIONS: ActionDef[] = [
  { id: "compose", get label() { return tr("Nouveau message"); }, keys: ["Ctrl+KeyN"] },
  { id: "reply", get label() { return tr("Répondre"); }, keys: ["Ctrl+KeyR"] },
  { id: "replyAll", get label() { return tr("Répondre à tous"); }, keys: ["Ctrl+Shift+KeyR"] },
  { id: "forward", get label() { return tr("Transférer"); }, keys: ["Ctrl+KeyL"] },
  { id: "archive", get label() { return tr("Archiver"); }, keys: ["KeyE", "Backspace"] },
  { id: "delete", get label() { return tr("Supprimer"); }, keys: ["Delete"] },
  { id: "junk", get label() { return tr("Indésirable"); }, keys: ["Ctrl+KeyJ"] },
  { id: "read", get label() { return tr("Lu / non lu"); }, keys: ["KeyU", "Ctrl+KeyU"] },
  { id: "star", get label() { return tr("Suivi"); }, keys: ["KeyS"] },
  { id: "snooze", get label() { return tr("Reporter…"); }, keys: ["KeyH"] },
  { id: "tag", get label() { return tr("Étiqueter…"); }, keys: ["KeyT"] },
  { id: "move", get label() { return tr("Déplacer vers…"); }, keys: ["KeyV"] },
  { id: "pin", get label() { return tr("Épingler"); }, keys: ["KeyP"] },
  { id: "next", get label() { return tr("Message suivant"); }, keys: ["ArrowDown", "KeyJ"] },
  { id: "prev", get label() { return tr("Message précédent"); }, keys: ["ArrowUp", "KeyK"] },
  { id: "open", get label() { return tr("Ouvrir dans un onglet"); }, keys: ["Enter"] },
  { id: "sync", get label() { return tr("Envoyer et recevoir"); }, keys: ["F5"] },
  { id: "search", get label() { return tr("Rechercher"); }, keys: ["Ctrl+KeyF", "Slash"] },
  { id: "palette", get label() { return tr("Palette de commandes"); }, keys: ["Ctrl+KeyK", "Ctrl+Shift+KeyP"] },
  { id: "send", get label() { return tr("Envoyer (rédaction)"); }, keys: ["Ctrl+Enter"] },
  { id: "sendLater", get label() { return tr("Envoyer plus tard (rédaction)"); }, keys: ["Ctrl+Shift+Enter"] },
  { id: "closeTab", get label() { return tr("Fermer l'onglet"); }, keys: ["Ctrl+KeyW"] },
  { id: "nextTab", get label() { return tr("Onglet suivant"); }, keys: ["Ctrl+Tab"] },
  { id: "prevTab", get label() { return tr("Onglet précédent"); }, keys: ["Ctrl+Shift+Tab"] },
  { id: "mail", get label() { return tr("Courrier"); }, keys: ["Alt+Digit1"] },
  { id: "calendar", get label() { return tr("Agenda"); }, keys: ["Alt+Digit2"] },
  { id: "contacts", get label() { return tr("Contacts"); }, keys: ["Alt+Digit3"] },
  { id: "tasks", get label() { return tr("Tâches"); }, keys: ["Alt+Digit4"] },
  { id: "newEvent", get label() { return tr("Nouvel événement"); }, keys: ["Ctrl+Shift+KeyE"] },
  { id: "newTask", get label() { return tr("Nouvelle tâche"); }, keys: ["Ctrl+Shift+KeyT"] },
  { id: "newContact", get label() { return tr("Nouveau contact"); }, keys: ["Ctrl+Shift+KeyC"] },
  { id: "print", get label() { return tr("Imprimer"); }, keys: ["Ctrl+KeyP"] },
  { id: "summary", get label() { return tr("Résumer avec l'IA"); }, keys: ["Ctrl+Shift+KeyS"] },
  { id: "source", get label() { return tr("Source du message"); }, keys: ["Ctrl+Shift+KeyU"] },
  { id: "sidebar", get label() { return tr("Barre latérale"); }, keys: ["Ctrl+KeyB"] },
  { id: "settings", get label() { return tr("Paramètres"); }, keys: ["Ctrl+Comma"] },
  { id: "fullscreen", get label() { return tr("Plein écran"); }, keys: ["F11"] },
];
/** Quick actions of the user: Ctrl+1 … Ctrl+9, not changeable. */
export const quickIndex = (combo: string) => (/^Ctrl\+(Digit|Numpad)[1-9]$/.test(combo) ? Number(combo.slice(-1)) - 1 : -1);

export type KeyMap = Partial<Record<ActionId, string[]>>;
export function keysOf(map: KeyMap | undefined, id: ActionId): string[] {
  return map?.[id] ?? ACTIONS.find((a) => a.id === id)?.keys ?? [];
}

type Press = Pick<KeyboardEvent, "code" | "key" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">;
/** The shortcut of a key press, or "" for a modifier alone. */
export function comboOf(e: Press): string {
  if (!e.code || /^(Control|Alt|Shift|Meta|OS)(Left|Right)$/.test(e.code)) return "";
  let code = e.code;
  if (/^[a-z]$/i.test(e.key)) code = `Key${e.key.toUpperCase()}`;
  else if (e.key === "/") code = "Slash";
  else if (e.key === ",") code = "Comma";
  else if (code === "NumpadEnter") code = "Enter";
  const shift = e.shiftKey && code !== "Slash";
  return [e.ctrlKey && "Ctrl", e.altKey && "Alt", shift && "Shift", e.metaKey && "Meta", code].filter(Boolean).join("+");
}
export function actionOf(map: KeyMap | undefined, e: Press): ActionId | null {
  const c = comboOf(e);
  return c ? (ACTIONS.find((a) => keysOf(map, a.id).includes(c))?.id ?? null) : null;
}

const NAMES: Record<string, string> = {
  ArrowUp: "↑", ArrowDown: "↓", ArrowLeft: "←", ArrowRight: "→", Enter: "↵", Slash: "/", Comma: ",", Space: "␣",
};
export function label(combo: string): string {
  return combo
    .split("+")
    .map((p) => {
      if (p === "Shift") return tr("Maj");
      if (p === "Delete") return tr("Suppr");
      if (p === "Backspace") return tr("Retour arr.");
      return NAMES[p] ?? p.replace(/^Key|^Digit/, "").replace(/^Numpad/, "Num ");
    })
    .join("+");
}
export const menuLabel = (map: KeyMap | undefined, id: ActionId) => (keysOf(map, id)[0] ? label(keysOf(map, id)[0]) : "");
