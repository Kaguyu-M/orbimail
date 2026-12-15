<script lang="ts">
  // Rules (on arrival) and quick actions (one click): both are lists of actions.
  import { api, type Action, type QuickAction, type Rule } from "./api";
  import { app } from "./app.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { folderLabel, mail } from "./mail.svelte";

  let { quick = false }: { quick?: boolean } = $props();
  const kind = $derived(quick ? ("quickaction" as const) : ("rule" as const));
  const list = $derived((quick ? app.lib.quickaction : app.lib.rule) as (Rule & QuickAction)[]);
  let cur = $state(-1);
  const r = $derived(list[cur]);
  $effect(() => {
    if (cur < 0 && list.length) cur = list.length - 1;
  });

  const FIELDS: [string, () => string][] = [["from", () => tr("Expéditeur")], ["to", () => tr("Destinataire")], ["subject", () => tr("Objet")], ["body", () => tr("Texte")], ["any", () => tr("N'importe où")], ["attachment", () => tr("Pièce jointe")], ["newsletter", () => tr("Lettre d'information")], ["size", () => tr("Taille (Ko)")]];
  const OPS: [string, () => string][] = [["contains", () => tr("contient")], ["notcontains", () => tr("ne contient pas")], ["is", () => tr("est")], ["starts", () => tr("commence par")], ["ends", () => tr("finit par")], ["regex", () => tr("correspond à l'expression")]];
  const ACTIONS: [string, () => string][] = [
    ["move", () => tr("Déplacer vers")], ["copy", () => tr("Copier vers")], ["tag", () => tr("Étiqueter")], ["untag", () => tr("Retirer l'étiquette")], ["read", () => tr("Marquer comme lu")], ["star", () => tr("Suivre")], ["pin", () => tr("Épingler")],
    ["archive", () => tr("Archiver")], ["snooze", () => tr("Reporter de (heures)")], ["watch", () => tr("Attendre une réponse (jours)")], ["forward", () => tr("Transférer à")], ["mute", () => tr("Ignorer la conversation")], ["junk", () => tr("Indésirable")], ["trash", () => tr("Mettre à la corbeille")],
  ];
  let timer: ReturnType<typeof setTimeout>;
  function changed(now = r) {
    clearTimeout(timer);
    const n = $state.snapshot(now);
    timer = setTimeout(() => app.run(() => api.libSave(kind, n)), 300);
  }
  function add() {
    const id = crypto.randomUUID();
    if (quick) app.lib.quickaction.push({ id, name: tr("Nouvelle action"), actions: [{ kind: "read" }, { kind: "archive" }], pos: list.length });
    else app.lib.rule.push({ id, name: tr("Nouvelle règle"), enabled: true, all: true, conds: [{ field: "from", op: "contains", value: "" }], actions: [], stop: false, account_id: "", pos: list.length });
    cur = list.length - 1;
    changed(list[cur]);
  }
  async function remove() {
    if (!(await app.confirm(tr("Supprimer « {name} » ?", { name: r.name })))) return;
    clearTimeout(timer);
    await app.run(() => api.libDelete(kind, r.id));
    cur = -1;
    app.loadLib();
  }
  async function move(step: number) {
    const l = (quick ? app.lib.quickaction : app.lib.rule) as QuickAction[];
    const to = cur + step;
    if (to < 0 || to >= l.length) return;
    [l[cur], l[to]] = [l[to], l[cur]];
    cur = to;
    for (const [i, x] of list.entries()) {
      x.pos = i;
      await app.run(() => api.libSave(kind, $state.snapshot(x)));
    }
  }
  function setAction(a: Action, k: string) {
    for (const x of ["folder_id", "tag", "until", "relative", "text"] as const) delete a[x];
    a.kind = k;
    if (k === "move" || k === "copy") a.folder_id = app.folders.find((f) => f.selectable && f.role !== "inbox")?.id;
    if (k === "tag" || k === "untag") a.tag = app.tags[0]?.id;
    if (k === "snooze") (a.until = 4 * 60), (a.relative = true);
    if (k === "watch") (a.until = 3 * 1440), (a.relative = true);
    if (k === "forward") a.text = "";
    changed();
  }
  async function run() {
    const f = mail.place.folder ?? app.folders.find((x) => x.role === "inbox")?.id;
    if (!f) return;
    const n = await app.run(() => api.rulesRun(f, r.id));
    if (n !== undefined) app.toast(tr("{n} message(s) traité(s).", { n }));
  }
  const folders = $derived(app.folders.filter((f) => f.selectable && app.account(f.account_id)?.kind !== "rss"));
</script>

