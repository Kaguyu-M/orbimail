<script lang="ts">
  import { api, type Note } from "./api";
  import { app } from "./app.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { shortDate, unix } from "./when";

  let cur: string | null = $state(null);
  let find = $state("");
  const list = $derived([...app.lib.note].filter((n) => `${n.title} ${n.text}`.toLowerCase().includes(find.toLowerCase())).sort((a, b) => Number(!!b.pinned) - Number(!!a.pinned) || b.updated - a.updated));
  const note = $derived(app.lib.note.find((n) => n.id === cur));
  let timer: ReturnType<typeof setTimeout>;
  function changed(n: Note) {
    n.updated = unix(new Date());
    clearTimeout(timer);
    timer = setTimeout(() => app.run(() => api.libSave("note", $state.snapshot(n))), 500);
  }
  function add() {
    const n: Note = { id: crypto.randomUUID(), title: "", text: "", updated: unix(new Date()) };
    app.lib.note.push(n);
    cur = n.id;
    app.run(() => api.libSave("note", n));
  }
  async function remove(n: Note) {
    if (!(await app.confirm(tr("Supprimer « {name} » ?", { name: n.title || tr("Sans titre") })))) return;
    clearTimeout(timer);
    await app.run(() => api.libDelete("note", n.id));
    cur = null;
    app.loadLib();
  }
</script>

<div class="v">
  <div class="list">
    <div class="bar"><button class="primary" onclick={add}><Icon name="plus" size={13} /> {tr("Note")}</button><input bind:value={find} placeholder={tr("Rechercher")} /></div>
    <div class="sc">
      {#each list as n (n.id)}<button class="n" class:on={cur === n.id} onclick={() => (cur = n.id)}><b>{n.pinned ? "📌 " : ""}{n.title || tr("Sans titre")}</b><span class="muted">{shortDate(n.updated)} — {n.text.slice(0, 80)}</span></button>
      {:else}<p class="muted pad">{tr("Aucune note.")}</p>{/each}
    </div>
  </div>
  {#if note}
    <div class="ed">
      <div class="bar"><input class="t" bind:value={note.title} oninput={() => changed(note)} placeholder={tr("Titre")} />
        <button title={tr("Épingler")} class:on={note.pinned} onclick={() => { note.pinned = !note.pinned; changed(note); }}><Icon name="pin" /></button>
        <button title={tr("Envoyer par courriel")} onclick={() => app.compose({ subject: note.title, html: `<p>${note.text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/\n/g, "<br>")}</p>` })}><Icon name="compose" /></button>
        <button title={tr("Créer une tâche")} onclick={() => app.newTask(note.title, { description: note.text })}><Icon name="task" /></button>
        <button title={tr("Supprimer")} onclick={() => remove(note)}><Icon name="trash" /></button></div>
      <textarea bind:value={note.text} oninput={() => changed(note)} spellcheck={app.prefs.spell}></textarea>
    </div>
  {/if}
</div>

<style>
  .v { position: absolute; inset: 0; display: flex; background: var(--panel); }
  .list { width: 280px; display: flex; flex-direction: column; border-right: 1px solid var(--chrome-border); }
  .bar { display: flex; gap: 4px; padding: 4px 8px; background: var(--chrome); border-bottom: 1px solid var(--chrome-border); }
  .bar button { display: flex; align-items: center; gap: 4px; }
  .bar button.on { background: var(--selected); }
  .bar input { flex: 1; min-width: 0; }
  .sc { overflow: auto; flex: 1; }
  .n { display: flex; flex-direction: column; width: 100%; padding: 6px 10px; border: none; border-bottom: 1px solid var(--row-border); border-radius: 0; background: none; text-align: left; align-items: flex-start; }
  .n:hover { background: var(--hover); }
  .n.on { background: var(--selected); }
  .n span { font-size: 11.5px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 100%; }
  .ed { flex: 1; display: flex; flex-direction: column; }
  .t { font-weight: 600; }
  textarea { flex: 1; border: none !important; outline: none; resize: none; padding: 16px 20px; font: 14px/1.6 inherit; font-family: inherit; background: var(--panel); box-shadow: none !important; }
  .pad { padding: 12px; }
</style>
