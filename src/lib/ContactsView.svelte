<script lang="ts">
  import { api, emptyContact, type Contact } from "./api";
  import { app } from "./app.svelte";
  import { book, duplicates, merge, nameOf } from "./contacts.svelte";
  import { locale, tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { mail } from "./mail.svelte";
  import { fromIso } from "./when";

  let find = $state("");
  let sel: number[] = $state([]);
  $effect(() => {
    void app.calTick;
    book.load();
  });
  const plain = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
  const list = $derived.by(() => {
    const w = plain(find).split(/\s+/).filter(Boolean);
    const l = book.list.filter((c) => !w.length || w.every((x) => plain([nameOf(c), c.org, c.job, c.note, c.address, ...c.emails.map((e) => e.value), ...c.phones.map((e) => e.value)].join(" ")).includes(x)));
    if (book.at === "birthdays") return l.sort((a, b) => next(a) - next(b));
    return l.sort((a, b) => nameOf(a).localeCompare(nameOf(b), locale(), { sensitivity: "base" }));
  });
  const cur = $derived(book.all.find((c) => c.id === sel[sel.length - 1]));
  /** days before the next birthday */
  function next(c: Contact): number {
    const m = c.birthday.match(/(\d{2})-?(\d{2})$/);
    if (!m) return 999;
    const t = new Date();
    const d = new Date(t.getFullYear(), +m[1] - 1, +m[2]);
    if (d < new Date(t.getFullYear(), t.getMonth(), t.getDate())) d.setFullYear(t.getFullYear() + 1);
    return Math.round((d.getTime() - t.getTime()) / 864e5);
  }
  const birthday = (s: string) => {
    const m = s.match(/^(\d{4}|--)-?(\d{2})-?(\d{2})$/);
    return m ? fromIso(`2000-${m[2]}-${m[3]}`).toLocaleDateString(locale(), { day: "numeric", month: "long" }) + (m[1] === "--" ? "" : ` ${m[1]}`) : s;
  };
  function pick(e: MouseEvent, c: Contact) {
    if (e.ctrlKey) sel = sel.includes(c.id) ? sel.filter((x) => x !== c.id) : [...sel, c.id];
    else if (e.shiftKey && sel.length) {
      const l = list.map((x) => x.id);
      const [a, b] = [l.indexOf(sel[0]), l.indexOf(c.id)].sort((x, y) => x - y);
      sel = [sel[0], ...l.slice(a, b + 1).filter((x) => x !== sel[0])];
    } else sel = [c.id];
  }
  const chosen = $derived(book.all.filter((c) => sel.includes(c.id)));
  const to = (c: Contact) => (c.group ? c.members : c.emails[0] ? [`${nameOf(c)} <${c.emails[0].value}>`] : []);
  function create(group = false) {
    const b = app.books.find((x) => x.id === book.at) ?? app.books[0];
    if (b) app.contactDlg = { ...emptyContact(b.id), group, members: group ? chosen.flatMap(to) : [] };
  }
  async function remove() {
    if (chosen.length && (await app.confirm(tr("Supprimer {n} contact(s) ?", { n: chosen.length })))) {
      await app.run(() => api.contactDelete([...sel]));
      sel = [];
    }
  }
  async function dedupe(groups: Contact[][]) {
    const n = groups.reduce((x, g) => x + g.length - 1, 0);
    if (!n) return void app.toast(tr("Aucun doublon."));
    if (!(await app.confirm(tr("Fusionner {n} fiche(s) en double ? Les informations sont réunies dans la première fiche.", { n }), tr("Fusionner")))) return;
    for (const g of groups) {
      if ((await app.run(() => api.contactSave(merge(g)))) === undefined) return;
      await app.run(() => api.contactDelete(g.slice(1).map((c) => c.id)));
    }
    app.toast(tr("{n} fiche(s) fusionnée(s).", { n }));
  }
</script>

<div class="v">
  <div class="bar">
    <button class="primary" onclick={() => create()}><Icon name="plus" size={13} /> {tr("Contact")}</button>
    <button onclick={() => create(true)}><Icon name="people" /> {tr("Liste")}</button>
    <button disabled={!chosen.length} onclick={() => app.compose({ to: chosen.flatMap(to) })}><Icon name="compose" /> {tr("Écrire")}</button>
    <button disabled={!chosen.length} onclick={() => app.newEvent(undefined, 60, { attendees: chosen.filter((c) => c.emails[0]).map((c) => ({ name: nameOf(c), email: c.emails[0].value, status: "" })) })}><Icon name="calendar" /> {tr("Inviter")}</button>
    <button disabled={!chosen.length} title={tr("Supprimer")} onclick={remove}><Icon name="trash" /></button>
    {#if chosen.length > 1}<button onclick={() => dedupe([chosen])}>{tr("Fusionner")}</button>{:else}<button onclick={() => dedupe(duplicates(book.all))}>{tr("Doublons")}</button>{/if}
    <span class="grow"></span>
    <input bind:value={find} placeholder={tr("Rechercher un contact")} />
  </div>
  <div class="two">
    <div class="list">
      {#each list as c (c.id)}
        <button class="c" class:on={sel.includes(c.id)} onclick={(e) => pick(e, c)} ondblclick={() => (app.contactDlg = $state.snapshot(c) as Contact)}>
          {#if c.photo}<img src={c.photo} alt="" />{:else}<Icon name={c.group ? "people" : "person"} size={28} />{/if}
          <span class="n"><b>{nameOf(c)}</b><span class="muted">{c.group ? tr("{n} membres", { n: c.members.length }) : book.at === "birthdays" ? birthday(c.birthday) : [c.emails[0]?.value, c.org].filter(Boolean).join(" · ")}</span></span>
        </button>
      {:else}<p class="muted pad">{find ? tr("Aucun contact ne correspond.") : tr("Aucun contact. Ajoutez-en un, importez un fichier (vCard, CSV) ou reliez un carnet CardDAV.")}</p>{/each}
    </div>
    <div class="card">
      {#if cur && chosen.length === 1}
        <div class="top">{#if cur.photo}<img src={cur.photo} alt="" />{:else}<Icon name={cur.group ? "people" : "person"} size={72} />{/if}
          <div><h2>{nameOf(cur)}</h2><div class="muted">{[cur.job, cur.org].filter(Boolean).join(", ")}</div><div class="muted">{cur.categories.join(", ")}</div></div>
          <button onclick={() => (app.contactDlg = $state.snapshot(cur) as Contact)}><Icon name="edit" /> {tr("Modifier")}</button></div>
        {#if cur.group}{#each cur.members as m (m)}<div class="l"><span>{tr("Membre")}</span><span>{m}</span></div>{/each}{/if}
        {#each cur.emails as e (e.value)}<div class="l"><span>{e.kind || tr("Courriel")}</span><button class="lk" onclick={() => app.compose({ to: [`${nameOf(cur)} <${e.value}>`] })}>{e.value}</button></div>{/each}
        {#each cur.phones as e (e.value)}<div class="l"><span>{e.kind || tr("Téléphone")}</span><button class="lk" onclick={() => app.openLink(`tel:${e.value}`)}>{e.value}</button></div>{/each}
        {#if cur.address}<div class="l"><span>{tr("Adresse")}</span><span class="pre">{cur.address}</span></div>{/if}
        {#if cur.birthday}<div class="l"><span>{tr("Anniversaire")}</span><span>{birthday(cur.birthday)}</span></div>{/if}
        {#if cur.url}<div class="l"><span>{tr("Site")}</span><button class="lk" onclick={() => app.openLink(/^https?:/i.test(cur.url) ? cur.url : `https://${cur.url}`)}>{cur.url}</button></div>{/if}
        {#if cur.note}<div class="l"><span>{tr("Notes")}</span><span class="pre">{cur.note}</span></div>{/if}
        <div class="l"><span>{tr("Carnet")}</span><span>{app.cals.find((b) => b.id === cur.cal_id)?.name}</span></div>
        {#if cur.emails[0]}<button class="all" onclick={() => mail.find(cur.emails.map((e) => `de:${e.value}`)[0])}><Icon name="mail" /> {tr("Messages reçus de cette personne")}</button>{/if}
      {:else if chosen.length > 1}<p class="muted pad">{tr("{n} sélectionnés", { n: chosen.length })}</p>{/if}
    </div>
  </div>
</div>

<style>
  .v { position: absolute; inset: 0; display: flex; flex-direction: column; background: var(--panel); }
  .bar { display: flex; gap: 4px; align-items: center; padding: 4px 8px; background: var(--chrome); border-bottom: 1px solid var(--chrome-border); }
  .bar button { display: flex; gap: 5px; align-items: center; padding: 3px 9px; }
  .bar input { width: 220px; }
  .grow { flex: 1; }
  .two { flex: 1; display: flex; min-height: 0; }
  .list { width: 340px; overflow: auto; border-right: 1px solid var(--chrome-border); }
  .c { display: flex; gap: 9px; align-items: center; width: 100%; padding: 5px 10px; border: none; border-bottom: 1px solid var(--row-border); border-radius: 0; background: none; text-align: left; }
  .c:hover { background: var(--hover); }
  .c.on { background: var(--selected); }
  .c img { width: 28px; height: 28px; border-radius: 50%; object-fit: cover; }
  .n { min-width: 0; display: flex; flex-direction: column; }
  .n b, .n span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .n b { font-weight: 500; }
  .n span { font-size: 11.5px; }
  .card { flex: 1; overflow: auto; padding: 20px 26px; user-select: text; }
  .top { display: flex; gap: 16px; align-items: center; margin-bottom: 16px; }
  .top > div { flex: 1; }
  .top img { width: 72px; height: 72px; border-radius: 50%; object-fit: cover; }
  .top button, .all { display: flex; gap: 5px; align-items: center; }
  h2 { margin: 0; font-size: 20px; font-weight: 600; }
  .l { display: flex; gap: 14px; padding: 5px 0; border-bottom: 1px solid var(--row-border); }
  .l > span:first-child { width: 110px; text-align: right; color: var(--muted); flex: 0 0 auto; }
  .lk { border: none; background: none; padding: 0; color: var(--accent); }
  .pre { white-space: pre-wrap; }
  .pad { padding: 16px; }
  .all { margin-top: 14px; }
</style>
