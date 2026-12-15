<script lang="ts">
  import { untrack } from "svelte";
  import { api, type CalEvent } from "./api";
  import { app } from "./app.svelte";
  import { calendar, openEvent } from "./calendar.svelte";
  import { i18n, locale, tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { columns } from "./layout";
  import { addDays, date, fromUtcDay, hm, isoDay, longDay, midnight, quickEvent, sameDay, toUtcDay, unix, weekNumber, weekStart } from "./when";

  const H = 44; // height of an hour
  type View = "day" | "work" | "week" | "month" | "list";
  const view = $derived(app.prefs.calView as View);
  let events: CalEvent[] = $state([]);
  let find = $state("");
  let found: CalEvent[] | null = $state(null);
  let quick = $state("");
  let grid: HTMLDivElement | undefined = $state();
  let now = $state(new Date());
  $effect(() => {
    const i = setInterval(() => (now = new Date()), 60000);
    return () => clearInterval(i);
  });

  const start = $derived(
    view === "day" ? midnight(calendar.day)
    : view === "work" ? weekStart(calendar.day, 1)
    : view === "week" ? weekStart(calendar.day, app.prefs.week)
    : view === "month" ? weekStart(new Date(calendar.day.getFullYear(), calendar.day.getMonth(), 1), app.prefs.week)
    : midnight(calendar.day),
  );
  const count = $derived(view === "day" ? 1 : view === "work" ? 5 : view === "week" ? 7 : view === "month" ? 42 : 60);
  const days = $derived(Array.from({ length: count }, (_, i) => addDays(start, i)));

  let turn = 0;
  $effect(() => {
    void app.calTick;
    void app.cals;
    const a = unix(start) - 86400;
    const b = unix(addDays(start, count)) + 86400;
    untrack(async () => {
      const t = ++turn;
      const l = await app.run(() => api.events(a, b));
      if (l && t === turn) events = l;
    });
  });
  $effect(() => {
    // the working day in sight when the grid appears
    if (grid && view !== "month" && view !== "list") grid.scrollTop = Math.max(0, app.prefs.workFrom - 0.5) * H;
  });

  const color = (e: CalEvent) => app.cals.find((c) => c.id === e.cal_id)?.color || "var(--accent)";
  const readonly = (e: CalEvent) => app.cals.find((c) => c.id === e.cal_id)?.readonly ?? true;
  const first = (e: CalEvent) => (e.allday ? fromUtcDay(e.start) : midnight(date(e.start)));
  const last = (e: CalEvent) => (e.allday ? addDays(fromUtcDay(e.end), -1) : midnight(date(Math.max(e.start, e.end - 1))));
  const on = (e: CalEvent, d: Date) => first(e) <= d && midnight(d) <= last(e);
  const long = (e: CalEvent) => e.allday || e.end - e.start >= 86400;
  const of = (d: Date) => events.filter((e) => on(e, d)).sort((a, b) => Number(long(b)) - Number(long(a)) || a.start - b.start);

  // timed events of a day, side by side when they overlap
  function boxes(d: Date) {
    const t0 = unix(d);
    const l = events.filter((e) => !long(e) && on(e, d)).map((e) => ({ e, a: Math.max(0, (e.start - t0) / 3600), b: Math.min(24, Math.max((e.end - t0) / 3600, (e.start - t0) / 3600 + 0.4)) }));
    return columns(l);
  }

  const title = $derived(
    view === "day" ? longDay(calendar.day)
    : view === "month" ? calendar.day.toLocaleDateString(locale(), { month: "long", year: "numeric" })
    : view === "list" ? tr("À partir du {day}", { day: calendar.day.toLocaleDateString(locale(), { day: "numeric", month: "long", year: "numeric" }) })
    : `${days[0].toLocaleDateString(locale(), { day: "numeric", month: "short" })} – ${days[count - 1].toLocaleDateString(locale(), { day: "numeric", month: "short", year: "numeric" })} · ${i18n.lang === "en" ? "W" : "S"}${weekNumber(days[0])}`,
  );
  function step(n: number) {
    const d = calendar.day;
    calendar.day = view === "month" ? new Date(d.getFullYear(), d.getMonth() + n, 1) : addDays(d, n * (view === "day" ? 1 : view === "list" ? 30 : 7));
  }

  // ---- mouse: create by drawing, move, resize
  let draw: { day: Date; a: number; b: number } | null = $state(null);
  let ghost: { e: CalEvent; start: number; end: number } | null = $state(null);
  const snap = (h: number) => Math.max(0, Math.min(24, Math.round(h * 4) / 4));
  function dayAt(x: number): { d: Date; el: HTMLElement } | null {
    for (const el of grid?.querySelectorAll<HTMLElement>("[data-day]") ?? []) {
      const r = el.getBoundingClientRect();
      if (x >= r.left && x < r.right) return { d: days[Number(el.dataset.day)], el };
    }
    return null;
  }
  const hour = (el: HTMLElement, y: number) => (y - el.getBoundingClientRect().top) / H;
  function track(move: (e: PointerEvent) => void, end: () => void) {
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      end();
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }
  function drawStart(e: PointerEvent, d: Date) {
    if (e.button !== 0 || e.target !== e.currentTarget) return;
    const el = e.currentTarget as HTMLElement;
    const a = Math.floor(hour(el, e.clientY) * 2) / 2;
    draw = { day: d, a, b: a + 0.5 };
    track(
      (m) => draw && (draw.b = Math.max(a + 0.25, snap(hour(el, m.clientY)))),
      () => {
        const x = draw!;
        draw = null;
        app.newEvent(new Date(x.day.getFullYear(), x.day.getMonth(), x.day.getDate(), Math.floor(x.a), (x.a % 1) * 60), Math.max(30, (x.b - x.a) * 60));
      },
    );
  }
  function grab(e: PointerEvent, ev: CalEvent, resize: boolean) {
    if (e.button !== 0) return;
    e.stopPropagation();
    if (readonly(ev)) return openEvent(ev);
    const [x0, y0] = [e.clientX, e.clientY];
    const from = dayAt(x0);
    track(
      (m) => {
        if (!ghost && Math.hypot(m.clientX - x0, m.clientY - y0) < 5) return;
        const dy = Math.round(((m.clientY - y0) / H) * 4) * 900;
        const to = dayAt(m.clientX);
        const dd = from && to ? Math.round((to.d.getTime() - from.d.getTime()) / 864e5) * 86400 : 0;
        ghost = resize ? { e: ev, start: ev.start, end: Math.max(ev.start + 900, ev.end + dy) } : { e: ev, start: ev.start + dy + dd, end: ev.end + dy + dd };
      },
      async () => {
        const g = ghost;
        ghost = null;
        if (!g) return openEvent(ev);
        if (g.start !== ev.start || g.end !== ev.end) await calendar.shift(ev, g.start - ev.start, g.end - ev.end);
      },
    );
  }
  function monthGrab(e: PointerEvent, ev: CalEvent) {
    if (e.button !== 0) return;
    e.stopPropagation();
    const at = (m: PointerEvent) => (document.elementFromPoint(m.clientX, m.clientY)?.closest("[data-cell]") as HTMLElement | null)?.dataset.cell;
    const a = at(e);
    let b = a;
    track(
      (m) => (b = at(m) ?? b),
      () => {
        if (a === b || readonly(ev) || a === undefined) return openEvent(ev);
        const s = (Number(b) - Number(a)) * 86400;
        calendar.shift(ev, s, s);
      },
    );
  }
  async function addQuick(e: Event) {
    e.preventDefault();
    const q = quickEvent(quick);
    if (!q) return void app.toast(tr("Indiquez un jour ou une heure : « Dentiste mardi 14h »."), true);
    quick = "";
    calendar.day = midnight(q.start);
    const s = q.allday ? toUtcDay(q.start) : unix(q.start);
    app.newEvent(q.start, q.length, { title: q.title, location: q.location, allday: q.allday, start: s, end: s + q.length * 60 });
  }
  let timer: ReturnType<typeof setTimeout>;
  function search() {
    clearTimeout(timer);
    timer = setTimeout(async () => (found = find.trim() ? ((await app.run(() => api.eventsFind(find.trim()))) ?? []) : null), 250);
  }
  const VIEWS: [View, () => string][] = [["day", () => tr("Jour")], ["work", () => tr("Semaine ouvrée")], ["week", () => tr("Semaine")], ["month", () => tr("Mois")], ["list", () => tr("Liste")]];
  const timeOf = (e: CalEvent) => (e.allday ? tr("Journée") : `${hm(e.start)} – ${hm(e.end)}`);
  const work = (h: number, d: Date) => h >= app.prefs.workFrom && h < app.prefs.workTo && d.getDay() % 6 !== 0;
</script>

<div class="cal">
  <div class="bar">
    <button class="primary" onclick={() => app.newEvent()}><Icon name="plus" size={13} /> {tr("Événement")}</button>
    <button onclick={() => (calendar.day = midnight(new Date()))}>{tr("Aujourd'hui")}</button>
    <button aria-label={tr("Précédent")} onclick={() => step(-1)}><Icon name="back" size={13} /></button>
    <button aria-label={tr("Suivant")} onclick={() => step(1)}><Icon name="forward" size={13} /></button>
    <b class="ti">{title}</b>
    <span class="grow"></span>
    <form onsubmit={addQuick}><input bind:value={quick} placeholder={tr("Ajout rapide : « Déjeuner demain 12h30 @ Lyon »")} /></form>
    <input class="se" bind:value={find} oninput={search} placeholder={tr("Rechercher")} />
    <div class="seg">{#each VIEWS as [id, l] (id)}<button class:on={view === id} onclick={() => app.set("calView", id)}>{l()}</button>{/each}</div>
  </div>

  {#if found}
    <div class="lst">
      {#each found as e (e.id)}<button class="le" onclick={() => openEvent(e)}><i style:background={color(e)}></i><span class="w">{longDay(first(e))} · {timeOf(e)}</span><b>{e.title}</b><span class="muted">{e.location}</span></button>{:else}<p class="muted pad">{tr("Aucun événement ne correspond.")}</p>{/each}
    </div>
  {:else if view === "list"}
    <div class="lst">
      {#each days as d (d.getTime())}
        {@const l = of(d)}
        {#if l.length}
          <h3 class:today={sameDay(d, now)}>{longDay(d)}</h3>
          {#each l as e (`${e.id}-${e.start}`)}<button class="le" onclick={() => openEvent(e)}><i style:background={color(e)}></i><span class="w">{timeOf(e)}</span><b>{e.title}</b><span class="muted">{e.location}</span></button>{/each}
        {/if}
      {/each}
      {#if !events.length}<p class="muted pad">{tr("Rien de prévu.")}</p>{/if}
    </div>
  {:else if view === "month"}
    <div class="mh">{#each days.slice(0, 7) as d (d.getTime())}<span>{d.toLocaleDateString(locale(), { weekday: "long" })}</span>{/each}</div>
    <div class="month">
      {#each days as d, i (d.getTime())}
        {@const l = of(d)}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="cell" data-cell={i} class:out={d.getMonth() !== calendar.day.getMonth()} class:today={sameDay(d, now)} ondblclick={(e) => e.target === e.currentTarget && app.newEvent(new Date(d.getFullYear(), d.getMonth(), d.getDate(), 9))}>
          <button class="dn" onclick={() => { calendar.day = d; app.set("calView", "day"); }}>{d.getDate()}</button>
          {#each l.slice(0, 4) as e (`${e.id}-${e.start}`)}
            <button class="ev" class:full={long(e)} class:no={e.status === "CANCELLED"} style:--c={color(e)} title="{timeOf(e)} {e.title}" onpointerdown={(x) => monthGrab(x, e)}>{#if !long(e)}<span class="hh">{hm(e.start)}</span>{/if}{e.title}</button>
          {/each}
          {#if l.length > 4}<button class="lk" onclick={() => { calendar.day = d; app.set("calView", "day"); }}>{tr("+ {n} autres", { n: l.length - 4 })}</button>{/if}
        </div>
      {/each}
    </div>
  {:else}
    <div class="grid" bind:this={grid}>
      <div class="hd">
        <div class="gut"></div>
        {#each days as d (d.getTime())}
          <div class="dh" class:today={sameDay(d, now)}>
            <button onclick={() => { calendar.day = d; app.set("calView", "day"); }}>{d.toLocaleDateString(locale(), { weekday: "short" })} <b>{d.getDate()}</b></button>
            {#each of(d).filter(long) as e (`${e.id}-${e.start}`)}<button class="ev full" style:--c={color(e)} title={e.title} onclick={() => openEvent(e)}>{e.title}</button>{/each}
          </div>
        {/each}
      </div>
      <div class="bd" style:height="{24 * H}px">
        <div class="gut">{#each Array(23) as _, h (h)}<span style:top="{(h + 1) * H - 7}px">{String(h + 1).padStart(2, "0")}:00</span>{/each}</div>
        {#each days as d, i (isoDay(d))}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="dc" data-day={i} onpointerdown={(e) => drawStart(e, d)}>
            {#each Array(24) as _, h (h)}<div class="h" class:work={work(h, d)} style:top="{h * H}px" style:height="{H}px"></div>{/each}
            {#each boxes(d) as b (`${b.e.id}-${b.e.start}`)}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="bx" class:ghosted={ghost?.e === b.e} class:no={b.e.status === "CANCELLED"} style:--c={color(b.e)} style:top="{b.a * H}px" style:height="{(b.b - b.a) * H - 2}px" style:left="{(b.col / b.n) * 100}%" style:width="calc({100 / b.n}% - 3px)" title="{timeOf(b.e)} {b.e.title}" onpointerdown={(e) => grab(e, b.e, false)}>
                <b>{b.e.title}</b><span>{hm(b.e.start)}{b.e.location ? ` · ${b.e.location}` : ""}</span>
                {#if b.e.recurrence}<span class="rp"><Icon name="repeat" size={10} /></span>{/if}
                <div class="rz" onpointerdown={(e) => grab(e, b.e, true)}></div>
              </div>
            {/each}
            {#if draw && sameDay(draw.day, d)}<div class="bx new" style:top="{draw.a * H}px" style:height="{(draw.b - draw.a) * H}px">{tr("Nouvel événement")}</div>{/if}
            {#if ghost && sameDay(date(ghost.start), d)}<div class="bx new" style:--c={color(ghost.e)} style:top="{((ghost.start - unix(d)) / 3600) * H}px" style:height="{((ghost.end - ghost.start) / 3600) * H}px"><b>{ghost.e.title}</b><span>{hm(ghost.start)} – {hm(ghost.end)}</span></div>{/if}
            {#if sameDay(d, now)}<div class="now" style:top="{((now.getTime() - d.getTime()) / 3600000) * H}px"></div>{/if}
          </div>
        {/each}
      </div>
    </div>
  {/if}
</div>

<style>
  .cal { position: absolute; inset: 0; display: flex; flex-direction: column; background: var(--panel); user-select: none; }
  .bar { display: flex; align-items: center; gap: 4px; padding: 4px 8px; background: var(--chrome); border-bottom: 1px solid var(--chrome-border); flex-wrap: wrap; }
  .bar button { display: flex; align-items: center; gap: 4px; padding: 3px 9px; }
  .ti { margin-left: 8px; white-space: nowrap; }
  .ti::first-letter { text-transform: uppercase; }
  .grow { flex: 1; }
  form { flex: 0 1 300px; display: flex; }
  form input { flex: 1; min-width: 120px; }
  .se { width: 110px; }
  .seg { display: flex; }
  .seg button { border-radius: 0; margin-left: -1px; font-size: 12px; }
  .seg button.on { background: var(--selected); font-weight: 600; }
  .grid { flex: 1; overflow-y: scroll; min-height: 0; }
  .hd { display: flex; position: sticky; top: 0; z-index: 5; background: var(--chrome); border-bottom: 1px solid var(--chrome-border-dark); }
  .gut { width: 48px; flex: 0 0 auto; position: relative; }
  .gut span { position: absolute; right: 6px; font-size: 10.5px; color: var(--muted); }
  .dh { flex: 1; min-width: 0; border-left: 1px solid var(--chrome-border); padding-bottom: 2px; }
  .dh > button:first-child { width: 100%; border: none; background: none; padding: 3px; justify-content: center; }
  .dh.today > button:first-child, h3.today { color: var(--accent); font-weight: 700; }
  .bd { display: flex; position: relative; }
  .dc { flex: 1; min-width: 0; position: relative; border-left: 1px solid var(--chrome-border); }
  .h { position: absolute; left: 0; right: 0; box-sizing: border-box; border-bottom: 1px solid var(--row-border); background: var(--chrome); pointer-events: none; }
  .h.work { background: var(--panel); }
  .bx { --c: var(--accent); position: absolute; box-sizing: border-box; overflow: hidden; padding: 2px 5px; border-radius: 3px; font-size: 11.5px; line-height: 14px; border-left: 3px solid var(--c); background: color-mix(in srgb, var(--c) 24%, var(--panel)); cursor: default; z-index: 1; }
  .bx b, .bx span { display: block; overflow: hidden; text-overflow: ellipsis; }
  .bx span { color: var(--muted); font-size: 10.5px; white-space: nowrap; }
  .bx:hover { z-index: 3; box-shadow: 0 2px 8px var(--shadow); }
  .bx.new { left: 0; right: 4px; z-index: 4; pointer-events: none; outline: 1px solid var(--c); }
  .ghosted { opacity: 0.35; }
  .no { text-decoration: line-through; opacity: 0.6; }
  .rz { position: absolute; left: 0; right: 0; bottom: 0; height: 6px; cursor: ns-resize; }
  .bx .rp { position: absolute; right: 3px; top: 2px; }
  .now { position: absolute; left: 0; right: 0; border-top: 2px solid var(--danger); z-index: 4; pointer-events: none; }
  .ev { --c: var(--accent); display: block; width: calc(100% - 4px); margin: 1px 2px; padding: 0 5px; border: none; border-radius: 2px; background: none; text-align: left; font-size: 11.5px; line-height: 17px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ev:hover { background: var(--hover); }
  .ev.full { background: color-mix(in srgb, var(--c) 30%, var(--panel)); border-left: 3px solid var(--c); }
  .ev .hh { color: color-mix(in srgb, var(--c) 70%, var(--text)); font-weight: 600; margin-right: 4px; }
  .mh { display: grid; grid-template-columns: repeat(7, 1fr); background: var(--chrome); border-bottom: 1px solid var(--chrome-border); font-size: 11px; text-align: center; color: var(--muted); padding: 2px 0; }
  .month { flex: 1; display: grid; grid-template: repeat(6, 1fr) / repeat(7, 1fr); min-height: 0; overflow: auto; }
  .cell { border: 1px solid var(--row-border); border-width: 0 1px 1px 0; min-height: 70px; min-width: 0; overflow: hidden; }
  .cell.out { background: var(--chrome); }
  .cell.out .dn { color: var(--text-disabled); }
  .dn { border: none; background: none; padding: 1px 6px; font-size: 12px; }
  .cell.today .dn { background: var(--accent); color: var(--accent-text); border-radius: 0 0 4px 0; }
  .lk { border: none; background: none; color: var(--accent); font-size: 11px; padding: 0 6px; }
  .lst { flex: 1; overflow: auto; padding: 4px 16px 20px; }
  h3 { font-size: 13px; margin: 14px 0 3px; border-bottom: 1px solid var(--chrome-border); padding-bottom: 2px; }
  h3::first-letter { text-transform: uppercase; }
  .le { display: flex; gap: 10px; width: 100%; align-items: center; border: none; background: none; padding: 5px 4px; text-align: left; border-radius: 0; }
  .le:hover { background: var(--hover); }
  .le i { width: 4px; height: 16px; border-radius: 2px; }
  .le .w { min-width: 110px; color: var(--muted); }
  .pad { padding: 20px 4px; }
</style>
