// Address books: list shared by the view and the side panel.
import { api, type Contact } from "./api";
import { app } from "./app.svelte";

class Book {
  all: Contact[] = $state([]);
  /** null: every book; a number: one book; a text: a category; "groups", "birthdays" */
  at: number | string | null = $state(null);
  load = async () => void (this.all = (await app.run(() => api.contacts())) ?? this.all);
  categories = $derived([...new Set(this.all.flatMap((c) => c.categories))].sort((a, b) => a.localeCompare(b)));
  list = $derived(
    this.all.filter((c) =>
      this.at === null ? true : typeof this.at === "number" ? c.cal_id === this.at : this.at === "groups" ? c.group : this.at === "birthdays" ? !!c.birthday : c.categories.includes(this.at.slice(4)),
    ),
  );
}
export const book = new Book();

export const nameOf = (c: Contact) => c.name || [c.first, c.last].filter(Boolean).join(" ") || c.org || c.emails[0]?.value || "?";
/** Same person twice: same address, or same name with nothing that contradicts it. */
export function duplicates(list: Contact[]): Contact[][] {
  const by = new Map<string, Contact[]>();
  for (const c of list.filter((x) => !x.group)) {
    const k = c.emails[0]?.value.toLowerCase() || nameOf(c).toLowerCase();
    by.set(k, [...(by.get(k) ?? []), c]);
  }
  return [...by.values()].filter((l) => l.length > 1);
}
/** Keeps the first card, completed with what the others know. */
export function merge(l: Contact[]): Contact {
  const out = structuredClone($state.snapshot(l[0])) as Contact;
  for (const c of l.slice(1)) {
    for (const k of ["name", "first", "last", "org", "job", "address", "birthday", "url", "photo"] as const) if (!out[k]) out[k] = c[k];
    if (c.note && !out.note.includes(c.note)) out.note = [out.note, c.note].filter(Boolean).join("\n");
    for (const k of ["emails", "phones"] as const) {
      const norm = (s: string) => (k === "phones" ? s.replace(/[^\d+]/g, "") : s.toLowerCase());
      for (const f of c[k]) if (!out[k].some((x) => norm(x.value) === norm(f.value))) out[k].push({ ...f });
    }
    out.categories = [...new Set([...out.categories, ...c.categories])];
  }
  return out;
}
