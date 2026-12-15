// Calendar state shared by the view, the side panel and the dialogs.
import { api, type CalEvent } from "./api";
import { app } from "./app.svelte";
import { tr } from "./i18n.svelte";
import { midnight } from "./when";

class Calendar {
  day = $state(midnight(new Date()));

  /** Moves or stretches an event (seconds); for a series, asks which part. */
  async shift(e: CalEvent, start: number, end: number) {
    let at = 0;
    let ev = $state.snapshot(e) as CalEvent;
    if (e.recurrence) {
      const n = await app.choose(tr("« {name} » se répète.", { name: e.title }), [tr("Cette date seulement"), tr("Toute la série")]);
      if (n === null) return;
      if (n === 0) at = e.recurrence;
      else {
        const main = await app.run(() => api.event(e.id));
        if (!main) return;
        ev = main;
      }
    }
    ev.start += start;
    ev.end += end;
    const notify = await askNotify(ev);
    if (notify === null) return;
    await app.run(() => api.eventSave(ev, at, notify));
  }
}
export const calendar = new Calendar();

/** Opens an event; one date of a series or the whole of it. */
export async function openEvent(e: CalEvent) {
  if (!e.recurrence) return void (app.eventDlg = { event: $state.snapshot(e) as CalEvent, at: 0 });
  const n = await app.choose(tr("« {name} » se répète.", { name: e.title }), [tr("Cette date seulement"), tr("Toute la série")]);
  if (n === 0) app.eventDlg = { event: $state.snapshot(e) as CalEvent, at: e.recurrence };
  if (n === 1) {
    const main = await app.run(() => api.event(e.id));
    if (main) app.eventDlg = { event: main, at: 0 };
  }
}
/** Am I the one who invites? */
export const organizer = (e: CalEvent) => !e.organizer.addr || app.accounts.some((a) => a.email.toLowerCase() === e.organizer.addr.toLowerCase());

/** Should the guests be told? null: give up. */
export async function askNotify(e: CalEvent): Promise<boolean | null> {
  if (!e.attendees.length || !organizer(e)) return false;
  const n = await app.choose(tr("Prévenir les {n} invité(s) par courriel ?", { n: e.attendees.length }), [tr("Envoyer l'invitation"), tr("Ne pas envoyer")]);
  return n === null ? null : n === 0;
}
