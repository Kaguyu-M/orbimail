<script lang="ts">
  import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
  import { api, type CertInfo, type KeyInfo, type SpamState } from "./api";
  import { app } from "./app.svelte";
  import { i18n, resolveLang, tr, type LangPref } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import type { Quiet } from "./prefs";
  import { UI_THEMES } from "./themes";
  import RulesPanel from "./RulesPanel.svelte";
  import { ACTIONS, comboOf, keysOf, label, type ActionId } from "./shortcuts";
  import TextsPanel from "./TextsPanel.svelte";
  import { date } from "./when";

  const TABS: [string, () => string, string][] = [
    ["general", () => tr("Général"), "settings"], ["accounts", () => tr("Comptes"), "mail"], ["read", () => tr("Lecture"), "mail_open"], ["write", () => tr("Rédaction"), "compose"], ["signatures", () => tr("Signatures"), "sign"], ["texts", () => tr("Modèles"), "draft"],
    ["rules", () => tr("Règles"), "rule"], ["quick", () => tr("Actions"), "bolt"], ["calendar", () => tr("Agenda"), "calendar"], ["security", () => tr("Sécurité"), "shield"], ["keys", () => tr("Raccourcis"), "keyboard"], ["advanced", () => tr("Avancé"), "tools"],
  ];
  const p = app.prefs;
  const save = app.savePrefs;
  const at = $derived(app.settings || "general");
  let auto = $state(false);
  let secret = $state("");
  let keys: KeyInfo[] = $state([]);
  let certs: CertInfo[] = $state([]);
  let vault = $state(false);
  let working = $state(false);
  let junk: SpamState | null = $state(null);
  let tkey = $state("");
  let hasKey = $state(false);
  let texts: "template" | "quicktext" = $state("template");
  $effect(() => {
    if (at === "general") api.autostart().then((x) => (auto = x), () => {});
    if (at === "read") {
      api.spamState().then((x) => (junk = x), () => {});
      api.secretHas("translate-key").then((x) => (hasKey = x), () => {});
    }
    if (at === "security") {
      api.pgpList().then((x) => (keys = x), () => {});
      api.smimeList().then((x) => (certs = x), () => {});
      api.vaultOn().then((x) => (vault = x), () => {});
    }
  });
  async function lang(v: string) {
    p.lang = v as LangPref;
    i18n.lang = resolveLang(p.lang);
    save();
    await api.setLang(i18n.lang);
  }
  const profiles = $derived([...new Set(["pro", "perso", ...app.profiles])]);
  const quiet = (id: string): Quiet => p.quiet[id] ?? { on: false, from: "19:00", to: "08:00", weekend: true };
  function setQuiet(id: string, v: Partial<Quiet>) {
    p.quiet = { ...p.quiet, [id]: { ...quiet(id), ...v } };
    save();
  }
  export const profileName = (id: string) => (id === "pro" ? tr("Professionnel") : id === "perso" ? tr("Personnel") : id);
  async function move(i: number, step: number) {
    const l = app.accounts.filter((a) => a.kind !== "rss" && a.kind !== "local");
    const j = i + step;
    if (j < 0 || j >= l.length) return;
    [l[i], l[j]] = [l[j], l[i]];
    await app.run(() => api.accountsOrder(l.map((a) => a.id)));
    app.accounts = (await api.boot()).accounts;
  }
  async function saveSecret(id: string, value: string) {
    if (await app.run(async () => (await api.secretSet(id, value.trim()), true))) {
      secret = "";
      app.toast(value.trim() ? tr("Clé enregistrée dans le trousseau.") : tr("Clé effacée."));
    }
  }
  // ---- shortcuts
  let catching: ActionId | null = $state(null);
  function caught(e: KeyboardEvent) {
    if (!catching) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") return void (catching = null);
    const c = comboOf(e);
    if (!c) return;
    const other = ACTIONS.find((a) => a.id !== catching && keysOf(p.keys, a.id).includes(c));
    if (other) p.keys = { ...p.keys, [other.id]: keysOf(p.keys, other.id).filter((x) => x !== c) };
    p.keys = { ...p.keys, [catching]: [c] };
    if (other) app.toast(tr("Raccourci retiré de « {name} ».", { name: other.label }));
    catching = null;
    save();
  }
  // ---- OpenPGP
  async function makeKey() {
    const a = app.mailAccounts[0];
    const email = await app.askText(tr("Nouvelle paire de clés"), tr("Adresse"), a?.email ?? "");
    if (!email?.trim()) return;
    if (await app.run(async () => (await api.pgpGenerate(app.accounts.find((x) => x.email === email.trim())?.name ?? "", email.trim()), true))) keys = await api.pgpList();
  }
  async function importKey() {
    const t = await app.askText(tr("Importer une clé"), tr("Collez la clé (-----BEGIN PGP…)"), "", "area");
    if (!t?.trim()) return;
    const pass = t.includes("PRIVATE KEY") ? ((await app.askText(tr("Importer une clé"), tr("Phrase secrète de la clé privée"), "", "password")) ?? "") : "";
    const n = await app.run(() => api.pgpImport(t, pass));
    if (n !== undefined) (app.toast(tr("{n} clé(s) importée(s).", { n })), (keys = await api.pgpList()));
  }
  // ---- S/MIME
  async function importCert() {
    const path = await openDialog({ filters: [{ name: tr("Certificats"), extensions: ["p12", "pfx", "cer", "crt", "pem", "der", "p7b"] }] });
    if (typeof path !== "string") return;
    const own = /\.(p12|pfx)$/i.test(path);
    const pass = own ? await app.askText(tr("Importer un certificat"), tr("Mot de passe du fichier"), "", "password") : "";
    if (pass === null) return;
    const n = await app.run(() => api.smimeImport(path, pass));
    if (n !== undefined) (app.toast(tr("{n} certificat(s) importé(s).", { n })), (certs = await api.smimeList()));
  }
  async function exportCert(c: CertInfo) {
    const path = await saveDialog({ defaultPath: `${c.email.split(" ")[0] || "certificat"}.pem`, filters: [{ name: tr("Certificats"), extensions: ["pem"] }] });
    if (path && (await app.run(async () => (await api.smimeExport(c.fpr, path), true)))) app.toast(tr("Certificat enregistré."));
  }
  // ---- local copy
  const showKey = (k: string) => (app.info = { title: tr("Clé de secours"), text: `${k}\n\n${tr("Notez cette clé et gardez-la ailleurs que sur cet ordinateur. Elle est demandée si le trousseau du système la perd, ou pour restaurer une sauvegarde sur un autre ordinateur. Personne ne peut la retrouver pour vous.")}` });
  async function toggleVault() {
    const ok = vault
      ? await app.confirm(tr("Remettre la copie locale en clair ? Les sauvegardes déjà faites restent chiffrées : gardez la clé de secours pour les ouvrir."), tr("Ne plus chiffrer"))
      : await app.confirm(tr("Chiffrer tout ce qu'Orbimail garde sur cet ordinateur : messages, agendas, contacts ? La clé est rangée dans le trousseau du système et une clé de secours va s'afficher. Les sauvegardes automatiques déjà faites, en clair, sont remplacées par une nouvelle."), tr("Chiffrer"));
    if (!ok) return;
    working = true;
    const k = await app.run(() => api.vaultSet(!vault));
    working = false;
    vault = await api.vaultOn();
    if (k) showKey(k);
    else if (k === "") app.toast(tr("La copie locale n'est plus chiffrée."));
  }
  const sc = $derived(ACTIONS);
