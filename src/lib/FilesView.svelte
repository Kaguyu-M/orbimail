<script lang="ts">
  // Every attachment received or sent, searchable (eM Client Pro's attachment view).
  import { save } from "@tauri-apps/plugin-dialog";
  import { api, showAddr, type FileRow } from "./api";
  import { app } from "./app.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { shortDate, size } from "./when";

  let find = $state("");
  let kind = $state("");
  let by: "date" | "size" | "name" = $state("date");
  let rows: FileRow[] = $state([]);
  let timer: ReturnType<typeof setTimeout>;
  $effect(() => {
    const q = find;
    void app.mailTick;
    clearTimeout(timer);
    timer = setTimeout(() => api.attList(q, 1000).then((l) => (rows = l), () => {}), 200);
  });
  const KINDS: [string, () => string, RegExp][] = [
    ["", () => tr("Tout"), /./],
    ["doc", () => tr("Documents"), /\.(docx?|odt|rtf|txt|md|pages)$/i],
    ["pdf", () => "PDF", /\.pdf$/i],
    ["sheet", () => tr("Tableurs"), /\.(xlsx?|ods|csv|numbers)$/i],
    ["slide", () => tr("Présentations"), /\.(pptx?|odp|key)$/i],
    ["image", () => tr("Images"), /\.(png|jpe?g|gif|webp|bmp|svg|heic|tiff?)$/i],
    ["zip", () => tr("Archives"), /\.(zip|7z|rar|tar|gz)$/i],
  ];
  const list = $derived(rows.filter((r) => KINDS.find((k) => k[0] === kind)![2].test(r.name)).sort((a, b) => (by === "size" ? b.size - a.size : by === "name" ? a.name.localeCompare(b.name) : b.date - a.date)));
  async function saveAs(r: FileRow) {
    const p = await save({ defaultPath: r.name });
    if (p) app.run(() => api.attSave(r.msg, r.idx, p));
  }
</script>

<div class="v">
  <div class="bar">
    {#each KINDS as [id, l] (id)}<button class:on={kind === id} onclick={() => (kind = id)}>{l()}</button>{/each}
    <span class="grow"></span>
    <select bind:value={by}><option value="date">{tr("Date")}</option><option value="size">{tr("Taille")}</option><option value="name">{tr("Nom")}</option></select>
    <input bind:value={find} placeholder={tr("Nom du fichier, objet, expéditeur")} />
  </div>
  <div class="sc">
    {#each list as r (`${r.msg}-${r.idx}`)}
      <div class="f">
        <button class="o" onclick={() => app.run(() => api.attOpen(r.msg, r.idx))} title={tr("Ouvrir")}><Icon name={/^image/.test(r.mime) ? "image" : "file"} size={20} /><b>{r.name}</b></button>
        <span class="s muted">{size(r.size)}</span>
        <button class="m muted" onclick={() => app.openMessage(r.msg, r.subject)} title={tr("Ouvrir le message")}>{showAddr(r.from)} — {r.subject}</button>
        <span class="d muted">{shortDate(r.date)}</span>
        <button class="ic" title={tr("Enregistrer sous…")} onclick={() => saveAs(r)}><Icon name="save" size={14} /></button>
      </div>
    {:else}<p class="muted pad">{tr("Aucune pièce jointe. Seuls les messages déjà téléchargés sont pris en compte.")}</p>{/each}
  </div>
</div>

<style>
  .v { position: absolute; inset: 0; display: flex; flex-direction: column; background: var(--panel); }
  .bar { display: flex; gap: 3px; padding: 4px 8px; background: var(--chrome); border-bottom: 1px solid var(--chrome-border); align-items: center; }
  .bar button.on { background: var(--selected); font-weight: 600; }
  .bar input { width: 240px; }
  .grow { flex: 1; }
  .sc { flex: 1; overflow: auto; }
  .f { display: flex; align-items: center; gap: 10px; padding: 2px 12px; border-bottom: 1px solid var(--row-border); content-visibility: auto; contain-intrinsic-height: 30px; }
  .f:hover { background: var(--hover); }
  .f button { border: none; background: none; text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .o { flex: 1 1 40%; display: flex; gap: 8px; align-items: center; padding: 4px 0; }
  .o b { font-weight: 500; overflow: hidden; text-overflow: ellipsis; }
  .s { width: 70px; text-align: right; font-size: 12px; }
  .m { flex: 1 1 40%; font-size: 12px; }
  .d { width: 90px; text-align: right; font-size: 12px; }
  .pad { padding: 20px; }
</style>
