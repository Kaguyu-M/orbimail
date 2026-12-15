// Dates: display, and reading of what the user types ("demain 14h", "lundi 9h30", "in 2 hours").
import { i18n, locale, tr } from "./i18n.svelte";

export const DAY = 86400;
const pad = (n: number) => String(n).padStart(2, "0");

export const unix = (d: Date) => Math.floor(d.getTime() / 1000);
export const date = (t: number) => new Date(t * 1000);
export const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate());
export const addDays = (d: Date, n: number) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n, d.getHours(), d.getMinutes());
export const sameDay = (a: Date, b: Date) => a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
/** first day of the week of a date (start: 0 Sunday, 1 Monday) */
export const weekStart = (d: Date, start = 1) => addDays(midnight(d), -((d.getDay() - start + 7) % 7));
/** ISO week number */
export function weekNumber(d: Date): number {
  const t = new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()));
  t.setUTCDate(t.getUTCDate() + 4 - (t.getUTCDay() || 7));
  return Math.ceil(((t.getTime() - Date.UTC(t.getUTCFullYear(), 0, 1)) / 864e5 + 1) / 7);
}
/** whole days are stored at midnight UTC: the same day in local time, and back */
export const fromUtcDay = (t: number) => {
  const d = date(t);
  return new Date(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate());
};
export const toUtcDay = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()) / 1000;

export const isoDay = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
export const isoTime = (d: Date) => `${pad(d.getHours())}:${pad(d.getMinutes())}`;
export function fromIso(day: string, time = "00:00"): Date {
  const [y, m, d] = day.split("-").map(Number);
  const [h, n] = time.split(":").map(Number);
  return new Date(y, m - 1, d, h || 0, n || 0);
}

export const hm = (t: number) => date(t).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" });
export const longDay = (d: Date) => d.toLocaleDateString(locale(), { weekday: "long", day: "numeric", month: "long", year: "numeric" });

/** For the lists: time today, "Hier", weekday this week, then the date. */
export function shortDate(t: number, now = new Date()): string {
  if (!t) return "";
  const d = date(t);
  const days = Math.round((midnight(now).getTime() - midnight(d).getTime()) / 864e5);
  if (days === 0) return hm(t);
  if (days === 1) return tr("Hier");
  if (days > 1 && days < 7) return d.toLocaleDateString(locale(), { weekday: "short", hour: "2-digit", minute: "2-digit" });
  if (d.getFullYear() === now.getFullYear()) return d.toLocaleDateString(locale(), { day: "numeric", month: "short" });
  return d.toLocaleDateString(locale(), { day: "2-digit", month: "2-digit", year: "numeric" });
}
export const fullDate = (t: number) =>
  t ? date(t).toLocaleString(locale(), { weekday: "short", day: "numeric", month: "long", year: "numeric", hour: "2-digit", minute: "2-digit" }) : "";
/** A date to come: "aujourd'hui 18:00", "demain 08:00", "lun. 4 mai 08:00" */
export function soon(t: number, now = new Date()): string {
  const d = date(t);
  const days = Math.round((midnight(d).getTime() - midnight(now).getTime()) / 864e5);
  const day = days === 0 ? tr("aujourd'hui") : days === 1 ? tr("demain") : d.toLocaleDateString(locale(), { weekday: "short", day: "numeric", month: "short" });
  return `${day} ${hm(t)}`;
}
/** Title of the group of a message in a list sorted by date. */
export function dateGroup(t: number, now = new Date()): string {
  const days = Math.round((midnight(now).getTime() - midnight(date(t)).getTime()) / 864e5);
  if (days < 0) return tr("À venir");
  if (days === 0) return tr("Aujourd'hui");
  if (days === 1) return tr("Hier");
  const wk = weekStart(now);
  if (date(t) >= wk) return tr("Cette semaine");
  if (date(t) >= addDays(wk, -7)) return tr("La semaine dernière");
  if (date(t) >= new Date(now.getFullYear(), now.getMonth(), 1)) return tr("Ce mois-ci");
  return date(t).toLocaleDateString(locale(), { month: "long", year: "numeric" });
}
export function size(n: number): string {
  const u = i18n.lang === "en" ? ["B", "KB", "MB", "GB"] : ["o", "Ko", "Mo", "Go"];
  let i = 0;
  while (n >= 1024 && i < 3) {
    n /= 1024;
    i++;
  }
  return `${n.toLocaleString(locale(), { maximumFractionDigits: i > 1 ? 1 : 0 })} ${u[i]}`;
}

// ---- free text

