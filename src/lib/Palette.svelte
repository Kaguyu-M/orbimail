<script lang="ts">
  // Command palette: actions, folders, contacts, recent messages, all from the keyboard.
  import { api, showAddr, type MsgRow, type Suggestion } from "./api";
  import { app } from "./app.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { folderLabel, mail, roleIcon, VIEWS } from "./mail.svelte";
  import { ACTIONS, menuLabel, type ActionId } from "./shortcuts";
  import { quickEvent, shortDate, soon, unix } from "./when";

  let { run }: { run: (id: ActionId) => void } = $props();
  type Item = { icon: string; label: string; hint: string; go: () => void };
  let text = $state("");
  let at = $state(0);
  let input: HTMLInputElement;
  let msgs: MsgRow[] = $state([]);
  let people: Suggestion[] = $state([]);
  $effect(() => {
    setTimeout(() => input?.focus(), 20);
  });
  $effect(() => {
    const q = text.trim();
    if (q.length < 2) return void ((msgs = []), (people = []));
    const t = setTimeout(() => {
      api.list({ view: "all", search: q, limit: 8, profile: app.prefs.profile || undefined }).then((r) => q === text.trim() && (msgs = r.rows), () => {});
      api.complete(q).then((r) => q === text.trim() && (people = r.slice(0, 4)), () => {});
    }, 150);
    return () => clearTimeout(t);
  });
  const plain = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
  const SKIP = new Set(["palette", "next", "prev", "send", "sendLater"]);
  const fixed = $derived<Item[]>([
    ...ACTIONS.filter((a) => !SKIP.has(a.id)).map((a) => ({ icon: "bolt", label: a.label, hint: menuLabel(app.prefs.keys, a.id), go: () => run(a.id) })),
    ...app.lib.quickaction.map((q, i) => ({ icon: "bolt", label: q.name, hint: i < 9 ? `Ctrl+${i + 1}` : "", go: () => void mail.quick(q) })),
    ...VIEWS.map((v) => ({ icon: v.icon, label: v.label, hint: tr("vue"), go: () => mail.goView(v.id) })),
    ...app.folders.filter((f) => f.selectable).map((f) => ({ icon: roleIcon(f.role), label: folderLabel(f.name, f.role), hint: app.account(f.account_id)?.label ?? "", go: () => mail.go({ folder: f.id, title: folderLabel(f.name, f.role), icon: roleIcon(f.role) }) })),
    ...app.tags.map((t) => ({ icon: "tag", label: t.name, hint: tr("étiquette"), go: () => mail.go({ tag: t.id, title: t.name, icon: "tag" }) })),
    ...app.lib.chat.map((c) => ({ icon: "chat", label: c.name, hint: tr("messagerie"), go: () => app.openChat(c.id) })),
    ...app.lib.template.map((t) => ({ icon: "draft", label: tr("Nouveau message : {name}", { name: t.name }), hint: tr("modèle"), go: () => app.compose({ subject: t.subject ?? "", html: t.html }) })),
    { icon: "outbox", label: tr("Boîte d'envoi"), hint: "", go: () => app.open("outbox") },
    { icon: "note", label: tr("Notes"), hint: "", go: () => app.open("notes") },
    { icon: "attach", label: tr("Pièces jointes"), hint: "", go: () => app.open("files") },
    { icon: "save", label: tr("Sauvegarder…"), hint: "", go: () => app.backupDialog() },
    { icon: "download", label: tr("Importer…"), hint: "", go: () => app.importDialog() },
    { icon: "download", label: tr("Venir de Thunderbird ou d'Outlook…"), hint: "", go: () => (app.migrate = {}) },
    { icon: "plus", label: tr("Ajouter un compte"), hint: "", go: () => (app.accountDlg = {}) },
  ]);
  const items = $derived.by(() => {
    const q = text.trim();
    const w = plain(q).split(/\s+/).filter(Boolean);
    const score = (i: Item) => {
      const l = plain(i.label);
      if (!w.every((x) => `${l} ${plain(i.hint)}`.includes(x))) return -1;
      return (l.startsWith(w[0] ?? "") ? 2 : 0) + (w.every((x) => l.includes(x)) ? 1 : 0);
    };
    const out: Item[] = fixed.map((i) => [score(i), i] as const).filter((x) => x[0] >= 0).sort((a, b) => b[0] - a[0]).slice(0, q ? 8 : 14).map((x) => x[1]);
    for (const p of people) out.push({ icon: "person", label: tr("Écrire à {name}", { name: p.name || p.addr }), hint: p.name ? p.addr : "", go: () => app.compose({ to: p.members?.length ? p.members : [p.name ? `${p.name} <${p.addr}>` : p.addr] }) });
    for (const m of msgs) out.push({ icon: "mail", label: m.subject || tr("(sans objet)"), hint: `${showAddr(m.from)} · ${shortDate(m.date)}`, go: () => app.openMessage(m.id, m.subject) });
    const e = q ? quickEvent(q) : null;
    if (e) out.push({ icon: "calendar", label: tr("Créer l'événement « {name} »", { name: e.title }), hint: soon(unix(e.start)), go: () => app.newEvent(e.start, e.length, { title: e.title, location: e.location }) });
    if (q) out.push({ icon: "search", label: tr("Rechercher « {text} » dans tout le courrier", { text: q }), hint: "", go: () => mail.find(q) });
    return out;
  });
  function go(i: number) {
    const x = items[i];
    app.palette = false;
    x?.go();
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="veil" onclick={(e) => e.target === e.currentTarget && (app.palette = false)}>
  <div class="box" role="dialog" aria-label={tr("Palette de commandes")}>
    <input bind:this={input} bind:value={text} oninput={() => (at = 0)} spellcheck="false" placeholder={tr("Une action, un dossier, une personne, un message, « déjeuner demain 12h »…")}
      onkeydown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") app.palette = false;
        if (e.key === "Enter") (e.preventDefault(), go(at));
        if (e.key === "ArrowDown") (e.preventDefault(), (at = (at + 1) % items.length));
        if (e.key === "ArrowUp") (e.preventDefault(), (at = (at - 1 + items.length) % items.length));
      }} />
    <div class="l">
      {#each items as it, i (i)}<button class:on={i === at} onpointermove={() => (at = i)} onclick={() => go(i)}><Icon name={it.icon} size={17} /><span>{it.label}</span><small class="muted">{it.hint}</small></button>{/each}
    </div>
  </div>
</div>

<style>
  .veil { position: fixed; inset: 0; z-index: 45; background: var(--backdrop); display: flex; justify-content: center; align-items: flex-start; padding-top: 10vh; }
  .box { width: 620px; max-width: 94vw; background: var(--panel); border: 1px solid var(--chrome-border-dark); box-shadow: 0 10px 40px var(--shadow); }
  input { width: 100%; box-sizing: border-box; padding: 11px 14px; font-size: 15px; border: none !important; border-bottom: 1px solid var(--chrome-border) !important; border-radius: 0; box-shadow: none !important; }
  .l { max-height: 56vh; overflow: auto; padding: 4px 0; }
  button { display: flex; gap: 10px; align-items: center; width: 100%; border: none; border-radius: 0; background: none; padding: 6px 14px; text-align: left; }
  button.on { background: var(--selected) !important; }
  span { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
