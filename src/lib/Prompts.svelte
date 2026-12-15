<script lang="ts">
  // Questions and messages over the whole window (see the dialogs section of app.svelte.ts).
  import { app } from "./app.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import { drag } from "./drag.svelte";
  import { hm } from "./when";
  import { COLORS } from "./mail.svelte";
  import { api } from "./api";

  // WebKitGTK ignores autofocus on elements added after the page has loaded
  function grab(el: HTMLInputElement | HTMLTextAreaElement) {
    const t = setTimeout(() => (el.focus(), el.select()), 30);
    return { destroy: () => clearTimeout(t) };
  }
  function answer(v: string | null) {
    const a = app.ask;
    app.ask = null;
    a?.resolve(v);
  }
  function confirm(v: boolean) {
    const c = app.confirmAsk;
    app.confirmAsk = null;
    c?.resolve(v);
  }
  function choose(n: number | null) {
    const c = app.choice;
    app.choice = null;
    c?.resolve(n);
  }

  // ---- list to choose from
  let text = $state("");
  let at = $state(0);
  $effect(() => {
    void app.pick;
    text = "";
    at = 0;
  });
  const plain = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
  const found = $derived.by(() => {
    if (!app.pick) return [];
    const w = plain(text).split(/\s+/).filter(Boolean);
    const l = app.pick.items.filter((i) => w.every((x) => plain(`${i.label} ${i.hint ?? ""}`).includes(x)));
    const f = text.trim() ? app.pick.free?.(text.trim()) : null;
    const exact = l.some((i) => plain(i.label) === plain(text.trim()));
    return f && !exact ? [...l, { label: f.label, icon: "plus", hint: "", color: "", run: f.run }] : l;
  });
  function choosePick(i: number) {
    const x = found[i];
    if (!x) return;
    app.pick = null;
    x.run();
  }
  let now = $state(Date.now());
  $effect(() => {
    if (!app.toasts.some((t) => t.until)) return;
    const i = setInterval(() => (now = Date.now()), 500);
    return () => clearInterval(i);
  });
</script>