const WEEK = [
  ["dimanche", "dim", "sunday", "sun"],
  ["lundi", "lun", "monday", "mon"],
  ["mardi", "mar", "tuesday", "tue"],
  ["mercredi", "mer", "wednesday", "wed"],
  ["jeudi", "jeu", "thursday", "thu"],
  ["vendredi", "ven", "friday", "fri"],
  ["samedi", "sam", "saturday", "sat"],
];
const MONTHS = [
  ["janvier", "january", "jan"],
  ["février", "fevrier", "february", "feb"],
  ["mars", "march"],
  ["avril", "april", "apr"],
  ["mai", "may"],
  ["juin", "june", "jun"],
  ["juillet", "july", "jul"],
  ["août", "aout", "august", "aug"],
  ["septembre", "september", "sept", "sep"],
  ["octobre", "october", "oct"],
  ["novembre", "november", "nov"],
  ["décembre", "decembre", "december", "dec"],
];
const alt = (l: string[][]) => l.flat().sort((a, b) => b.length - a.length).join("|");
// \b does not know accents
const B = "(?<![\\p{L}\\d])";
const E = "(?![\\p{L}\\d])";

export interface Found {
  start: Date;
  /** a time was given (otherwise: the whole day) */
  timed: boolean;
  /** minutes, when a duration or an end was given */
  length: number;
  /** what remains of the text: the title */
  rest: string;
}

/** Finds a date in a text. null when there is none. */
export function findDate(text: string, now = new Date()): Found | null {
  let s = ` ${text} `;
  let day: Date | null = null;
  let h = -1;
  let m = 0;
  let length = 0;
  const take = (re: string, f: (g: RegExpMatchArray) => boolean | void) => {
    const x = s.match(new RegExp(re, "iu"));
    if (x && f(x) !== false) s = s.replace(x[0], " ");
    return !!x;
  };

  let exact: Date | null = null;
  take(`${B}(?:dans|in)\\s+(\\d+)\\s*(minutes?|mins?|heures?|hours?|h|jours?|days?|j|semaines?|weeks?|mois|months?)${E}`, (g) => {
    const n = Number(g[1]);
    const u = g[2].toLowerCase();
    if (/^(min)/.test(u)) exact = new Date(now.getTime() + n * 60000);
    else if (/^h/.test(u)) exact = new Date(now.getTime() + n * 3600000);
    else if (/^(j|d)/.test(u)) day = addDays(midnight(now), n);
    else if (/^(s|w)/.test(u)) day = addDays(midnight(now), n * 7);
    else day = new Date(now.getFullYear(), now.getMonth() + n, now.getDate());
  });
  if (exact) return { start: exact, timed: true, length: 0, rest: tidy(s) };

  take(`${B}(?:pendant|durée|for|pour)\\s+(\\d+)\\s*(?:(h)(\\d{2})?|(min)(?:utes?)?|(heures?|hours?))${E}`, (g) => {
    length = g[4] ? Number(g[1]) : Number(g[1]) * 60 + Number(g[3] || 0);
  });

  if (!take(`${B}(après-demain|apres-demain|day after tomorrow)${E}`, () => void (day = addDays(midnight(now), 2))))
    if (!take(`${B}(demain|tomorrow)${E}`, () => void (day = addDays(midnight(now), 1))))
      if (!take(`${B}(aujourd[’']hui|today)${E}`, () => void (day = midnight(now))))
        take(`${B}(ce soir|tonight)${E}`, () => {
          day = midnight(now);
          h = 19;
        });
  if (!day) take(`${B}(\\d{4})-(\\d{1,2})-(\\d{1,2})${E}`, (g) => void (day = new Date(+g[1], +g[2] - 1, +g[3])));
  if (!day)
    take(`${B}(?:le\\s+)?(\\d{1,2})/(\\d{1,2})(?:/(\\d{4}|\\d{2}))?${E}`, (g) => {
      if (+g[1] > 31 || +g[2] > 12 || !+g[1] || !+g[2]) return false;
      const y = g[3] ? (g[3].length === 2 ? 2000 + +g[3] : +g[3]) : now.getFullYear();
      day = new Date(y, +g[2] - 1, +g[1]);
      if (!g[3] && day < midnight(now)) day = new Date(y + 1, +g[2] - 1, +g[1]);
    });
  if (!day) {
    const month = (name: string) => MONTHS.findIndex((l) => l.includes(name.toLowerCase()));
    const set = (d: number, mo: number, y?: string) => {
      day = new Date(y ? +y : now.getFullYear(), mo, d);
      if (!y && day < midnight(now)) day = new Date(now.getFullYear() + 1, mo, d);
    };
    const w = `(?:(?:${alt(WEEK)})\\s+)?`;
    if (!take(`${B}${w}(?:le\\s+)?(\\d{1,2})(?:er|st|nd|rd|th)?\\s+(?:of\\s+)?(${alt(MONTHS)})(?:\\s+(\\d{4}))?${E}`, (g) => set(+g[1], month(g[2]), g[3])))
      take(`${B}${w}(${alt(MONTHS)})\\s+(\\d{1,2})(?:st|nd|rd|th)?(?:,?\\s+(\\d{4}))?${E}`, (g) => set(+g[2], month(g[1]), g[3]));
  }
  if (!day)
    take(`${B}(?:(?:on|next|ce|le)\\s+)?(${alt(WEEK)})(\\s+(?:prochain|en huit))?${E}`, (g) => {
      // "mar", "sun", "sat"… alone are too often words: only with something after or before
      const n = WEEK.findIndex((l) => l.includes(g[1].toLowerCase()));
      let d = (n - now.getDay() + 7) % 7 || 7;
      if (g[2] && /huit/.test(g[2])) d += 7;
      day = addDays(midnight(now), d);
    });

  const T = "(\\d{1,2})\\s*(?:h|:)\\s*(\\d{2})?\\s*(am|pm)?|(\\d{1,2})\\s*(am|pm)";
  const read = (g: RegExpMatchArray, i: number): [number, number] => {
    let a = Number(g[i] ?? g[i + 3]);
    const b = Number(g[i + 1] ?? 0);
    const ap = (g[i + 2] ?? g[i + 4] ?? "").toLowerCase();
    if (ap === "pm" && a < 12) a += 12;
    if (ap === "am" && a === 12) a = 0;
    return [a, b];
  };
  const ok = ([a, b]: [number, number]) => a < 24 && b < 60;
  if (
    !take(`${B}(?:de|from)?\\s*(?:${T})\\s*(?:-|–|à|to)\\s*(?:${T})${E}`, (g) => {
      const a = read(g, 1);
      const b = read(g, 6);
      if (!ok(a) || !ok(b)) return false;
      [h, m] = a;
      const l = b[0] * 60 + b[1] - h * 60 - m;
      length = l > 0 ? l : l + 1440;
    }) || h < 0
  )
    if (
      !take(`${B}(?:à|a|at|vers|@)?\\s*(?:${T})${E}`, (g) => {
        const a = read(g, 1);
        if (!ok(a)) return false;
        [h, m] = a;
      })
    )
      if (!take(`${B}(?:à\\s+)?(midi|noon)${E}`, () => void (h = 12)))
        if (!take(`${B}(?:à\\s+)?(matin|morning)${E}`, () => void (h = 8))) if (!take(`${B}(après-midi|afternoon)${E}`, () => void (h = 14))) take(`${B}(soir|evening)${E}`, () => void (h = 19));

  if (!day && h < 0) return null;
  let start = day ? new Date(day) : midnight(now);
  if (h >= 0) {
    start.setHours(h, m);
    // "9h" said at 15h means tomorrow
    if (!day && start <= now) start = addDays(start, 1);
  }
  return { start, timed: h >= 0, length, rest: tidy(s) };
}

