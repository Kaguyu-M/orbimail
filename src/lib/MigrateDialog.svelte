<script lang="ts">
  // Coming from Thunderbird or Outlook: choose the source, what to take, then follow the import.
  import { listen } from "@tauri-apps/api/event";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { onMount, untrack } from "svelte";
  import { api, errKind, errText, type Account, type MigrateDone, type MigrateScan, type MigrateSource } from "./api";
  import { app } from "./app.svelte";
  import { i18n, tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import { size as size } from "./when";

  let sources = $state<MigrateSource[] | null>(null);
  let from = $state<MigrateSource | null>(null);
  let scan = $state<MigrateScan | null>(null);
  let folders = $state<string[]>([]);
  let contacts = $state(true);
  let events = $state(true);
  let password = $state("");
  /** the file asks for its password */
  let locked = $state(false);
  let busy = $state<"" | "scan" | "run">("");
  let got = $state({ done: 0, total: 0 });
  let result = $state<MigrateDone | null>(null);
  let error = $state("");
  const isPst = $derived(from?.kind === "outlook");
  const n = (x: number) => x.toLocaleString(i18n.lang);
  const local = $derived(scan?.folders.filter((f) => !f.remote) ?? []);
  const remote = $derived(scan?.folders.filter((f) => f.remote) ?? []);
  const nothing = $derived(!!scan && !scan.folders.length && !scan.contacts && !scan.events && !scan.accounts.length);
  const chosen = $derived(folders.length > 0 || (contacts && !!scan?.contacts) || (events && !!scan?.events));

  onMount(() => {
    const un = listen<typeof got>("migrate-progress", (e) => (got = e.payload));
    const given = untrack(() => app.migrate!);
    if (given.path) void look({ kind: "outlook", path: given.path, name: given.path.split(/[\\/]/).pop()! });
    else api.migrateSources().then((s) => (sources = s), () => (sources = []));
    return () => void un.then((u) => u());
  });
  const close = () => void (app.migrate = null);

  async function look(s: MigrateSource) {
    from = s;
    error = "";
    busy = "scan";
    try {
      scan = await api.migrateScan(s.kind, s.path, password);
      folders = scan.folders.filter((f) => !f.remote).map((f) => f.id);
      locked = false;
    } catch (e) {
      if (errKind(e) === "auth") {
        error = locked ? tr("Mot de passe incorrect.") : "";
        locked = true;
      } else error = errText(e);
    }
    busy = "";
  }
  async function browse(kind: "thunderbird" | "outlook") {
    const p = await openDialog(kind === "outlook" ? { filters: [{ name: "Outlook (.pst)", extensions: ["pst"] }] } : { directory: true });
    if (typeof p === "string") await look({ kind, path: p, name: p.split(/[\\/]/).pop()! });
  }
  function back() {
    [from, scan, error, password, locked] = [null, null, "", "", false];
    if (!sources) api.migrateSources().then((s) => (sources = s), () => (sources = []));
  }
  async function run() {
    busy = "run";
    error = "";
    got = { done: 0, total: 0 };
    try {
      result = await api.migrateRun(from!.kind, from!.path, password, { folders: $state.snapshot(folders), contacts, events });
      await app.loadFolders();
    } catch (e) {
      error = errText(e);
    }
    busy = "";
  }
  // the profile and the other choices of Orbimail are not those of the other program
  const add = (a: Account) => void (app.accountDlg = Object.fromEntries(Object.entries($state.snapshot(a) as Account).filter(([k, v]) => k !== "profile" && v !== "" && !(Array.isArray(v) && !v.length))) as Partial<Account>);
  const missing = $derived(scan?.accounts.filter((a) => !app.accounts.some((x) => x.email.toLowerCase() === a.email.toLowerCase())) ?? []);
  const toggle = (l: typeof local, on: boolean) => (folders = on ? [...new Set([...folders, ...l.map((f) => f.id)])] : folders.filter((id) => !l.some((f) => f.id === id)));
</script>

{#snippet list(title: string, l: typeof local)}
  {#if l.length}
    <label class="all"><input type="checkbox" checked={l.every((f) => folders.includes(f.id))} onchange={(e) => toggle(l, e.currentTarget.checked)} /> <b>{title}</b></label>
    <div class="list">
      {#each l as f (f.id)}<label><input type="checkbox" bind:group={folders} value={f.id} /> <span class="t">{f.name}</span><span class="muted small">{f.count >= 0 ? tr("{n} message(s)", { n: n(f.count) }) : size(f.size)}</span></label>{/each}
    </div>
  {/if}
{/snippet}

<!-- an account being added takes the place of this window, which comes back after it -->
{#if !app.accountDlg}
  <Modal title={tr("Venir de Thunderbird ou d'Outlook")} onclose={() => !busy && close()} width="560px">
    <div class="mig">
      {#if result}
        <p><b>{result.cancelled ? tr("Import arrêté : ce qui était déjà repris est conservé.") : tr("Import terminé.")}</b></p>
        <ul>
          <li>{tr("{n} message(s)", { n: n(result.mails) })}{#if result.known}{" "}<span class="muted">{tr("({n} déjà présents)", { n: n(result.known) })}</span>{/if}</li>
          <li>{tr("{n} contact(s)", { n: n(result.contacts) })}</li>
          <li>{tr("{n} événement(s) et tâche(s)", { n: n(result.events) })}</li>
          {#if result.lost}<li class="err">{tr("{n} élément(s) illisible(s), non repris", { n: n(result.lost) })}</li>{/if}
        </ul>
        <p class="muted small">{tr("Les messages sont dans les dossiers locaux, les contacts et les agendas dans des carnets et agendas du même nom.")}</p>
        {#if missing.length}
          <p>{tr("Comptes trouvés, à ajouter avec leur mot de passe :")}</p>
          <div class="src">{#each missing as a (a.email)}<button onclick={() => add(a)}><Icon name="plus" size={16} /> <span class="t">{a.email}</span></button>{/each}</div>
        {/if}
      {:else if busy === "run"}
        <p>{tr("Import en cours…")}</p>
        <progress max="1" value={got.total ? got.done / got.total : undefined}></progress>
        <p class="muted small">{got.total ? (isPst ? tr("{n} sur {total}", { n: n(got.done), total: n(got.total) }) : tr("{n} sur {total}", { n: size(got.done), total: size(got.total) })) : "…"}</p>
      {:else if scan}
        <p class="muted">{from!.name}</p>
        {#if nothing}<p>{tr("Rien à reprendre ici.")}</p>{/if}
        {@render list(tr("Dossiers de courrier"), local)}
        {@render list(tr("Copies de dossiers qui sont sur un serveur (inutile si vous ajoutez le compte)"), remote)}
        {#if scan.contacts}<label class="all"><input type="checkbox" bind:checked={contacts} /> {tr("{n} contact(s)", { n: n(scan.contacts) })}</label>{/if}
        {#if scan.events}<label class="all"><input type="checkbox" bind:checked={events} /> {tr("{n} événement(s) et tâche(s)", { n: n(scan.events) })}</label>{/if}
        {#if missing.length}
          <p class="accs">{tr("Comptes trouvés, à ajouter avec leur mot de passe :")}</p>
          <div class="src">{#each missing as a (a.email)}<button onclick={() => add(a)}><Icon name="plus" size={16} /> <span class="t">{a.email}</span></button>{/each}</div>
        {/if}
      {:else if busy === "scan"}
        <p>{tr("Lecture en cours…")}</p><progress></progress>
      {:else if locked}
        <p>{tr("Ce fichier Outlook est protégé par un mot de passe.")}</p>
        <form onsubmit={(e) => (e.preventDefault(), look(from!))}>
          <!-- svelte-ignore a11y_autofocus -->
          <input type="password" aria-label={tr("Mot de passe")} autofocus bind:value={password} />
        </form>
      {:else}
        <p>{tr("Orbimail reprend le courrier, les contacts, les agendas et les tâches. Rien n'est modifié dans l'autre programme.")}</p>
        <div class="src">
          {#each sources ?? [] as s (s.path)}<button onclick={() => look(s)}><Icon name="download" size={16} /> <span class="t">{s.name}</span></button>{/each}
          <button onclick={() => browse("thunderbird")}><Icon name="folder" size={16} /> <span class="t">{tr("Choisir un profil Thunderbird…")}</span></button>
          <button onclick={() => browse("outlook")}><Icon name="folder" size={16} /> <span class="t">{tr("Choisir un fichier Outlook (.pst)…")}</span></button>
        </div>
        {#if sources && !sources.length}<p class="muted small">{tr("Aucune installation trouvée automatiquement sur cet ordinateur.")}</p>{/if}
        <p class="muted small">{tr("Outlook n'a pas de fichier .pst pour un compte en ligne : ajoutez le compte, ou exportez d'abord depuis Outlook (Fichier → Ouvrir et exporter → Importer/Exporter).")}</p>
      {/if}
      {#if error}<p class="err">{error}</p>{/if}
    </div>
    {#snippet actions()}
      {#if result}<button class="primary" onclick={close}>{tr("Fermer")}</button>
      {:else if busy === "run"}<button onclick={() => api.migrateStop()}>{tr("Arrêter")}</button>
      {:else if scan}<button onclick={back}>{tr("Retour")}</button><button class="primary" disabled={!chosen} onclick={run}>{tr("Importer")}</button>
      {:else if locked}<button onclick={back}>{tr("Retour")}</button><button class="primary" disabled={!!busy || !password} onclick={() => look(from!)}>{tr("Ouvrir")}</button>
      {:else}<button disabled={!!busy} onclick={close}>{tr("Annuler")}</button>{/if}
    {/snippet}
  </Modal>
{/if}

<style>
  p { margin: 0 0 9px; line-height: 1.5; }
  ul { margin: 0 0 9px; padding-left: 20px; line-height: 1.6; }
  .err { color: var(--danger); }
  progress { width: 100%; height: 10px; margin-bottom: 8px; accent-color: var(--accent); }
  .src { display: flex; flex-direction: column; gap: 6px; margin-bottom: 10px; }
  .src button { display: flex; align-items: center; gap: 8px; text-align: left; padding: 7px 10px; }
  .t { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  label { display: flex; align-items: center; gap: 7px; }
  .all { margin: 8px 0 4px; }
  .list { max-height: 190px; overflow: auto; border: 1px solid var(--chrome-border); border-radius: 4px; padding: 4px 8px; }
  .list label { padding: 3px 0; }
  .accs { margin-top: 12px; }
  form input { width: 100%; }
</style>