</script>

<svelte:window onkeydowncapture={caught} />

{#snippet chk(k: "threaded" | "groups" | "darkMail" | "confirmDelete" | "plain" | "spell" | "attachWarn" | "signReply" | "spam_filter" | "close_to_tray" | "updateCheck", text: string)}
  <label class="chk"><input type="checkbox" bind:checked={p[k]} onchange={save} /> {text}</label>
{/snippet}

<Modal title={tr("Paramètres")} onclose={() => (app.settings = null)} width="860px">
  <div class="tabs">{#each TABS as [id, l, icon] (id)}<button class:on={at === id} onclick={() => (app.settings = id)}><Icon name={icon} size={18} />{l()}</button>{/each}</div>
  <div class="panel">
    {#if at === "general"}
      <fieldset><legend>{tr("Apparence")}</legend>
        <div class="row"><span>{tr("Langue")}</span><select value={p.lang} onchange={(e) => lang(e.currentTarget.value)}><option value="auto">{tr("Celle du système")}</option><option value="fr">Français</option><option value="en">English</option></select>
          <span>{tr("Thème")}</span><select bind:value={p.uiTheme} onchange={save}>{#each [true, false] as modern (modern)}<optgroup label={modern ? tr("Style moderne") : tr("Style classique")}>{#each UI_THEMES.filter((t) => t.modern === modern) as t (t.id)}<option value={t.id}>{t.label}</option>{/each}</optgroup>{/each}</select></div>
        <div class="row"><span>{tr("Lignes de la liste")}</span><select bind:value={p.density} onchange={save}><option value="compact">{tr("Serrées")}</option><option value="normal">{tr("Normales")}</option><option value="large">{tr("Hautes")}</option></select>
          <span>{tr("Message affiché")}</span><select bind:value={p.layout} onchange={save}><option value="right">{tr("À droite")}</option><option value="bottom">{tr("En dessous")}</option><option value="none">{tr("Dans un onglet")}</option></select></div>
        {@render chk("threaded", tr("Grouper par conversation"))}{@render chk("groups", tr("Titres par date dans la liste"))}
      </fieldset>
      <fieldset><legend>{tr("Système")}</legend>
        <label class="chk"><input type="checkbox" checked={auto} onchange={async (e) => { const on = e.currentTarget.checked; if (await app.run(async () => (await api.autostartSet(on), true))) auto = on; else auto = !on; }} /> {tr("Lancer Orbimail à l'ouverture de session (réduit)")}</label>
        {@render chk("close_to_tray", tr("Garder Orbimail en zone de notification quand la fenêtre est fermée"))}{@render chk("updateCheck", tr("Rechercher les mises à jour au démarrage"))}
        <div class="row"><button onclick={() => app.run(() => api.defaultMail())}>{tr("Définir comme messagerie par défaut…")}</button></div>
      </fieldset>
      <fieldset><legend>{tr("Ne pas déranger")}</legend>
        {#each profiles as id (id)}{@const q = quiet(id)}
          <div class="row"><label class="chk wide"><input type="checkbox" checked={q.on} onchange={(e) => setQuiet(id, { on: e.currentTarget.checked })} /> {tr("Pas de notification « {name} »", { name: profileName(id) })}</label>{tr("de")} <input type="time" value={q.from} onchange={(e) => setQuiet(id, { from: e.currentTarget.value })} /> {tr("à")} <input type="time" value={q.to} onchange={(e) => setQuiet(id, { to: e.currentTarget.value })} /><label class="chk"><input type="checkbox" checked={q.weekend} onchange={(e) => setQuiet(id, { weekend: e.currentTarget.checked })} /> {tr("et le week-end")}</label></div>
        {/each}
      </fieldset>
    {:else if at === "accounts"}
      {#each app.accounts.filter((a) => a.kind !== "rss" && a.kind !== "local") as a, i (a.id)}
        <div class="acc"><i style:background={a.color}></i><div><b>{a.label}</b><div class="muted">{a.email || a.login} · {a.kind.toUpperCase()} · {profileName(a.profile)}{a.enabled ? "" : ` · ${tr("désactivé")}`}</div>{#if ["error", "auth"].includes(app.status[a.id]?.state)}<div class="bad">{app.status[a.id].text}</div>{/if}</div>
          <button aria-label={tr("Monter")} onclick={() => move(i, -1)}>↑</button><button aria-label={tr("Descendre")} onclick={() => move(i, 1)}>↓</button><button onclick={() => (app.accountDlg = $state.snapshot(a))}>{tr("Modifier…")}</button></div>
      {:else}<p class="muted">{tr("Aucun compte.")}</p>{/each}
      <div class="row"><button class="primary" onclick={() => (app.accountDlg = {})}>{tr("Ajouter un compte de messagerie…")}</button><button onclick={() => (app.accountDlg = { kind: "dav" })}>{tr("Ajouter un compte CalDAV / CardDAV…")}</button></div>
    {:else if at === "read"}
      <fieldset><legend>{tr("Lecture")}</legend>
        <div class="row"><span>{tr("Marquer comme lu")}</span><select bind:value={p.markRead} onchange={save}><option value={0}>{tr("Aussitôt")}</option><option value={1}>{tr("Après 1 seconde")}</option><option value={5}>{tr("Après 5 secondes")}</option><option value={-1}>{tr("Jamais automatiquement")}</option></select></div>
        <div class="row"><span>{tr("Après archivage ou suppression")}</span><select bind:value={p.afterMove} onchange={save}><option value="next">{tr("Message suivant")}</option><option value="prev">{tr("Message précédent")}</option><option value="none">{tr("Rien")}</option></select></div>
        {@render chk("confirmDelete", tr("Confirmer avant de mettre à la corbeille"))}{@render chk("darkMail", tr("Lire les messages sur fond sombre avec les thèmes sombres"))}
      </fieldset>
      <fieldset><legend>{tr("Vie privée")}</legend>
        <div class="row"><span>{tr("Images distantes")}</span><select bind:value={p.images} onchange={save}><option value="ask">{tr("Bloquées, affichées à la demande")}</option><option value="always">{tr("Toujours affichées (les mouchards restent bloqués)")}</option></select></div>
        {#if p.images_from.length}<div class="chips">{#each p.images_from as x (x)}<span>{x}<button aria-label={tr("Retirer")} onclick={() => { p.images_from = p.images_from.filter((y) => y !== x); save(); }}>×</button></span>{/each}</div>{/if}
      </fieldset>
      <fieldset><legend>{tr("Antispam")}</legend>
        {@render chk("spam_filter", tr("Ranger les indésirables selon ce qu'Orbimail a appris de vous"))}
        <p class="muted">{tr("Il apprend quand vous classez un message en indésirable, l'en retirez ou l'archivez. Les personnes à qui vous avez écrit ne sont jamais filtrées. Rien ne quitte cet ordinateur.")}</p>
        {#if junk}<p>{tr("Appris : {spam} indésirable(s), {ham} message(s) voulu(s).", { spam: junk.spam, ham: junk.ham })}{junk.ready ? "" : " " + tr("Il en faut 20 de chaque pour commencer.")}</p>{/if}
        <div class="row"><button disabled={working} onclick={async () => { working = true; junk = (await app.run(() => api.spamLearn())) ?? junk; working = false; }}>{working ? tr("En cours…") : tr("Apprendre des dossiers existants")}</button><button disabled={working || !junk || !(junk.spam + junk.ham)} onclick={async () => { if (await app.confirm(tr("Oublier tout ce que l'antispam a appris ?"), tr("Oublier"))) { await app.run(() => api.spamForget()); junk = await api.spamState(); } }}>{tr("Tout oublier…")}</button></div>
      </fieldset>
      <fieldset><legend>{tr("Traduction")}</legend>
        <p class="muted">{tr("Le texte d'un message n'est envoyé au service choisi que lorsque vous cliquez sur « Traduire ». Les images et les pièces jointes ne partent jamais.")}</p>
        <div class="row"><span>{tr("Service")}</span><select bind:value={p.translate} onchange={save}><option value="">{tr("Aucun")}</option><option value="deepl">DeepL</option><option value="libre">LibreTranslate</option></select></div>
        {#if p.translate === "libre"}<div class="row"><span>{tr("Adresse du serveur")}</span><input bind:value={p.translate_url} onchange={save} placeholder="https://…" spellcheck="false" /></div>{/if}
        {#if p.translate}<div class="row"><span>{tr("Clé du service")}</span><input type="password" bind:value={tkey} autocomplete="off" placeholder={hasKey ? tr("enregistrée dans le trousseau") : p.translate === "libre" ? tr("facultative") : ""} /><button disabled={!tkey.trim() && !hasKey} onclick={async () => { const v = tkey; await saveSecret("translate-key", v); tkey = ""; hasKey = await api.secretHas("translate-key"); }}>{tkey.trim() || !hasKey ? tr("Enregistrer") : tr("Effacer")}</button>{#if p.translate === "deepl"}<button onclick={() => app.openLink("https://www.deepl.com/your-account/keys")}>{tr("Obtenir")}</button>{/if}</div>{/if}
      </fieldset>
    {:else if at === "write"}
      <fieldset><legend>{tr("Rédaction")}</legend>
        <div class="row"><span>{tr("Annuler l'envoi pendant")}</span><select bind:value={p.undo_seconds} onchange={save}>{#each [0, 5, 10, 20, 30, 60] as n (n)}<option value={n}>{n ? tr("{n} secondes", { n }) : tr("Envoi immédiat")}</option>{/each}</select></div>
        <div class="row"><span>{tr("Police")}</span><select bind:value={p.font} onchange={save}>{#each ["Calibri, Carlito, sans-serif", "Arial, sans-serif", "Segoe UI, sans-serif", "Georgia, serif", "Verdana, sans-serif"] as f (f)}<option value={f}>{f.split(",")[0]}</option>{/each}</select><input class="num" type="number" min="10" max="24" bind:value={p.fontSize} onchange={save} /> px</div>
        {@render chk("spell", tr("Vérifier l'orthographe"))}{@render chk("attachWarn", tr("Avertir si une pièce jointe semble oubliée"))}{@render chk("signReply", tr("Signer aussi les réponses"))}{@render chk("plain", tr("Écrire en texte brut par défaut"))}
      </fieldset>
    {:else if at === "signatures"}<TextsPanel kind="signature" />
    {:else if at === "texts"}
      <div class="row seg"><button class:on={texts === "template"} onclick={() => (texts = "template")}>{tr("Modèles de message")}</button><button class:on={texts === "quicktext"} onclick={() => (texts = "quicktext")}>{tr("Textes rapides")}</button></div>
      {#key texts}<TextsPanel kind={texts} />{/key}
    {:else if at === "rules"}{#key at}<RulesPanel />{/key}
    {:else if at === "quick"}{#key at}<RulesPanel quick />{/key}
    {:else if at === "calendar"}
      <fieldset><legend>{tr("Agenda")}</legend>
        <div class="row"><span>{tr("La semaine commence le")}</span><select bind:value={p.week} onchange={save}><option value={1}>{tr("lundi")}</option><option value={0}>{tr("dimanche")}</option></select></div>
        <div class="row"><span>{tr("Heures de travail")}</span><input class="num" type="number" min="0" max="23" bind:value={p.workFrom} onchange={save} /> – <input class="num" type="number" min="1" max="24" bind:value={p.workTo} onchange={save} /></div>
        <div class="row"><span>{tr("Rappel par défaut")}</span><select bind:value={p.reminder} onchange={save}><option value={-1}>{tr("Aucun rappel")}</option>{#each [0, 5, 10, 15, 30, 60, 1440] as m (m)}<option value={m}>{m ? tr("{n} minutes avant", { n: m }) : tr("À l'heure")}</option>{/each}</select></div>
      </fieldset>
    {:else if at === "security"}
      <fieldset><legend>{tr("Copie locale")}</legend>
        <p class="muted">{vault ? tr("Les messages, agendas et contacts gardés sur cet ordinateur sont chiffrés (AES-256), ainsi que les sauvegardes.") : tr("Les messages, agendas et contacts gardés sur cet ordinateur ne sont pas chiffrés : quiconque ouvre votre session ou lit votre disque peut les lire.")}</p>
        <div class="row"><button disabled={working} onclick={toggleVault}>{working ? tr("En cours…") : vault ? tr("Ne plus chiffrer…") : tr("Chiffrer la copie locale…")}</button>{#if vault}<button onclick={async () => { const k = await app.run(() => api.vaultKey()); if (k) showKey(k); }}>{tr("Voir la clé de secours")}</button>{/if}</div>
      </fieldset>
      <fieldset><legend>{tr("Certificats S/MIME")}</legend>
        {#each certs as c (c.fpr)}
          <div class="acc"><Icon name={c.secret ? "key" : "lock"} size={20} /><div><b>{c.email.split(" ").join(", ")}</b><div class="muted">{c.secret ? tr("votre certificat") : tr("correspondant")} · {tr("délivré par {name}", { name: c.issuer })} · <span class:bad={c.ends * 1000 < Date.now()}>{c.ends * 1000 < Date.now() ? tr("expiré le {date}", { date: date(c.ends).toLocaleDateString() }) : tr("valable jusqu'au {date}", { date: date(c.ends).toLocaleDateString() })}</span></div></div>
            <button onclick={() => exportCert(c)}>{tr("Enregistrer…")}</button>
            <button title={tr("Supprimer")} onclick={async () => { if (await app.confirm(c.secret ? tr("Supprimer votre certificat ? Les messages chiffrés pour lui deviendront illisibles.") : tr("Supprimer le certificat de « {name} » ?", { name: c.email }))) { await app.run(() => api.smimeDelete(c.fpr)); certs = await api.smimeList(); } }}><Icon name="trash" size={14} /></button></div>
        {:else}<p class="muted">{tr("Aucun certificat. Importez le vôtre (fichier .p12 ou .pfx remis par votre entreprise ou une autorité) ; ceux de vos correspondants s'ajoutent seuls quand ils vous écrivent un message signé.")}</p>{/each}
        <div class="row"><button onclick={importCert}>{tr("Importer un certificat…")}</button></div>
      </fieldset>
      <fieldset><legend>{tr("Clés OpenPGP")}</legend>
        {#each keys as k (k.fpr)}
          <div class="acc"><Icon name={k.secret ? "key" : "lock"} size={20} /><div><b>{k.uid}</b><div class="muted mono">{k.fpr.slice(-16).toUpperCase()} · {date(k.created).toLocaleDateString()} · {k.secret ? tr("votre clé") : tr("correspondant")}</div></div>
            <button onclick={async () => { const t = await app.run(() => api.pgpExport(k.fpr)); if (t) app.info = { title: tr("Clé publique"), text: t, mono: true }; }}>{tr("Clé publique")}</button>
            <button title={tr("Supprimer")} onclick={async () => { if (await app.confirm(k.secret ? tr("Supprimer votre clé ? Les messages chiffrés pour elle deviendront illisibles.") : tr("Supprimer la clé de « {name} » ?", { name: k.uid }))) { await app.run(() => api.pgpDelete(k.fpr)); keys = await api.pgpList(); } }}><Icon name="trash" size={14} /></button></div>
        {:else}<p class="muted">{tr("Aucune clé. Créez la vôtre, puis importez celles de vos correspondants pour échanger des messages chiffrés.")}</p>{/each}
        <div class="row"><button onclick={makeKey}>{tr("Créer ma paire de clés…")}</button><button onclick={importKey}>{tr("Importer une clé…")}</button></div>
      </fieldset>
    {:else if at === "keys"}
      <div class="keys">{#each sc as a (a.id)}<span>{a.label}</span><button class:on={catching === a.id} onclick={() => (catching = catching === a.id ? null : a.id)}>{catching === a.id ? tr("Appuyez sur les touches…") : keysOf(p.keys, a.id).map(label).join("  ·  ") || "—"}</button><button class="x" title={tr("Rétablir")} disabled={!p.keys[a.id]} onclick={() => { const k = { ...p.keys }; delete k[a.id]; p.keys = k; save(); }}>↺</button>{/each}</div>
    {:else if at === "advanced"}
      <fieldset><legend>{tr("Données")}</legend>
        <div class="row"><span>{tr("Sauvegarde automatique")}</span><select bind:value={p.backup_days} onchange={save}><option value={0}>{tr("Jamais")}</option><option value={1}>{tr("Chaque jour")}</option><option value={7}>{tr("Chaque semaine")}</option></select></div>
        <div class="row"><button onclick={() => app.backupDialog()}>{tr("Sauvegarder…")}</button><button onclick={() => app.restoreDialog()}>{tr("Restaurer…")}</button><button onclick={() => app.importDialog()}>{tr("Importer…")}</button><button onclick={() => ((app.settings = null), (app.migrate = {}))}>{tr("Venir de Thunderbird ou d'Outlook…")}</button></div>
        <p class="muted mono">{app.dir}</p>
      </fieldset>
      <fieldset><legend>{tr("Connexion par navigateur")}</legend>
        <p class="muted">{tr("Google et Microsoft n'acceptent la connexion par navigateur que d'applications déclarées chez eux. Créez un identifiant (type « application de bureau ») et collez-le ici. Pour Gmail, un mot de passe d'application évite cette étape.")}</p>
        <div class="row"><span>Google</span><input bind:value={p.oauth_google_id} onchange={save} placeholder="….apps.googleusercontent.com" /><button onclick={() => app.openLink("https://console.cloud.google.com/apis/credentials")}>{tr("Créer")}</button></div>
        <div class="row"><span>{tr("Secret Google")}</span><input type="password" bind:value={secret} autocomplete="off" /><button disabled={!secret.trim()} onclick={() => saveSecret("oauth-secret-google", secret)}>{tr("Enregistrer")}</button></div>
        <div class="row"><span>Microsoft</span><input bind:value={p.oauth_microsoft_id} onchange={save} placeholder="00000000-0000-0000-0000-000000000000" /><button onclick={() => app.openLink("https://entra.microsoft.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade")}>{tr("Créer")}</button></div>
      </fieldset>
    {/if}
  </div>
  {#snippet actions()}<button class="primary" onclick={() => (app.settings = null)}>{tr("Fermer")}</button>{/snippet}
</Modal>

<style>
  .tabs { display: flex; gap: 1px; border-bottom: 1px solid var(--chrome-border-dark); margin: -4px 0 0; }
  .tabs button { display: flex; flex-direction: column; align-items: center; gap: 2px; flex: 1; min-width: 0; padding: 5px 1px 4px; border: 1px solid transparent; border-bottom: none; border-radius: 3px 3px 0 0; background: none; font-size: 11px; }
  .tabs button.on { background: var(--panel); border-color: var(--chrome-border-dark); margin-bottom: -1px; box-shadow: inset 0 2px 0 var(--accent); }
  .panel { height: 410px; overflow: auto; padding: 10px 2px 0; }
  fieldset { border: 1px solid var(--chrome-border); margin: 0 0 10px; padding: 6px 12px 10px; display: flex; flex-direction: column; gap: 7px; }
  legend { color: var(--brand); font-weight: 600; padding: 0 4px; }
  .chk { display: flex; align-items: center; gap: 6px; }
  .wide { min-width: 260px; }
  .row { display: flex; align-items: center; gap: 8px; margin-bottom: 2px; }
  .row > span { min-width: 130px; }
  .row > input:not(.num, [type="time"], [type="checkbox"]), .row > select { flex: 1; min-width: 0; }
  .num { width: 60px; }
  p { margin: 2px 0; }
  .acc { display: flex; align-items: center; gap: 10px; padding: 7px 4px; border-bottom: 1px solid var(--row-border); }
  .acc > div { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .acc i { width: 5px; height: 28px; border-radius: 2px; }
  .bad { color: var(--danger); font-size: 12px; }
  .mono { font-family: var(--mono); font-size: 11.5px; user-select: text; overflow-wrap: anywhere; }
  .chips { display: flex; flex-wrap: wrap; gap: 4px; }
  .chips span { background: var(--selected); border-radius: 9px; padding: 1px 2px 1px 8px; font-size: 12px; }
  .chips button { border: none; background: none; padding: 0 5px; }
  .seg { margin-bottom: 8px; }
  .seg button.on { background: var(--selected); font-weight: 600; }
  .keys { display: grid; grid-template-columns: 1fr 230px 30px 1fr 230px 30px; gap: 3px 8px; align-items: center; font-size: 12px; }
  .keys button { font-size: 11.5px; padding: 2px 6px; }
  .keys button.on { background: var(--selected); }
  .keys .x { border: none; background: none; }
</style>