const tidy = (s: string) =>
  s
    .replace(/\s+/g, " ")
    .replace(/^[\s,;:-]+|[\s,;:-]+$/g, "")
    .trim();

/** "Déjeuner avec Paul demain 12h30 @ Lyon" → event (the place follows "@" or "lieu:"). */
export function quickEvent(text: string, now = new Date()) {
  let location = "";
  const t = text.replace(/\s(?:@\s*|lieu\s*:\s*|place\s*:\s*)([^\d\s][^,;]*)$/iu, (_, p) => {
    location = p.trim();
    return "";
  });
  const f = findDate(t, now);
  if (!f) return null;
  return { title: f.rest || tr("Sans titre"), location, start: f.start, allday: !f.timed, length: f.length || (f.timed ? 60 : 1440) };
}

/** Choices offered to postpone a message or a sending. */
export function later(now = new Date()): { label: string; at: Date }[] {
  const at = (d: Date, h: number, m = 0) => new Date(d.getFullYear(), d.getMonth(), d.getDate(), h, m);
  const out: { label: string; at: Date }[] = [{ label: tr("Dans 1 heure"), at: new Date(now.getTime() + 3600000) }];
  if (now.getHours() < 17) out.push({ label: tr("Ce soir"), at: at(now, 18) });
  out.push({ label: tr("Demain matin"), at: at(addDays(now, 1), 8) });
  out.push({ label: tr("Demain après-midi"), at: at(addDays(now, 1), 14) });
  if (now.getDay() >= 1 && now.getDay() < 5) out.push({ label: tr("Ce week-end"), at: at(addDays(now, 6 - now.getDay()), 9) });
  out.push({ label: tr("Lundi matin"), at: at(addDays(now, ((1 - now.getDay() + 7) % 7) || 7), 8) });
  out.push({ label: tr("Dans un mois"), at: at(new Date(now.getFullYear(), now.getMonth() + 1, now.getDate()), 8) });
  return out;
}
