<script lang="ts">
  import { api, type OutItem } from "./api";
  import { app } from "./app.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { soon, unix } from "./when";

  let list: OutItem[] = $state([]);
  $effect(() => {
    void app.outTick;
    api.outbox().then((l) => (list = l), () => {});
  });
  async function edit(o: OutItem) {
    const d = await app.run(() => api.unsend(o.group));
    if (d) app.compose({ ...d, send_at: 0 }, false);
  }
  async function cancel(o: OutItem) {
    if (await app.confirm(tr("Ne pas envoyer « {name} » ? Le message sera perdu.", { name: o.subject || tr("(sans objet)") }), tr("Ne pas envoyer"))) app.run(() => api.unsend(o.group));
  }
</script>

<div class="v"><div class="in">
  <h2>{tr("Boîte d'envoi")}</h2>
  {#each list as o (o.id)}
    <div class="o" class:bad={o.state === "failed" || !!o.error}>
      <Icon name={o.send_at > unix(new Date()) ? "clock" : "send"} size={22} />
      <div class="t"><b>{o.subject || tr("(sans objet)")}</b><div class="muted">{tr("À")} {o.to} · {app.account(o.account_id)?.label}</div>
        <div class:err={!!o.error}>{o.error || (o.send_at > unix(new Date()) ? tr("Partira {when}", { when: soon(o.send_at) }) : tr("En cours d'envoi"))}</div></div>
      <button onclick={() => app.run(() => api.outboxNow(o.id))}>{tr("Envoyer maintenant")}</button>
      <button onclick={() => edit(o)}>{tr("Modifier")}</button>
      <button onclick={() => cancel(o)}>{tr("Annuler")}</button>
    </div>
  {:else}<p class="muted">{tr("Rien en attente : tout est parti.")}</p>{/each}
</div></div>

<style>
  .v { position: absolute; inset: 0; overflow: auto; background: var(--panel); }
  .in { max-width: 820px; margin: 0 auto; padding: 18px 20px; }
  h2 { font-size: 16px; margin: 0 0 10px; }
  .o { display: flex; gap: 10px; align-items: center; padding: 10px; border: 1px solid var(--chrome-border); margin-bottom: 6px; background: var(--chrome); }
  .o.bad { border-color: var(--danger); }
  .t { flex: 1; min-width: 0; overflow-wrap: anywhere; font-size: 12px; }
  .t b { font-size: 13px; }
  .err { color: var(--danger); }
</style>
