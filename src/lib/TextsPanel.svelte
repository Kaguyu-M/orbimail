<script lang="ts">
  // Signatures, templates and quick texts: named rich texts.
  import { api, type TextItem } from "./api";
  import { app } from "./app.svelte";
  import Editor from "./Editor.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";

  let { kind }: { kind: "signature" | "template" | "quicktext" } = $props();
  let id: string | null = $state(null);
  const list = $derived(app.lib[kind]);
  const cur = $derived(list.find((x) => x.id === id) ?? null);
  $effect(() => {
    if (!cur && list.length) id = list[0].id;
  });
  let timer: ReturnType<typeof setTimeout>;
  function changed(x: TextItem) {
    clearTimeout(timer);
    const n = $state.snapshot(x);
    const k = kind;
    timer = setTimeout(() => app.run(() => api.libSave(k, n)), 400);
  }
  async function add() {
    const name = kind === "signature" ? tr("Nouvelle signature") : kind === "template" ? tr("Nouveau modèle") : tr("Nouveau texte");
    const x: TextItem = { id: crypto.randomUUID(), name, html: "", subject: "", key: "", pos: list.length };
    app.lib[kind].push(x);
    id = x.id;
    await app.run(() => api.libSave(kind, x));
  }
  async function remove(x: TextItem) {
    if (!(await app.confirm(tr("Supprimer « {name} » ?", { name: x.name })))) return;
    clearTimeout(timer);
    await app.run(() => api.libDelete(kind, x.id));
    id = null;
    app.loadLib();
  }
  async function use(acc: string, on: boolean) {
    const a = app.account(acc);
    if (!a || !cur) return;
    a.signature = on ? cur.id : "";
    await app.run(() => api.accountSave($state.snapshot(a), null, null, false));
  }
</script>

<div class="two">
  <div class="list">
    {#each list as x (x.id)}<button class:on={x.id === id} onclick={() => (id = x.id)}>{x.name}</button>{/each}
    <button class="add" onclick={add}><Icon name="plus" size={12} /> {tr("Ajouter")}</button>
  </div>
  {#if cur}
    <div class="ed">
      <div class="r"><input class="gr" bind:value={cur.name} oninput={() => changed(cur)} aria-label={tr("Nom")} />
        {#if kind === "quicktext"}<label>{tr("Raccourci")} <input class="k" bind:value={cur.key} oninput={() => changed(cur)} placeholder="cdt" title={tr("Tapez ce mot puis Tab dans un message")} /></label>{/if}
        <button title={tr("Supprimer")} onclick={() => remove(cur)}><Icon name="trash" size={14} /></button></div>
      {#if kind === "template"}<input bind:value={cur.subject} oninput={() => changed(cur)} placeholder={tr("Objet")} />{/if}
      <div class="box">{#key cur.id}<Editor bind:html={cur.html} minimal onchange={() => changed(cur)} />{/key}</div>
      {#if kind === "signature"}<div class="r">{tr("Par défaut pour :")}{#each app.mailAccounts as a (a.id)}<label><input type="checkbox" checked={a.signature === cur.id} onchange={(e) => use(a.id, e.currentTarget.checked)} /> {a.label}</label>{/each}</div>{/if}
    </div>
  {/if}
</div>

<style>
  .two { display: flex; gap: 10px; height: 330px; }
  .list { width: 170px; display: flex; flex-direction: column; border-right: 1px solid var(--chrome-border); padding-right: 8px; overflow: auto; }
  .list button { border: none; background: none; border-radius: 0; text-align: left; padding: 4px 6px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; flex: 0 0 auto; }
  .list button:hover { background: var(--hover); }
  .list button.on { background: var(--selected); }
  .add { color: var(--accent); }
  .ed { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 6px; }
  .r { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .gr { flex: 1; }
  .k { width: 70px; }
  .box { flex: 1; min-height: 0; border: 1px solid var(--input-border); }
  label { display: flex; gap: 4px; align-items: center; }
</style>
