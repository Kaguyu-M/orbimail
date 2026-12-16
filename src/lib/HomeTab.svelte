<script lang="ts">
  // Home: the day at a glance.
  import { api, showAddr, type CalEvent, type MsgRow } from "./api";
  import { app } from "./app.svelte";
  import { openEvent } from "./calendar.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import Logo from "./Logo.svelte";
  import { mail } from "./mail.svelte";
  import { addDays, date, fromUtcDay, hm, longDay, midnight, sameDay, shortDate, unix } from "./when";

  let find = $state("");
  let events: CalEvent[] = $state([]);
  let tasks: CalEvent[] = $state([]);
  let unread: MsgRow[] = $state([]);
  let waiting: MsgRow[] = $state([]);
  $effect(() => {
    void app.calTick;
    const a = midnight(new Date());
    api.events(unix(a), unix(addDays(a, 2))).then((l) => (events = l.filter((e) => e.allday || e.end * 1000 > Date.now()).slice(0, 8)), () => {});
    api.tasks().then((l) => (tasks = l.filter((t) => !t.completed && t.end && t.end < unix(addDays(a, 1))).sort((x, y) => x.end - y.end).slice(0, 8)), () => {});
  });
  $effect(() => {
    void app.mailTick;
    const profile = app.prefs.profile || undefined;
    api.list({ view: "inbox", unread_only: true, limit: 6, profile }).then((r) => (unread = r.rows), () => {});
    api.list({ view: "watching", limit: 6, profile }).then((r) => (waiting = r.rows), () => {});
  });
  const day = (e: CalEvent) => (sameDay(e.allday ? fromUtcDay(e.start) : date(e.start), new Date()) ? "" : tr("demain") + " ") + (e.allday ? tr("Journée") : hm(e.start));
</script>

<div class="home">
  <div class="card">
    <div class="brand"><Logo size={72} /><div><div class="name">Orbimail</div><div class="muted">{longDay(new Date())}</div></div></div>
    {#if !app.mailAccounts.length}
      <p class="hello">{tr("Bienvenue ! Ajoutez une adresse pour commencer : Orbimail trouve seul les réglages de la plupart des fournisseurs.")}</p>
      <div class="big"><button class="primary" onclick={() => (app.accountDlg = {})}><Icon name="plus" size={18} /> {tr("Ajouter un compte")}</button><button onclick={() => app.importDialog()}><Icon name="download" size={22} /> {tr("Importer des fichiers")}</button><button onclick={() => (app.migrate = {})}><Icon name="download" size={22} /> {tr("Venir de Thunderbird ou d'Outlook")}</button></div>
    {:else}
      <div class="big">
        <button onclick={() => app.compose()}><Icon name="compose" size={24} /> {tr("Nouveau message")}</button>
        <button onclick={() => app.newEvent()}><Icon name="calendar" size={24} /> {tr("Nouvel événement")}</button>
        <button onclick={() => app.newTask()}><Icon name="task" size={24} /> {tr("Nouvelle tâche")}</button>
      </div>
      <form onsubmit={(e) => { e.preventDefault(); if (find.trim()) mail.find(find.trim()); }}><Icon name="search" /><input bind:value={find} placeholder={tr("Rechercher dans tout le courrier")} /></form>
    {/if}
    <div class="cols">
      <section><h3><button onclick={() => app.open("calendar")}>{tr("Agenda")}</button></h3>
        {#each events as e (`${e.id}-${e.start}`)}<button class="l" onclick={() => openEvent(e)}><i style:background={app.cals.find((c) => c.id === e.cal_id)?.color}></i><span class="w">{day(e)}</span><span class="t">{e.title}</span></button>{:else}<p class="muted">{tr("Rien de prévu aujourd'hui ni demain.")}</p>{/each}</section>
      <section><h3><button onclick={() => app.open("tasks")}>{tr("Tâches du jour")}</button></h3>
        {#each tasks as t (t.id)}<button class="l" onclick={() => (app.eventDlg = { event: $state.snapshot(t) as CalEvent, at: 0 })}><i style:background={app.cals.find((c) => c.id === t.cal_id)?.color}></i><span class="t">{t.title}</span></button>{:else}<p class="muted">{tr("Aucune tâche pour aujourd'hui.")}</p>{/each}</section>
      {#if app.mailAccounts.length}
        <section><h3><button onclick={() => mail.goView("unread")}>{tr("Non lus")} {app.unread ? `(${app.unread})` : ""}</button></h3>
          {#each unread as m (m.id)}<button class="l" onclick={() => app.openMessage(m.id, m.subject)}><b>{showAddr(m.from)}</b><span class="t">{m.subject || tr("(sans objet)")}</span><span class="w">{shortDate(m.date)}</span></button>{:else}<p class="muted">{tr("Tout est lu.")}</p>{/each}</section>
        <section><h3><button onclick={() => mail.goView("watching")}>{tr("En attente de réponse")}</button></h3>
          {#each waiting as m (m.id)}<button class="l" onclick={() => app.openMessage(m.id, m.subject)}><b>{m.to.map(showAddr).join(", ")}</b><span class="t">{m.subject || tr("(sans objet)")}</span></button>{:else}<p class="muted">{tr("Personne ne vous fait attendre.")}</p>{/each}</section>
      {/if}
    </div>
  </div>
</div>

<style>
  .home { position: absolute; inset: 0; overflow: auto; background: var(--home-bg); display: flex; align-items: flex-start; justify-content: center; padding: 4vh 20px; }
  .card { width: 820px; max-width: 100%; background: var(--panel); border: 1px solid var(--chrome-border); padding: 24px 30px; box-sizing: border-box; box-shadow: 0 2px 10px var(--shadow); }
  .brand { display: flex; gap: 16px; align-items: center; justify-content: center; }
  .name { font-size: 30px; font-weight: 300; color: var(--brand); }
  .brand .muted::first-letter { text-transform: uppercase; }
  .hello { text-align: center; margin: 18px auto 0; max-width: 460px; }
  .big { display: flex; gap: 10px; justify-content: center; margin: 20px 0 12px; flex-wrap: wrap; }
  .big button { display: flex; gap: 9px; align-items: center; padding: 9px 18px; }
  form { display: flex; gap: 8px; align-items: center; max-width: 520px; margin: 0 auto 8px; padding: 0 8px; border: 1px solid var(--chrome-border-dark); background: var(--input-bg); }
  form input { flex: 1; border: none !important; outline: none; background: none; padding: 6px 0; box-shadow: none !important; }
  .cols { display: grid; grid-template-columns: 1fr 1fr; gap: 14px 28px; margin-top: 18px; }
  section { min-width: 0; }
  h3 { margin: 0 0 3px; font-size: 13px; border-bottom: 1px solid var(--chrome-border); }
  h3 button { border: none; background: none; padding: 2px 0; font-weight: 600; color: var(--brand); }
  h3 button:hover { text-decoration: underline; background: none; }
  .l { display: flex; gap: 7px; align-items: center; width: 100%; border: none; background: none; border-radius: 0; padding: 3px 2px; text-align: left; white-space: nowrap; }
  .l:hover { background: var(--hover); }
  .l i { width: 4px; height: 14px; border-radius: 2px; flex: 0 0 auto; }
  .l b { max-width: 130px; overflow: hidden; text-overflow: ellipsis; font-weight: 600; flex: 0 0 auto; }
  .t { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .w { color: var(--muted); font-size: 12px; }
  p { margin: 4px 2px; }
</style>
