<script lang="ts">
  // Shown instead of everything else when the local copy is encrypted and its key is missing.
  import { api, errText } from "./api";
  import { tr } from "./i18n.svelte";
  import Logo from "./Logo.svelte";

  let { reason }: { reason: string } = $props();
  let key = $state("");
  let error = $state("");
  let busy = $state(false);
  async function open(k: string | null) {
    busy = true;
    error = "";
    try {
      await api.vaultUnlock(k);
    } catch (e) {
      error = errText(e);
    }
    busy = false;
  }
</script>

<div class="lock">
  <form onsubmit={(e) => (e.preventDefault(), key.trim() && open(key))}>
    <Logo size={64} />
    <h1>{tr("La copie locale est chiffrée")}</h1>
    <p>{tr("Orbimail n'a pas pu l'ouvrir : {reason}", { reason })}</p>
    <label>{tr("Clé de secours, notée lors du chiffrement")}<textarea rows="3" bind:value={key} spellcheck="false" autocomplete="off"></textarea></label>
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    <div class="b">
      <button class="primary" disabled={busy || !key.trim()}>{tr("Ouvrir")}</button>
      <button type="button" disabled={busy} onclick={() => open(null)}>{tr("Réessayer avec le trousseau")}</button>
      <button type="button" onclick={() => api.quit()}>{tr("Quitter")}</button>
    </div>
    <p class="muted">{tr("Sans cette clé, votre courrier reste sur les serveurs : il suffit de supprimer le dossier d'Orbimail et d'ajouter vos comptes à nouveau. Ce qui n'existait que sur cet ordinateur est alors perdu.")}</p>
  </form>
</div>

<style>
  .lock { height: 100vh; display: grid; place-items: center; overflow: auto; background: var(--window); }
  form { width: min(520px, 92vw); padding: 24px; display: flex; flex-direction: column; gap: 12px; align-items: center; text-align: center; background: var(--panel); border: 1px solid var(--chrome-border); border-radius: 8px; }
  h1 { font-size: 22px; font-weight: 400; margin: 0; }
  p { margin: 0; }
  label { width: 100%; display: flex; flex-direction: column; gap: 5px; text-align: left; }
  textarea { font-family: var(--mono); resize: none; }
  .b { display: flex; flex-wrap: wrap; gap: 8px; justify-content: center; }
  .err { color: var(--danger); }
  .muted { font-size: 12px; }
</style>