<div class="two">
  <div class="list">
    {#each list as x, i (x.id)}<button class:on={i === cur} class:off={!quick && !x.enabled} onclick={() => (cur = i)}><Icon name={quick ? "bolt" : "rule"} /> <span>{x.name}</span>{#if quick && i < 9}<span class="muted">Ctrl+{i + 1}</span>{/if}</button>{/each}
    <div class="r"><button onclick={add}><Icon name="plus" size={12} /> {tr("Ajouter")}</button><button aria-label={tr("Monter")} onclick={() => move(-1)} disabled={cur < 1}>↑</button><button aria-label={tr("Descendre")} onclick={() => move(1)} disabled={cur < 0 || cur >= list.length - 1}>↓</button></div>
  </div>
  {#if r}
    <div class="ed">
      <div class="r"><input class="nm" bind:value={r.name} oninput={() => changed()} />{#if !quick}<label><input type="checkbox" bind:checked={r.enabled} onchange={() => changed()} /> {tr("Active")}</label>{/if}<button onclick={remove} title={tr("Supprimer")}><Icon name="trash" size={14} /></button></div>
      {#if !quick}
        <div class="r"><span>{tr("Pour")}</span><select bind:value={r.account_id} onchange={() => changed()}><option value="">{tr("tous les comptes")}</option>{#each app.mailAccounts as a (a.id)}<option value={a.id}>{a.label}</option>{/each}</select>
          <select value={r.all ? "1" : ""} onchange={(e) => { r.all = !!e.currentTarget.value; changed(); }}><option value="1">{tr("si toutes les conditions sont vraies")}</option><option value="">{tr("si une des conditions est vraie")}</option></select></div>
        {#each r.conds as c, i (i)}
          <div class="r">
            <select bind:value={c.field} onchange={() => { if (c.field === "attachment" || c.field === "newsletter") c.value = "yes"; if (c.field === "size") c.op = "more"; changed(); }}>{#each FIELDS as [k, l] (k)}<option value={k}>{l()}</option>{/each}</select>
            {#if c.field === "attachment" || c.field === "newsletter"}<select bind:value={c.value} onchange={() => changed()}><option value="yes">{tr("oui")}</option><option value="no">{tr("non")}</option></select>
            {:else if c.field === "size"}<select bind:value={c.op} onchange={() => changed()}><option value="more">{tr("plus de")}</option><option value="less">{tr("moins de")}</option></select><input type="number" bind:value={() => Number(c.value), (v) => (c.value = String(v))} oninput={() => changed()} />
            {:else}<select bind:value={c.op} onchange={() => changed()}>{#each OPS as [k, l] (k)}<option value={k}>{l()}</option>{/each}</select><input class="gr" bind:value={c.value} oninput={() => changed()} />{/if}
            <button aria-label={tr("Retirer")} onclick={() => { r.conds.splice(i, 1); changed(); }}>×</button>
          </div>
        {/each}
        <button class="lk" onclick={() => { r.conds.push({ field: "subject", op: "contains", value: "" }); changed(); }}>+ {tr("Condition")}</button>
      {/if}
      <b>{tr("Actions")}</b>
      {#each r.actions as a, i (i)}
        <div class="r">
          <select value={a.kind} onchange={(e) => setAction(a, e.currentTarget.value)}>{#each ACTIONS as [k, l] (k)}<option value={k}>{l()}</option>{/each}</select>
          {#if a.kind === "move" || a.kind === "copy"}<select class="gr" bind:value={a.folder_id} onchange={() => changed()}>{#each folders as f (f.id)}<option value={f.id}>{folderLabel(f.name, f.role)} — {app.account(f.account_id)?.label}</option>{/each}</select>
          {:else if a.kind === "tag" || a.kind === "untag"}<select bind:value={a.tag} onchange={() => changed()}>{#each app.tags as t (t.id)}<option value={t.id}>{t.name}</option>{/each}</select>
          {:else if a.kind === "snooze"}<input type="number" min="1" value={(a.until ?? 0) / 60} oninput={(e) => { a.until = Number(e.currentTarget.value) * 60; a.relative = true; changed(); }} />
          {:else if a.kind === "watch"}<input type="number" min="1" value={(a.until ?? 0) / 1440} oninput={(e) => { a.until = Number(e.currentTarget.value) * 1440; a.relative = true; changed(); }} />
          {:else if a.kind === "forward"}<input class="gr" type="email" bind:value={a.text} oninput={() => changed()} />{/if}
          <button aria-label={tr("Retirer")} onclick={() => { r.actions.splice(i, 1); changed(); }}>×</button>
        </div>
      {/each}
      <button class="lk" onclick={() => { r.actions.push({ kind: "read" }); changed(); }}>+ {tr("Action")}</button>
      {#if !quick}<label><input type="checkbox" bind:checked={r.stop} onchange={() => changed()} /> {tr("Ne pas appliquer les règles suivantes")}</label>
        <button class="run" onclick={run}>{tr("Appliquer maintenant au dossier affiché")}</button>{/if}
    </div>
  {:else}<p class="muted pad">{quick ? tr("Une action rapide enchaîne plusieurs actions en un clic ou avec Ctrl+1 à Ctrl+9.") : tr("Une règle range, étiquette ou transfère les messages dès leur arrivée.")}</p>{/if}
</div>

<style>
  .two { display: flex; gap: 12px; min-height: 340px; }
  .list { width: 200px; display: flex; flex-direction: column; border-right: 1px solid var(--chrome-border); padding-right: 8px; }
  .list > button { display: flex; gap: 6px; align-items: center; border: none; background: none; border-radius: 0; text-align: left; padding: 4px 6px; }
  .list > button span:first-of-type { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .list > button:hover { background: var(--hover); }
  .list > button.on { background: var(--selected); }
  .off span { color: var(--text-disabled); }
  .list .r { margin-top: auto; padding-top: 8px; }
  .ed { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 7px; align-items: flex-start; }
  .r { display: flex; gap: 6px; align-items: center; width: 100%; flex-wrap: wrap; }
  .nm { flex: 1; font-weight: 600; }
  .gr { flex: 1; min-width: 100px; }
  .r input[type="number"] { width: 80px; }
  label { display: flex; gap: 5px; align-items: center; }
  .lk { border: none; background: none; color: var(--accent); padding: 0; }
  .run { margin-top: auto; }
  .pad { padding: 10px; }
</style>
