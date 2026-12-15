<script lang="ts">
  // Web messaging (Teams, Slack, WhatsApp…): a native child webview placed over the area below the
  // address bar. The remote page has no access to Orbimail's commands (separate webview, remote origin).
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import Icon from "./Icon.svelte";
  import { api, errText } from "./api";
  import { app, type Tab } from "./app.svelte";
  import { tr } from "./i18n.svelte";

  let { tab, visible }: { tab: Tab; visible: boolean } = $props();
  const label = $derived(`browser-${tab.key}`);
  let area: HTMLDivElement;
  // svelte-ignore state_referenced_locally
  let address = $state(tab.url ?? "");
  let typing = false;
  let loading = $state(true);
  let error = $state("");
  let opened = $state(false);
  let rect = $state({ x: 0, y: 0, w: 0, h: 0 });

  function measure() {
    const r = area.getBoundingClientRect();
    rect = { x: Math.round(r.left), y: Math.round(r.top), w: Math.round(r.width), h: Math.round(r.height) };
  }
  onMount(() => {
    const ro = new ResizeObserver(measure);
    ro.observe(area);
    window.addEventListener("resize", measure);
    const un = listen<{ label: string; url: string; loading: boolean }>("browser-nav", (e) => {
      if (e.payload.label !== label) return;
      loading = e.payload.loading;
      if (!typing) address = e.payload.url;
    });
    measure();
    api.browserOpen(label, tab.url ?? "", rect.x, rect.y, rect.w, rect.h).then(
      (u) => ((opened = true), (address = u)),
      (e) => (error = errText(e)),
    );
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", measure);
      un.then((f) => f());
    };
  });
  // keep the native webview aligned with the placeholder; hide it under menus and dialogs
  $effect(() => {
    const show = visible && !app.overlay;
    const { x, y, w, h } = rect;
    if (opened) api.browserBounds(label, x, y, w, h, show).catch(() => {});
  });
  async function go(e: Event) {
    e.preventDefault();
    error = "";
    await api.browserNavigate(label, address).then((u) => (address = u), (x) => (error = errText(x)));
  }
  const act = (a: string) => api.browserAction(label, a).catch(() => {});
</script>

<div class="br">
  <form class="bar" onsubmit={go}>
    <button type="button" title={tr("Précédent")} onclick={() => act("back")}><Icon name="back" size={14} /></button>
    <button type="button" title={tr("Suivant")} onclick={() => act("forward")}><Icon name="forward" size={14} /></button>
    <button type="button" title={loading ? tr("Arrêter") : tr("Actualiser")} onclick={() => act(loading ? "stop" : "reload")}><Icon name={loading ? "close" : "refresh"} size={14} /></button>
    <input class="addr" bind:value={address} spellcheck="false" onfocus={() => (typing = true)} onblur={() => (typing = false)} />
    <button type="button" title={tr("Ouvrir dans le navigateur du système")} onclick={() => app.openLink(address)}><Icon name="browser" size={14} /></button>
  </form>
  <div class="page" bind:this={area}>
    {#if error}<div class="msg err">{error}</div>{:else if !opened}<div class="msg">{tr("Chargement…")}</div>{/if}
  </div>
</div>

<style>
  .br { position: absolute; inset: 0; display: flex; flex-direction: column; background: var(--panel); }
  .bar { display: flex; align-items: center; gap: 4px; padding: 3px 6px; background: var(--chrome); border-bottom: 1px solid var(--chrome-border); }
  .bar button { padding: 1px 6px; display: flex; align-items: center; }
  .addr { flex: 1; min-width: 0; }
  .page { flex: 1; min-height: 0; position: relative; }
  .msg { padding: 20px; color: var(--muted); }
  .err { color: var(--danger); }
</style>
