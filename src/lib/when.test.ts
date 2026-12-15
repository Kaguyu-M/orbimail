import { describe, expect, it } from "vitest";
import { findDate, fromUtcDay, isoDay, isoTime, quickEvent, toUtcDay, weekNumber } from "./when";

// Wednesday 14 January 2026, 10:30
const now = new Date(2026, 0, 14, 10, 30);
const f = (s: string) => {
  const r = findDate(s, now);
  return r ? `${isoDay(r.start)} ${r.timed ? isoTime(r.start) : "-"} ${r.length} ${r.rest}` : null;
};

describe("dates typed by the user", () => {
  it.each([
    ["demain 14h", "2026-01-15 14:00 0 "],
    ["Déjeuner avec Paul demain à 12h30", "2026-01-15 12:30 0 Déjeuner avec Paul"],
    ["Réunion lundi de 9h à 10h30", "2026-01-19 09:00 90 Réunion"],
    ["Dentiste le 3 mars 8h15", "2026-03-03 08:15 0 Dentiste"],
    ["Vacances 24/12", "2026-12-24 - 0 Vacances"],
    ["Bilan 05/01", "2027-01-05 - 0 Bilan"],
    ["Lunch tomorrow at 1pm", "2026-01-15 13:00 0 Lunch"],
    ["dans 2 heures", "2026-01-14 12:30 0 "],
    ["dans 3 jours", "2026-01-17 - 0 "],
    ["9h", "2026-01-15 09:00 0 "],
    ["18h", "2026-01-14 18:00 0 "],
    ["Appel vendredi 16h pendant 2h", "2026-01-16 16:00 120 Appel"],
    ["ce soir", "2026-01-14 19:00 0 "],
    ["Facture n° 45 à payer", null],
    ["Maison de Marie", null],
  ])("%s", (s, r) => expect(f(s)).toBe(r));

  it("keeps the place apart", () => {
    const e = quickEvent("Déjeuner demain 12h30 @ Café de la Paix", now)!;
    expect([e.title, e.location, e.length, e.allday]).toEqual(["Déjeuner", "Café de la Paix", 60, false]);
  });

  it("whole days survive the time zone", () => {
    const d = new Date(2026, 6, 14);
    expect(isoDay(fromUtcDay(toUtcDay(d)))).toBe("2026-07-14");
    expect(weekNumber(new Date(2026, 11, 31))).toBe(53);
    expect(weekNumber(new Date(2027, 0, 4))).toBe(1);
  });
});
