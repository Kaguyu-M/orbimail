<script lang="ts">
  // Recipients: one chip per address, suggestions while typing (contacts, then past messages).
  import { api, type Suggestion } from "./api";
  import { tr } from "./i18n.svelte";
  import { parseAddrs, validAddr } from "./addrs";

  let { list = $bindable([]), label, onchange, autofocus = false }: { list?: string[]; label: string; onchange?: () => void; autofocus?: boolean } = $props();
  let text = $state("");
  let found: Suggestion[] = $state([]);
  let at = $state(0);
  let input: HTMLInputElement | undefined = $state();
  $effect(() => {
    if (autofocus) setTimeout(() => input?.focus(), 40);
  });

  let turn = 0;
  async function search() {
    const t = ++turn;
    const q = text.trim();
    if (q.length < 1) return void (found = []);
    const l = await api.complete(q).catch(() => []);
    if (t === turn) (found = l.slice(0, 8)), (at = 0);
  }
  export function add(values: string[]) {
    const have = new Set(list.map((x) => validAddr(x)?.toLowerCase()));
    const fresh = values.filter((v) => !have.has(validAddr(v)?.toLowerCase() ?? v));
    if (fresh.length) (list = [...list, ...fresh]), onchange?.();
  }
  function commit(): boolean {
    if (!text.trim()) return false;
    add(parseAddrs(text));
    text = "";
    found = [];
    turn++;
    return true;
  }
  function choose(s: Suggestion) {
    add(s.members?.length ? s.members : [s.name ? `${s.name} <${s.addr}>` : s.addr]);
    text = "";
    found = [];
    input?.focus();
  }
  function key(e: KeyboardEvent) {
    if (found.length && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      at = (at + (e.key === "ArrowDown" ? 1 : -1) + found.length) % found.length;
    } else if (e.key === "Enter" && e.ctrlKey) commit();
    else if (e.key === "Enter" || e.key === "Tab" || e.key === "," || e.key === ";") {
      if (found.length && e.key !== "," && e.key !== ";" && !validAddr(text)) (e.preventDefault(), choose(found[at]));
      else if (commit() || e.key !== "Tab") e.preventDefault();
    } else if (e.key === "Backspace" && !text && list.length) {
      text = list[list.length - 1];
      list = list.slice(0, -1);
      onchange?.();
      e.preventDefault();
    } else if (e.key === "Escape" && found.length) (found = []), e.stopPropagation();
  }
  const name = (s: string) => s.match(/^"?([^"<]+?)"?\s*</)?.[1] ?? s;
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="box" onclick={(e) => e.target === e.currentTarget && input?.focus()}>
  {#each list as a, i (a)}
    <span class="chip" class:bad={!validAddr(a)} title={a} ondblclick={() => { text = a; list = list.filter((x) => x !== a); onchange?.(); input?.focus(); }}>{name(a)}<button type="button" tabindex="-1" aria-label={tr("Retirer")} onclick={() => { list = list.filter((_, j) => j !== i); onchange?.(); }}>×</button></span>
  {/each}
  <input bind:this={input} bind:value={text} aria-label={label} oninput={search} onkeydown={key} spellcheck="false" autocomplete="off"
    onblur={() => setTimeout(() => { commit(); found = []; }, 150)}
    onpaste={(e) => { const t = e.clipboardData?.getData("text/plain") ?? ""; if (/[,;\n]/.test(t)) { e.preventDefault(); add(parseAddrs(t)); } }} />
  {#if found.length}
    <div class="sug">
      {#each found as s, i (`${s.addr}${s.name}`)}
        <button type="button" class:on={i === at} onpointerdown={(e) => { e.preventDefault(); choose(s); }}><b>{s.name || s.addr}</b><span class="muted">{s.members?.length ? tr("liste, {n} adresses", { n: s.members.length }) : s.name ? s.addr : ""}</span></button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .box { position: relative; flex: 1; min-width: 0; display: flex; flex-wrap: wrap; gap: 3px; align-items: center; padding: 2px 4px; border: 1px solid var(--input-border); background: var(--input-bg); cursor: text; max-height: 92px; overflow: visible; }
  .box:focus-within { border-color: var(--accent); }
  input { flex: 1; min-width: 120px; border: none !important; outline: none; background: none; padding: 2px; box-shadow: none !important; }
  .chip { display: inline-flex; align-items: center; gap: 2px; max-width: 260px; padding: 1px 2px 1px 8px; border-radius: 10px; background: var(--selected); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; cursor: default; }
  .chip.bad { background: var(--warn-bg); outline: 1px solid var(--danger); }
  .chip button { border: none; background: none; padding: 0 4px; line-height: 1; }
  .sug { position: absolute; left: 0; top: 100%; z-index: 30; min-width: 320px; background: var(--panel); border: 1px solid var(--chrome-border-dark); box-shadow: 0 4px 16px var(--shadow); }
  .sug button { display: flex; gap: 10px; width: 100%; border: none; border-radius: 0; background: none; padding: 4px 10px; text-align: left; }
  .sug button.on, .sug button:hover { background: var(--selected); }
  .sug b { font-weight: 500; }
  .sug .muted { margin-left: auto; }
</style>