{#if app.pick}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="veil" onclick={(e) => e.target === e.currentTarget && (app.pick = null)}>
    <div class="pick" role="dialog" aria-label={app.pick.title}>
      <div class="pt">{app.pick.title}</div>
      <input bind:value={text} use:grab spellcheck="false" oninput={() => (at = 0)}
        onkeydown={(e) => {
          e.stopPropagation();
          if (e.key === "Escape") app.pick = null;
          if (e.key === "Enter") choosePick(at);
          if (e.key === "ArrowDown") (e.preventDefault(), (at = Math.min(found.length - 1, at + 1)));
          if (e.key === "ArrowUp") (e.preventDefault(), (at = Math.max(0, at - 1)));
        }} />
      <div class="pl">
        {#each found as it, i (i)}
          <button class:on={i === at} onpointermove={() => (at = i)} onclick={() => choosePick(i)}>
            {#if it.color}<span class="sw" style:background={it.color}></span>{:else if it.icon}<Icon name={it.icon} />{/if}<span class="lb">{it.label}</span><span class="muted">{it.hint ?? ""}</span>
          </button>
        {:else}<p class="muted">{tr("Aucun choix.")}</p>{/each}
      </div>
    </div>
  </div>
{/if}

{#if app.ask}
  {@const a = app.ask}
  <Modal title={a.title} onclose={() => answer(null)} width="440px">
    <form id="askf" class="ask" onsubmit={(e) => { e.preventDefault(); answer(a.value); }}>
      <label><span>{a.label}</span>
        {#if a.kind === "area"}<textarea rows="5" bind:value={a.value} use:grab></textarea>
        {:else if a.kind === "color"}
          <div class="cols">{#each COLORS as c (c)}<button type="button" class="col" class:on={a.value === c} style:background={c} aria-label={c} onclick={() => answer(c)}></button>{/each}<input type="color" bind:value={a.value} /></div>
        {:else}<input type={a.kind === "password" ? "password" : "text"} bind:value={a.value} use:grab spellcheck="false" />{/if}
      </label>
    </form>
    {#snippet actions()}<button class="primary" form="askf">{tr("Valider")}</button><button onclick={() => answer(null)}>{tr("Annuler")}</button>{/snippet}
  </Modal>
{/if}

{#if app.info}
  <Modal title={app.info.title} onclose={() => (app.info = null)} width={app.info.mono ? "860px" : "560px"}>
    <pre class="info" class:mono={app.info.mono}>{app.info.text}</pre>
    {#snippet actions()}<button onclick={() => navigator.clipboard.writeText(app.info?.text ?? "")}>{tr("Copier")}</button><button class="primary" onclick={() => (app.info = null)}>{tr("Fermer")}</button>{/snippet}
  </Modal>
{/if}

{#if app.choice}
  <Modal title="Orbimail" onclose={() => choose(null)} width="440px">
    <p class="txt">{app.choice.text}</p>
    {#snippet actions()}{#each app.choice!.options as o, i (o)}<button class:primary={i === 0} onclick={() => choose(i)}>{o}</button>{/each}<button onclick={() => choose(null)}>{tr("Annuler")}</button>{/snippet}
  </Modal>
{/if}

{#if app.confirmAsk}
  {@const c = app.confirmAsk}
  <Modal title="Orbimail" onclose={() => confirm(false)} width="460px">
    <div class="q"><Icon name="warning" size={30} /><p class="txt">{c.text}</p></div>
    {#snippet actions()}<button class="primary" onclick={() => confirm(true)} use:focus>{c.ok}</button><button onclick={() => confirm(false)}>{tr("Annuler")}</button>{/snippet}
  </Modal>
{/if}

{#if app.reminders.length}
  <Modal title={tr("Rappels")} onclose={() => (app.reminders = [])} width="440px">
    {#each app.reminders as r, i (`${r.id}-${r.start}`)}
      <div class="rem"><Icon name="bell" size={22} /><div><b>{r.title}</b><div class="muted">{hm(r.start)}{r.location ? ` · ${r.location}` : ""}</div></div>
        <button onclick={async () => { app.reminders.splice(i, 1); const e = await app.run(() => api.event(r.id)); if (e) app.eventDlg = { event: e, at: 0 }; }}>{tr("Ouvrir")}</button>
        <button onclick={() => { const [x] = app.reminders.splice(i, 1); setTimeout(() => app.reminders.push(x), 300000); }}>{tr("Dans 5 min")}</button></div>
    {/each}
    {#snippet actions()}<button class="primary" onclick={() => (app.reminders = [])}>{tr("Fermer")}</button>{/snippet}
  </Modal>
{/if}

<div class="toasts">
  {#each app.toasts as t (t.id)}
    <div class="toast" class:bad={t.error} role="status">
      <span>{t.text}</span>
      {#if t.action}<button class="lk" onclick={() => { app.closeToast(t.id); t.action!.run(); }}>{t.action.label}{t.until ? ` (${Math.max(0, Math.ceil((t.until - now) / 1000))})` : ""}</button>{/if}
      <button class="x" aria-label={tr("Fermer")} onclick={() => app.closeToast(t.id)}>✕</button>
    </div>
  {/each}
</div>

{#if drag.on}<div class="ghost" style:left="{drag.x + 12}px" style:top="{drag.y + 8}px">{drag.label}</div>{/if}

<script lang="ts" module>
  function focus(el: HTMLElement) {
    setTimeout(() => el.focus(), 30);
  }
</script>

<style>
  .veil { position: fixed; inset: 0; z-index: 45; background: var(--backdrop); display: flex; justify-content: center; align-items: flex-start; padding-top: 12vh; }
  .pick { width: 480px; max-width: 92vw; background: var(--panel); border: 1px solid var(--chrome-border-dark); box-shadow: 0 8px 30px var(--shadow); display: flex; flex-direction: column; max-height: 60vh; }
  .pt { padding: 8px 12px 0; color: var(--brand); font-weight: 600; font-size: 12px; }
  .pick input { margin: 8px 12px; }
  .pl { overflow: auto; padding-bottom: 6px; }
  .pl button { display: flex; align-items: center; gap: 8px; width: 100%; border: none; border-radius: 0; background: none; padding: 5px 12px; text-align: left; }
  .pl button.on { background: var(--selected); }
  .pl p { padding: 4px 12px; }
  .lb { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sw { width: 12px; height: 12px; border-radius: 3px; }
  .ask label { display: flex; flex-direction: column; gap: 5px; }
  .ask textarea { font: inherit; }
  .cols { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; }
  .col { width: 26px; height: 26px; border-radius: 50%; padding: 0; }
  .col.on { outline: 2px solid var(--text); outline-offset: 2px; }
  .info { margin: 0; max-height: 60vh; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; font: inherit; user-select: text; }
  .info.mono { font: 12px/1.4 var(--mono); background: var(--input-bg); padding: 8px; border: 1px solid var(--chrome-border); }
  .txt { margin: 4px 0; white-space: pre-wrap; }
  .q { display: flex; gap: 14px; align-items: flex-start; }
  .rem { display: flex; align-items: center; gap: 8px; padding: 6px 0; border-bottom: 1px solid var(--row-border); }
  .rem > div { flex: 1; }
  .toasts { position: fixed; right: 14px; bottom: 34px; z-index: 80; display: flex; flex-direction: column; gap: 6px; align-items: flex-end; }
  .toast { display: flex; gap: 10px; align-items: center; max-width: 460px; padding: 8px 10px 8px 14px; background: var(--log-bg); color: var(--log-text); border-left: 3px solid var(--accent); box-shadow: 0 4px 16px var(--shadow); user-select: text; }
  .toast.bad { border-left-color: #d9604a; }
  .toast button { background: none !important; border: none; color: inherit; padding: 2px 4px; }
  .toast .lk { color: var(--log-time); font-weight: 600; white-space: nowrap; }
  .ghost { position: fixed; z-index: 90; pointer-events: none; padding: 3px 10px; background: var(--selected); border: 1px solid var(--accent); max-width: 260px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  :global(body.dragging iframe) { pointer-events: none; }
  :global(body.dragging) { cursor: grabbing; }
</style>
