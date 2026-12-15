<script lang="ts">
  import { api, type CalEvent } from "./api";
  import { app } from "./app.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { addDays, date, findDate, fromUtcDay, hm, midnight, shortDate, toUtcDay, unix } from "./when";
  import { locale } from "./i18n.svelte";

  let list: CalEvent[] = $state([]);
  let text = $state("");
  let done = $state(false);
  $effect(() => {
    void app.calTick;
    api.tasks().then((l) => (list = l), () => {});
  });
  const due = (t: CalEvent) => (t.end ? (t.allday ? fromUtcDay(t.end) : date(t.end)) : null);
  const rank = (t: CalEvent) => t.priority || 5;
  const groups = $derived.by(() => {
    const today = midnight(new Date());
    const g: Record<string, CalEvent[]> = {};
    const name = (t: CalEvent) => {
      const d = due(t);
      if (t.completed) return tr("Terminées");
      if (!d) return tr("Sans échéance");
      if (d < today && midnight(d) < today) return tr("En retard");
      if (d < addDays(today, 1)) return tr("Aujourd'hui");
      if (d < addDays(today, 2)) return tr("Demain");
      if (d < addDays(today, 8)) return tr("Cette semaine");
      return tr("Plus tard");
    };
    for (const t of list) if (done || !t.completed) (g[name(t)] ??= []).push(t);
    for (const l of Object.values(g)) l.sort((a, b) => (a.end || 9e12) - (b.end || 9e12) || rank(a) - rank(b) || a.title.localeCompare(b.title));
    return [tr("En retard"), tr("Aujourd'hui"), tr("Demain"), tr("Cette semaine"), tr("Plus tard"), tr("Sans échéance"), tr("Terminées")].filter((k) => g[k]).map((k) => ({ name: k, list: g[k] }));
  });
  async function add(e: Event) {
    e.preventDefault();
    const f = findDate(text);
    const title = (f ? f.rest : text).trim() || text.trim();
    const c = app.eventCals.find((x) => x.comps.includes("VTODO"));
    if (!title || !c) return;
    const prio = /(^|\s)!+(\s|$)/.test(title) ? 1 : 0;
    const t: Partial<CalEvent> = { priority: prio, allday: !!f && !f.timed, end: f ? (f.timed ? unix(f.start) : toUtcDay(f.start)) : 0, reminders: f?.timed ? [0] : [] };
    text = "";
    const { emptyEvent } = await import("./api");
    await app.run(() => api.eventSave({ ...emptyEvent(c.id), todo: true, title: title.replace(/(^|\s)!+(\s|$)/, " ").trim(), ...t }, 0, false));
  }
  async function toggle(t: CalEvent) {
    const n = $state.snapshot(t) as CalEvent;
    n.completed = t.completed ? 0 : unix(new Date());
    n.percent = n.completed ? 100 : 0;
    await app.run(() => api.eventSave(n, 0, false));
  }
  const when = (t: CalEvent) => {
    const d = due(t);
    return !d ? "" : t.allday ? d.toLocaleDateString(locale(), { weekday: "short", day: "numeric", month: "short" }) : `${shortDate(t.end).includes(":") ? "" : d.toLocaleDateString(locale(), { weekday: "short", day: "numeric", month: "short" }) + " "}${hm(t.end)}`;
  };
</script>

<div class="v">
  <div class="in">
    <form onsubmit={add}><Icon name="task" size={20} /><input bind:value={text} placeholder={tr("Nouvelle tâche : « Rappeler Paul demain 14h », « ! » pour une priorité haute")} /><button class="primary">{tr("Ajouter")}</button></form>
    <label class="d"><input type="checkbox" bind:checked={done} /> {tr("Afficher les tâches terminées")}</label>
    {#each groups as g (g.name)}
      <h3 class:late={g.name === tr("En retard")}>{g.name} <span class="muted">{g.list.length}</span></h3>
      {#each g.list as t (t.id)}
        <div class="t" class:done={t.completed > 0}>
          <input type="checkbox" checked={t.completed > 0} onchange={() => toggle(t)} aria-label={tr("Terminée")} />
          <button onclick={() => (app.eventDlg = { event: $state.snapshot(t) as CalEvent, at: 0 })}>
            <i style:background={app.cals.find((c) => c.id === t.cal_id)?.color}></i>{#if t.priority && t.priority < 5}<b class="p">!</b>{/if}<span class="n">{t.title}</span><span class="muted x">{t.description.split("\n")[0]}</span><span class="w">{when(t)}</span>
          </button>
        </div>
      {/each}
    {:else}<p class="muted">{tr("Rien à faire. Profitez-en !")}</p>{/each}
  </div>
</div>

<style>
  .v { position: absolute; inset: 0; overflow: auto; background: var(--panel); }
  .in { max-width: 860px; margin: 0 auto; padding: 18px 20px 40px; }
  form { display: flex; gap: 8px; align-items: center; }
  form input { flex: 1; padding: 6px 8px; }
  form button { padding: 5px 14px; }
  .d { display: flex; gap: 6px; align-items: center; margin: 8px 0 0 28px; font-size: 12px; color: var(--muted); }
  h3 { font-size: 13px; color: var(--brand); border-bottom: 1px solid var(--chrome-border); padding-bottom: 3px; margin: 16px 0 2px; }
  h3.late { color: var(--danger); }
  .t { display: flex; align-items: center; gap: 6px; border-bottom: 1px solid var(--row-border); }
  .t:hover { background: var(--hover); }
  .t button { flex: 1; min-width: 0; display: flex; gap: 8px; align-items: center; border: none; background: none; padding: 6px 4px; text-align: left; white-space: nowrap; }
  .t i { width: 4px; height: 14px; border-radius: 2px; flex: 0 0 auto; }
  .n { overflow: hidden; text-overflow: ellipsis; }
  .x { flex: 1; overflow: hidden; text-overflow: ellipsis; font-size: 12px; }
  .w { font-size: 12px; color: var(--accent); }
  .p { color: var(--danger); }
  .done .n { text-decoration: line-through; color: var(--muted); }
</style>
