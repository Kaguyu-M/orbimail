<script lang="ts">
  // A new version exists: installed from here (Windows installer), or told how to for the others.
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import { api, errText, type Update } from "./api";
  import { app } from "./app.svelte";
  import { i18n, tr } from "./i18n.svelte";
  import Modal from "./Modal.svelte";

  let { info }: { info: Update } = $props();
  let step: "ask" | "download" | "launch" = $state("ask");
  let got = $state({ received: 0, total: null as number | null });
  let error = $state("");
  const busy = $derived(step !== "ask");
  const mb = (n: number) => (n / 1048576).toLocaleString(i18n.lang, { maximumFractionDigits: 1 });
  const HOW: Record<string, string> = $derived({
    portable: tr("Cette copie est la version portable : téléchargez le nouveau zip et remplacez le programme."),
    deb: tr("Cette copie vient du paquet .deb : téléchargez le nouveau paquet, puis installez-le avec la commande :"),
    rpm: tr("Cette copie vient du paquet .rpm : téléchargez le nouveau paquet, puis installez-le avec la commande :"),
  });

  onMount(() => {
    const un = listen<typeof got>("update-progress", (e) => (got = e.payload));
    return () => void un.then((u) => u());
  });
  const close = () => void (app.update = null);
  function skip() {
    app.set("updateSkip", info.latest);
    close();
  }
  async function install() {
    step = "download";
    got = { received: 0, total: null };
    error = "";
    try {
      await api.updateDownload(info.latest);
      step = "launch";
      await api.updateInstall(); // Orbimail closes right after
    } catch (e) {
      error = errText(e);
      step = "ask";
    }
  }
</script>

<Modal title={tr("Mise à jour d'Orbimail")} onclose={() => !busy && close()} width="500px">
  <div class="upd">
    <p><b>{tr("La version {v} est disponible.", { v: info.latest })}</b> <span class="muted">{tr("Vous utilisez la {v}.", { v: app.version })}</span></p>
    {#if info.kind === "installer"}
      {#if step === "ask"}<p>{tr("Orbimail télécharge la nouvelle version, vérifie sa signature, l'installe, puis redémarre. Les messages en cours de rédaction sont conservés.")}</p>
      {:else if step === "download"}<p>{got.total ? tr("Téléchargement : {n} Mo sur {total}", { n: mb(got.received), total: mb(got.total) }) : tr("Téléchargement…")}</p><progress max="1" value={got.total ? got.received / got.total : undefined}></progress>
      {:else}<p>{tr("Installation en cours, Orbimail va redémarrer…")}</p>{/if}
      {#if error}<p class="err">{error}</p>{/if}
    {:else}
      <p>{HOW[info.kind] ?? tr("Téléchargez la nouvelle version, puis installez-la : vos comptes et vos messages sont conservés.")}</p>
      {#if info.hint}<div class="cmd"><code>{info.hint}</code><button onclick={() => navigator.clipboard.writeText(info.hint)}>{tr("Copier")}</button></div>{/if}
    {/if}
    <p><button class="link" onclick={() => app.openLink(info.url)}>{tr("Voir les nouveautés")}</button></p>
  </div>
  {#snippet actions()}
    <button disabled={busy} onclick={skip}>{tr("Ignorer cette version")}</button><button disabled={busy} onclick={close}>{tr("Plus tard")}</button>
    {#if info.kind === "installer"}<button class="primary" disabled={busy} onclick={install}>{error ? tr("Réessayer") : tr("Mettre à jour")}</button>
    {:else}<button class="primary" onclick={() => app.openLink(info.file || info.url)}>{tr("Télécharger")}</button>{/if}
  {/snippet}
</Modal>

<style>
  p { margin: 0 0 9px; line-height: 1.5; }
  .err { color: var(--danger); }
  progress { width: 100%; height: 10px; margin-bottom: 8px; accent-color: var(--accent); }
  .cmd { display: flex; gap: 6px; align-items: center; margin-bottom: 9px; }
  code { flex: 1; padding: 5px 8px; border: 1px solid var(--chrome-border); font-family: var(--mono); font-size: 12px; user-select: text; overflow-wrap: anywhere; }
  .link { background: none; border: none; padding: 0; color: var(--accent); text-decoration: underline; }
</style>
