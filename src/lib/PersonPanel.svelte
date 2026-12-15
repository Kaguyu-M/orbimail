<script lang="ts">
  // Who writes: card, last messages, common events (as eM Client's contact sidebar).
  import { api, emptyContact, type Person } from "./api";
  import { app } from "./app.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { mail } from "./mail.svelte";
  import { shortDate } from "./when";

  let { addr, name }: { addr: string; name: string } = $props();
  let p: Person | null = $state(null);
  $effect(() => {
    const a = addr;
    void app.calTick;
    api.person(a).then((x) => a === addr && (p = x)).catch(() => (p = null));
  });
  function add() {
    const b = app.books[0];
    if (!b) return;
    const w = name.split(" ");
    app.contactDlg = { ...emptyContact(b.id), name, first: w[0] ?? "", last: w.slice(1).join(" "), emails: [{ kind: "", value: addr }] };
  }
</script>

<aside>
  <div class="card">
    {#if p?.contact?.photo}<img src={p.contact.photo} alt="" />{:else}<Icon name="person" size={56} />{/if}
    <b>{p?.contact?.name || name || addr}</b>
    <span class="muted">{addr}</span>
    {#if p?.contact}
      {#if p.contact.org || p.contact.job}<span>{[p.contact.job, p.contact.org].filter(Boolean).join(", ")}</span>{/if}
      {#each p.contact.phones as t (t.value)}<button class="lk" onclick={() => app.openLink(`tel:${t.value}`)}>{t.value}</button>{/each}
      {#if p.contact.note}<span class="muted pre">{p.contact.note}</span>{/if}
    {/if}
    <div class="b">
      <button title={tr("Écrire")} onclick={() => app.compose({ to: [name ? `${name} <${addr}>` : addr] })}><Icon name="compose" /></button>
      <button title={tr("Inviter")} onclick={() => app.newEvent(undefined, 60, { attendees: [{ name, email: addr, status: "" }] })}><Icon name="calendar" /></button>
      {#if p?.contact}<button title={tr("Modifier la fiche")} onclick={() => (app.contactDlg = $state.snapshot(p!.contact!))}><Icon name="edit" /></button>
      {:else}<button title={tr("Ajouter aux contacts")} onclick={add}><Icon name="plus" /></button>{/if}
    </div>
  </div>
  {#if p?.events.length}
    <h3>{tr("Événements")}</h3>
    {#each p.events as e (`${e.id}-${e.start}`)}<button class="it" onclick={() => (app.eventDlg = { event: $state.snapshot(e), at: e.recurrence })}><span>{e.title}</span><span class="muted">{shortDate(e.start)}</span></button>{/each}
  {/if}
  {#if p?.messages.length}
    <h3>{tr("Derniers échanges")} <span class="muted">({p.total})</span></h3>
    {#each p.messages as m (m.id)}<button class="it" onclick={() => app.openMessage(m.id, m.subject)}><span>{m.subject || tr("(sans objet)")}</span><span class="muted">{shortDate(m.date)}</span></button>{/each}
    <button class="lk all" onclick={() => mail.find(`de:${addr}`)}>{tr("Tout voir")}</button>
  {/if}
</aside>

<style>
  aside { width: 230px; flex: 0 0 auto; overflow: auto; border-left: 1px solid var(--chrome-border); background: var(--chrome); }
  .card { display: flex; flex-direction: column; align-items: center; gap: 3px; padding: 14px 10px; text-align: center; overflow-wrap: anywhere; user-select: text; }
  img { width: 64px; height: 64px; border-radius: 50%; object-fit: cover; }
  .b { display: flex; gap: 4px; margin-top: 6px; }
  .b button { display: flex; padding: 4px 8px; }
  h3 { font-size: 12px; color: var(--brand); margin: 6px 0 0; padding: 3px 10px; border-bottom: 1px solid var(--chrome-border); }
  .it { display: flex; gap: 6px; width: 100%; padding: 3px 10px; border: none; background: none; text-align: left; font-size: 12px; border-radius: 0; }
  .it:hover { background: var(--hover); }
  .it span:first-child { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .lk { border: none; background: none; color: var(--accent); padding: 0; }
  .all { padding: 4px 10px; }
  .pre { white-space: pre-wrap; }
</style>
