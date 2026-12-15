<script lang="ts">
  import { untrack } from "svelte";
  import { api, type Contact, type Field } from "./api";
  import AddrInput from "./AddrInput.svelte";
  import { app } from "./app.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let c: Contact = $state(untrack(() => structuredClone($state.snapshot(app.contactDlg!)) as Contact));
  if (!c.group && !c.emails.length) c.emails = [{ kind: "", value: "" }];
  if (!c.group && !c.phones.length) c.phones = [{ kind: "", value: "" }];
  let cats = $state(untrack(() => c.categories.join(", ")));

  async function photo(e: Event) {
    const f = (e.currentTarget as HTMLInputElement).files?.[0];
    if (!f) return;
    // small square JPEG: address books are synchronised everywhere
    const b = await createImageBitmap(f);
    const s = Math.min(b.width, b.height);
    const k = document.createElement("canvas");
    k.width = k.height = 192;
    k.getContext("2d")!.drawImage(b, (b.width - s) / 2, (b.height - s) / 2, s, s, 0, 0, 192, 192);
    c.photo = k.toDataURL("image/jpeg", 0.85);
  }
  async function save() {
    const n = $state.snapshot(c) as Contact;
    const keep = (l: Field[]) => l.map((x) => ({ ...x, value: x.value.trim() })).filter((x) => x.value);
    n.emails = keep(n.emails);
    n.phones = keep(n.phones);
    n.categories = cats.split(",").map((x) => x.trim()).filter(Boolean);
    if (!n.group) n.name = [n.first, n.last].filter(Boolean).join(" ") || n.name || n.org || n.emails[0]?.value || "";
    if (!n.name.trim()) return void app.toast(tr("Donnez un nom."), true);
    if ((await app.run(() => api.contactSave(n))) !== undefined) app.contactDlg = null;
  }
</script>

{#snippet fields(l: Field[], kinds: [string, string][], type: string)}
  <div class="col">
    {#each l as f, i (i)}
      <div class="r"><select bind:value={f.kind}>{#each kinds as [k, t] (k)}<option value={k}>{t}</option>{/each}{#if !kinds.some(([k]) => k === f.kind)}<option value={f.kind}>{f.kind}</option>{/if}</select>
        <input {type} bind:value={f.value} /><button aria-label={tr("Retirer")} onclick={() => l.splice(i, 1)}>×</button></div>
    {/each}
    <button class="lk" onclick={() => l.push({ kind: "", value: "" })}>+ {tr("Ajouter")}</button>
  </div>
{/snippet}

<Modal title={c.group ? tr("Liste de diffusion") : c.id ? tr("Contact") : tr("Nouveau contact")} onclose={() => (app.contactDlg = null)} width="560px">
  <div class="g">
    {#if c.group}
      <span>{tr("Nom")}</span><input bind:value={c.name} />
      <span>{tr("Membres")}</span><AddrInput bind:list={c.members} label={tr("Membres")} />
    {:else}
      <span>{tr("Photo")}</span>
      <div class="r">{#if c.photo}<img src={c.photo} alt="" />{:else}<Icon name="person" size={44} />{/if}<label class="btn">{tr("Choisir…")}<input type="file" accept="image/*" hidden onchange={photo} /></label>{#if c.photo}<button onclick={() => (c.photo = "")}>{tr("Retirer")}</button>{/if}</div>
      <span>{tr("Prénom, nom")}</span><div class="r"><input bind:value={c.first} /><input bind:value={c.last} /></div>
      <span>{tr("Fonction, société")}</span><div class="r"><input bind:value={c.job} /><input bind:value={c.org} /></div>
      <span class="top">{tr("Courriels")}</span>{@render fields(c.emails, [["", tr("Courriel")], ["home", tr("Privé")], ["work", tr("Travail")]], "email")}
      <span class="top">{tr("Téléphones")}</span>{@render fields(c.phones, [["", tr("Téléphone")], ["cell", tr("Mobile")], ["home", tr("Privé")], ["work", tr("Travail")]], "tel")}
      <span class="top">{tr("Adresse")}</span><textarea rows="2" bind:value={c.address}></textarea>
      <span>{tr("Anniversaire")}</span><input type="date" bind:value={c.birthday} />
      <span>{tr("Site")}</span><input bind:value={c.url} />
    {/if}
    <span>{tr("Catégories")}</span><input bind:value={cats} placeholder={tr("Séparées par des virgules")} />
    <span class="top">{tr("Notes")}</span><textarea rows="3" bind:value={c.note}></textarea>
    <span>{tr("Carnet")}</span><select bind:value={c.cal_id} disabled={c.id > 0}>{#each app.books as b (b.id)}<option value={b.id}>{b.name}</option>{/each}</select>
  </div>
  {#snippet actions()}<button class="primary" onclick={save}>{tr("Enregistrer")}</button><button onclick={() => (app.contactDlg = null)}>{tr("Annuler")}</button>{/snippet}
</Modal>

<style>
  .g { display: grid; grid-template-columns: 110px 1fr; gap: 7px 10px; align-items: center; }
  .g > span { text-align: right; color: var(--muted); font-size: 12px; }
  .top { align-self: start; padding-top: 5px; }
  .r { display: flex; gap: 6px; align-items: center; }
  .r input { flex: 1; min-width: 0; }
  .col { display: flex; flex-direction: column; gap: 4px; align-items: flex-start; }
  .col .r { width: 100%; }
  textarea { font: inherit; resize: vertical; }
  img { width: 44px; height: 44px; border-radius: 50%; object-fit: cover; }
  .btn { border: 1px solid var(--btn-border); background: var(--btn-bg); padding: 3px 10px; }
  .lk { border: none; background: none; color: var(--accent); padding: 0; }
</style>
