<script lang="ts">
  // An event or a task.
  import { untrack } from "svelte";
  import { api, type CalEvent } from "./api";
  import AddrInput from "./AddrInput.svelte";
  import { validAddr } from "./addrs";
  import { app } from "./app.svelte";
  import { askNotify, organizer } from "./calendar.svelte";
  import { tr } from "./i18n.svelte";
  import Modal from "./Modal.svelte";
  import { addDays, date, fromIso, fromUtcDay, hm, isoDay, isoTime, toUtcDay, unix } from "./when";

  const { event, at } = untrack(() => app.eventDlg!);
  let e: CalEvent = $state(structuredClone($state.snapshot(event)) as CalEvent);
  const readonly = $derived(app.cals.find((c) => c.id === e.cal_id)?.readonly ?? false);
  const cals = $derived(app.eventCals.filter((c) => !e.todo || c.comps.includes("VTODO")));

  const s = untrack(() => (e.start ? (e.allday ? fromUtcDay(e.start) : date(e.start)) : new Date()));
  const f = untrack(() => (e.end ? (e.allday ? (e.todo ? fromUtcDay(e.end) : addDays(fromUtcDay(e.end), -1)) : date(e.end)) : null));
  let day = $state(isoDay(s));
  let time = $state(isoTime(s));
  let endDay = $state(f ? isoDay(f) : untrack(() => (e.todo ? "" : isoDay(s))));
  let endTime = $state(f && !untrack(() => e.allday) ? isoTime(f) : "");
  let guests: string[] = $state(untrack(() => e.attendees.map((a) => (a.name ? `${a.name} <${a.email}>` : a.email))));

  // the end follows the start
  let length = untrack(() => (f ? f.getTime() - s.getTime() : 3600000));
  function moved() {
    if (e.todo || !day) return;
    const n = new Date(fromIso(day, e.allday ? "00:00" : time).getTime() + length);
    endDay = isoDay(n);
    if (!e.allday) endTime = isoTime(n);
  }
  function ended() {
    if (!e.todo && day && endDay) length = Math.max(0, fromIso(endDay, e.allday ? "00:00" : endTime).getTime() - fromIso(day, e.allday ? "00:00" : time).getTime());
  }

  const REM = [-1, 0, 5, 10, 15, 30, 60, 120, 1440, 2880, 10080];
  const remLabel = (m: number) => (m < 0 ? tr("Aucun rappel") : m === 0 ? tr("À l'heure") : m < 60 ? tr("{n} minutes avant", { n: m }) : m < 1440 ? tr("{n} heure(s) avant", { n: m / 60 }) : tr("{n} jour(s) avant", { n: m / 1440 }));
  // a rule written by another program stays as it is
  const parts = untrack(() => Object.fromEntries(e.rrule.split(";").filter(Boolean).map((x) => x.split("=") as [string, string])));
  const simple = Object.keys(parts).every((k) => ["FREQ", "INTERVAL", "UNTIL", "COUNT", "WKST"].includes(k)) || (parts.BYDAY === "MO,TU,WE,TH,FR" && !parts.BYMONTHDAY);
  let freq = $state(!parts.FREQ ? "" : !simple ? "keep" : parts.BYDAY ? "WORK" : parts.FREQ);
  let every = $state(Number(parts.INTERVAL || 1));
  let until = $state(parts.UNTIL ? `${parts.UNTIL.slice(0, 4)}-${parts.UNTIL.slice(4, 6)}-${parts.UNTIL.slice(6, 8)}` : "");
  function rrule(): string {
    if (freq === "keep") return e.rrule;
    if (!freq) return "";
    const end = until ? `;UNTIL=${new Date(fromIso(until, "23:59")).toISOString().replace(/[-:]|\.\d+/g, "")}` : parts.COUNT ? `;COUNT=${parts.COUNT}` : "";
    return (freq === "WORK" ? "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR" : `FREQ=${freq}`) + (every > 1 ? `;INTERVAL=${every}` : "") + end;
  }

  // ---- what else happens that day
  let same: CalEvent[] = $state([]);
  $effect(() => {
    if (e.todo || !day) return;
    const a = fromIso(day);
    api.events(unix(a), unix(addDays(a, 1))).then((l) => (same = l.filter((x) => x.id !== e.id)), () => {});
  });
  const clash = $derived(e.allday || e.todo || !endTime ? [] : same.filter((x) => !x.allday && x.start < unix(fromIso(endDay, endTime)) && x.end > unix(fromIso(day, time))));

  let busy = $state(false);
  async function save() {
    if (!e.title.trim()) return void app.toast(tr("Donnez un titre."), true);
    const n = $state.snapshot(e) as CalEvent;
    if (n.todo) {
      n.allday = !endTime;
      n.end = endDay ? (endTime ? unix(fromIso(endDay, endTime)) : toUtcDay(fromIso(endDay))) : 0;
      n.start = 0;
    } else {
      n.start = e.allday ? toUtcDay(fromIso(day)) : unix(fromIso(day, time));
      n.end = e.allday ? toUtcDay(fromIso(endDay)) + 86400 : unix(fromIso(endDay, endTime));
      if (n.end < n.start) return void app.toast(tr("La fin est avant le début."), true);
    }
    n.rrule = rrule();
    const bad = guests.filter((g) => !validAddr(g));
    if (bad.length) return void app.toast(tr("Adresse incorrecte : {list}", { list: bad.join(", ") }), true);
    n.attendees = guests.map((g) => {
      const email = validAddr(g)!;
      return n.attendees.find((a) => a.email.toLowerCase() === email.toLowerCase()) ?? { name: g.includes("<") ? g.split("<")[0].replace(/"/g, "").trim() : "", email, status: "NEEDS-ACTION" };
    });
    const notify = await askNotify(n);
    if (notify === null) return;
    busy = true;
    const ok = await app.run(() => api.eventSave(n, at, notify));
    busy = false;
    if (ok !== undefined) app.eventDlg = null;
  }
  async function remove() {
    const n = e.attendees.length && organizer(e) ? await app.choose(tr("Supprimer « {name} » ?", { name: e.title }), [tr("Supprimer et prévenir les invités"), tr("Supprimer sans prévenir")]) : (await app.confirm(tr("Supprimer « {name} » ?", { name: e.title }))) ? 1 : null;
    if (n === null) return;
    if (await app.run(async () => (await api.eventDelete(e.id, at, n === 0), true))) app.eventDlg = null;
  }
  const PART: Record<string, () => string> = { ACCEPTED: () => tr("accepté"), DECLINED: () => tr("refusé"), TENTATIVE: () => tr("peut-être"), "NEEDS-ACTION": () => tr("sans réponse") };
</script>

<Modal title={e.todo ? (e.id ? tr("Tâche") : tr("Nouvelle tâche")) : e.id ? (at ? tr("Événement (cette date)") : tr("Événement")) : tr("Nouvel événement")} onclose={() => (app.eventDlg = null)} width="600px">
  <fieldset disabled={readonly || busy} class="f">
    <!-- svelte-ignore a11y_autofocus -->
    <input class="title" bind:value={e.title} placeholder={tr("Titre")} autofocus onkeydown={(k) => k.key === "Enter" && save()} />
    <div class="g">
      {#if e.todo}
        <span>{tr("Échéance")}</span>
        <div class="r"><input type="date" bind:value={endDay} /><input type="time" bind:value={endTime} disabled={!endDay} />
          <label><input type="checkbox" checked={e.completed > 0} onchange={(x) => { e.completed = x.currentTarget.checked ? unix(new Date()) : 0; e.percent = e.completed ? 100 : 0; }} /> {tr("Terminée")}</label></div>
        <span>{tr("Priorité")}</span>
        <select bind:value={e.priority}><option value={0}>{tr("Normale")}</option><option value={1}>{tr("Haute")}</option><option value={9}>{tr("Basse")}</option></select>
      {:else}
        <span>{tr("Début")}</span>
        <div class="r"><input type="date" bind:value={day} onchange={moved} />{#if !e.allday}<input type="time" bind:value={time} onchange={moved} />{/if}
          <label><input type="checkbox" bind:checked={e.allday} onchange={() => { if (!e.allday && !endTime) { time = "09:00"; endTime = "10:00"; } ended(); }} /> {tr("Journée entière")}</label></div>
        <span>{tr("Fin")}</span>
        <div class="r"><input type="date" bind:value={endDay} min={day} onchange={ended} />{#if !e.allday}<input type="time" bind:value={endTime} onchange={ended} />{/if}
          {#if clash.length}<span class="warn">⚠ {tr("En même temps : {list}", { list: clash.map((x) => `${x.title} (${hm(x.start)})`).join(", ") })}</span>{/if}</div>
        <span>{tr("Lieu")}</span>
        <input bind:value={e.location} placeholder={tr("Adresse, salle ou lien de visioconférence")} />
      {/if}
      <span>{tr("Agenda")}</span>
      <select bind:value={e.cal_id}>{#each cals as c (c.id)}<option value={c.id}>{c.name}</option>{/each}{#if !cals.some((c) => c.id === e.cal_id)}<option value={e.cal_id}>{app.cals.find((c) => c.id === e.cal_id)?.name}</option>{/if}</select>
      {#if !at}
        <span>{tr("Répétition")}</span>
        <div class="r">
          <select bind:value={freq}>
            <option value="">{tr("Jamais")}</option><option value="DAILY">{tr("Tous les jours")}</option><option value="WORK">{tr("Du lundi au vendredi")}</option><option value="WEEKLY">{tr("Toutes les semaines")}</option><option value="MONTHLY">{tr("Tous les mois")}</option><option value="YEARLY">{tr("Tous les ans")}</option>
            {#if !simple}<option value="keep">{tr("Règle particulière")}</option>{/if}
          </select>
          {#if freq && freq !== "keep"}{#if freq !== "WORK"}<label>{tr("intervalle")} <input class="num" type="number" min="1" max="99" bind:value={every} /></label>{/if}<label>{tr("jusqu'au")} <input type="date" bind:value={until} min={day} /></label>{/if}
        </div>
      {/if}
      <span>{tr("Rappel")}</span>
      <select value={e.reminders[0] ?? -1} onchange={(x) => { const v = Number(x.currentTarget.value); e.reminders = v < 0 ? [] : [v]; }}>
        {#each [...new Set([...REM, ...e.reminders])].sort((a, b) => a - b) as m (m)}<option value={m}>{remLabel(m)}</option>{/each}
      </select>
      {#if !e.todo}
        <span>{tr("Invités")}</span>
        <AddrInput bind:list={guests} label={tr("Invités")} />
        {#if e.attendees.some((a) => a.status)}<span></span><div class="muted">{e.attendees.map((a) => `${a.name || a.email} : ${PART[a.status]?.() ?? tr("sans réponse")}`).join(" · ")}</div>{/if}
      {/if}
      <span class="top">{tr("Notes")}</span>
      <textarea rows="5" bind:value={e.description}></textarea>
    </div>
  </fieldset>
  {#if readonly}<p class="muted">{tr("Cet agenda est en lecture seule.")}</p>{/if}
  {#snippet actions()}
    {#if e.id && !readonly}<button onclick={remove}>{tr("Supprimer")}</button>{/if}
    {#if /https?:\/\/\S+/.test(`${e.location} ${e.url} ${e.description}`)}<button onclick={() => app.openLink(`${e.location} ${e.url} ${e.description}`.match(/https?:\/\/[^\s<>"]+/)![0])}>{tr("Rejoindre / ouvrir le lien")}</button>{/if}
    {#if !readonly}<button class="primary" onclick={save} disabled={busy}>{tr("Enregistrer")}</button>{/if}
    <button onclick={() => (app.eventDlg = null)}>{tr("Fermer")}</button>
  {/snippet}
</Modal>

<style>
  .f { border: none; padding: 0; margin: 0; min-width: 0; }
  .title { width: 100%; box-sizing: border-box; font-size: 16px; padding: 6px 8px; margin-bottom: 10px; }
  .g { display: grid; grid-template-columns: 80px 1fr; gap: 7px 10px; align-items: center; }
  .g > span { text-align: right; color: var(--muted); font-size: 12px; }
  .g > .top { align-self: start; padding-top: 4px; }
  .r { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .r label { display: flex; align-items: center; gap: 5px; }
  .num { width: 50px; }
  textarea { font: inherit; resize: vertical; }
  .warn { color: var(--danger); font-size: 12px; }
</style>
