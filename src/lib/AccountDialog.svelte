<script lang="ts">
  // New account (address → settings found → test) or settings of an existing one.
  import { untrack } from "svelte";
  import { api, errKind, errText, type Account } from "./api";
  import { app } from "./app.svelte";
  import { tr } from "./i18n.svelte";
  import Icon from "./Icon.svelte";
  import { COLORS, mail } from "./mail.svelte";
  import Modal from "./Modal.svelte";

  const given = untrack(() => $state.snapshot(app.accountDlg!) as Partial<Account>);
  const isNew = !given.id;
  const BLANK: Account = {
    id: "", kind: "imap", label: "", name: "", email: "", profile: "pro", color: "", login: "", auth: "password", provider: "", in_host: "", in_port: 993, in_security: "tls", smtp_host: "", smtp_port: 465, smtp_security: "tls", smtp_login: "",
    insecure_tls: false, aliases: [], enabled: true, save_sent: true, offline_days: 90, poll_minutes: 5, notify: true, signature: "", signature_reply: "", pop_delete: false, dav_url: "", pos: 0,
  };
  let a: Account = $state({ ...BLANK, color: COLORS[app.accounts.length % COLORS.length], name: app.mailAccounts[0]?.name ?? "", profile: app.mailAccounts.length ? app.prefs.profile || (given.kind === "dav" ? app.mailAccounts[0].profile : "pro") : "perso", ...given });
  let step: "mail" | "server" | "id" = $state(isNew && given.kind !== "dav" && !given.in_host ? "mail" : "server");
  let password = $state("");
  let smtpPassword = $state("");
  let busy = $state("");
  let error = $state("");
  let aliases = $state((given.aliases ?? []).join("\n"));
  let advanced = $state(false);
  /** password the server search already used */
  let tried = "";

  // providers that refuse the usual password of the account
  const HINTS: [RegExp, () => string, string][] = [
    [/@(gmail|googlemail)\.com$/i, () => tr("Gmail demande un « mot de passe d'application » (validation en deux étapes activée), pas votre mot de passe habituel."), "https://myaccount.google.com/apppasswords"],
    [/@(icloud|me|mac)\.com$/i, () => tr("iCloud demande un « mot de passe pour application », pas votre mot de passe habituel."), "https://account.apple.com/account/manage"],
    [/@(yahoo|ymail|rocketmail|aol)\./i, () => tr("Yahoo et AOL demandent un « mot de passe d'application », pas votre mot de passe habituel."), "https://login.yahoo.com/account/security"],
  ];
  const hint = $derived(
    HINTS.find((h) => h[0].test(a.email) || (h === HINTS[0] && a.provider === "google")) ??
      (/\.ovh\.(net|ca)$/.test(a.in_host)
        ? ([/^/, () => tr("Adresse hébergée chez OVH : utilisez le mot de passe de l'adresse (celui du webmail), pas celui de l'espace client."), "https://www.ovhcloud.com/fr/mail/"] as const)
        : undefined),
  );
  type Prov = "google" | "microsoft";
  const PROV: Record<Prov, string> = { google: "Google", microsoft: "Microsoft" };
  const known = (p: string) => app.oauth.includes(p) || !!(p === "google" ? app.prefs.oauth_google_id : app.prefs.oauth_microsoft_id);

  // ---- sign-in with the browser: one button, the rest is found after it
  let appId = $state("");
  let appSecret = $state("");
  const STEPS: Record<Prov, { url: string; list: string[] }> = $derived({
    microsoft: {
      url: "https://entra.microsoft.com/#view/Microsoft_AAD_RegisteredApps/CreateApplicationBlade",
      list: [
        tr("Nom : Orbimail. Types de comptes : annuaires d'organisation et comptes Microsoft personnels."),
        tr("URI de redirection : « Client public/natif », adresse http://localhost."),
        tr("Validez, puis copiez l'« ID d'application (client) » ci-dessous."),
      ],
    },
    google: {
      url: "https://console.cloud.google.com/auth/clients/create",
      list: [
        tr("Créez un projet Orbimail et son écran de consentement (type externe), publié « En production » : en test, la connexion est à refaire tous les 7 jours."),
        tr("Pour l'agenda et les contacts, activez aussi « CalDAV API » et « CardDAV API » dans la bibliothèque."),
        tr("Créez un client « Application de bureau », puis copiez son ID et son code secret ci-dessous."),
      ],
    },
  });
  async function browser(p: Prov) {
    error = "";
    a = { ...a, provider: p, auth: "oauth", in_host: isNew ? "" : a.in_host };
    if (!known(p)) return (busy = ""), void (step = "id");
    busy = tr("Terminez la connexion dans votre navigateur…");
    try {
      const s = await api.accountOauth($state.snapshot(a) as Account);
      await added(s);
    } catch (x) {
      error = errText(x);
    }
    busy = "";
  }
  async function saveId() {
    const p = a.provider as Prov;
    if (p === "google" && appSecret.trim()) {
      if (!(await app.run(async () => (await api.secretSet("oauth-secret-google", appSecret.trim()), true)))) return;
      appSecret = "";
    }
    app.prefs[p === "google" ? "oauth_google_id" : "oauth_microsoft_id"] = appId.trim();
    await api.prefsSave($state.snapshot(app.prefs));
    await browser(p);
  }
  /** A new account is in place: its folders, then its calendars. */
  async function added(s: Account) {
    app.accounts = (await api.boot()).accounts;
    await app.loadFolders();
    if (s.dav_url) {
      busy = tr("Recherche des agendas et carnets…");
      try {
        const c = await api.davDiscover(s.id, s.dav_url);
        await app.loadCals();
        if (c) app.toast(tr("{n} agenda(s) et carnet(s) ajouté(s).", { n: c }));
      } catch (x) {
        app.toast(tr("Courrier configuré, mais pas les agendas : {text}", { text: errText(x) }), true);
      }
    }
    app.accountDlg = null;
    mail.goView("inbox");
  }

  async function find(e?: Event) {
    e?.preventDefault();
    error = "";
    busy = tr("Recherche des réglages…");
    try {
      const f = await api.discover(a.email, password);
      tried = password;
      a = { ...a, ...f, id: a.id, label: a.label || a.email, name: a.name, color: a.color, profile: a.profile };
      if (a.auth === "oauth") return await browser(a.provider as Prov);
      if (!password) step = "server";
      else await save(true);
    } catch (x) {
      error = errKind(x) === "config" ? errText(x) : tr("Réglages introuvables, à compléter : {text}", { text: errText(x) });
      if (a.email.includes("@")) {
        const d = a.email.split("@")[1];
        a = { ...a, login: a.login || a.email, in_host: a.in_host || `imap.${d}`, smtp_host: a.smtp_host || `smtp.${d}`, label: a.label || a.email };
        step = "server";
      }
    }
    busy = "";
  }
  async function save(test: boolean) {
    error = "";
    busy = test ? tr("Connexion aux serveurs…") : tr("Enregistrement…");
    const n = $state.snapshot(a) as Account;
    n.aliases = aliases.split("\n").map((x) => x.trim()).filter(Boolean);
    n.label = n.label.trim() || n.email;
    n.login = n.login.trim() || n.email;
    if (n.kind === "dav") (n.in_host = ""), (n.smtp_host = "");
    try {
      const s = n.auth === "oauth" && (isNew || !(await api.secretHas(`${n.id}#oauth`))) ? await api.accountOauth(n) : await api.accountSave(n, password || null, smtpPassword || null, test && n.kind !== "dav");
      a.id = s.id;
      app.accounts = (await api.boot()).accounts;
      await app.loadFolders();
      if (n.kind === "dav" || (isNew && n.dav_url)) {
        busy = tr("Recherche des agendas et carnets…");
        try {
          const c = await api.davDiscover(s.id, n.dav_url);
          await app.loadCals();
          if (c) app.toast(tr("{n} agenda(s) et carnet(s) ajouté(s).", { n: c }));
        } catch (x) {
          if (n.kind === "dav") {
            if (isNew) await api.accountDelete(s.id);
            a.id = "";
            app.accounts = (await api.boot()).accounts;
            throw x;
          }
          app.toast(tr("Courrier configuré, mais pas les agendas : {text}", { text: errText(x) }), true);
        }
      }
      app.accountDlg = null;
      if (isNew && n.kind !== "dav") mail.goView("inbox");
    } catch (x) {
      // OVH has several offers, each with its servers: look for the one that knows this password
      if (isNew && errKind(x) === "auth" && n.in_host === "ssl0.ovh.net" && password && password !== tried) {
        busy = tr("Recherche du serveur OVH de cette adresse…");
        tried = password;
        const f = await api.discover(n.email, password).catch(() => null);
        if (f && f.in_host !== n.in_host) {
          a = { ...a, in_host: f.in_host, smtp_host: f.smtp_host, smtp_port: f.smtp_port, smtp_security: f.smtp_security };
          return save(test);
        }
      }
      error = errKind(x) === "auth" ? tr("Identifiant ou mot de passe refusé. {text}", { text: errText(x) }) : errText(x);
      step = "server";
    }
    busy = "";
  }
  async function remove() {
    if (!(await app.confirm(tr("Retirer le compte « {name} » d'Orbimail ? Les messages restent sur le serveur ; la copie locale et le mot de passe enregistré sont effacés.", { name: a.label }), tr("Retirer")))) return;
    if (await app.run(async () => (await api.accountDelete(a.id), true))) {
      app.accounts = app.accounts.filter((x) => x.id !== a.id);
      await Promise.all([app.loadFolders(), app.loadCals()]);
      app.accountDlg = null;
      mail.goView("inbox");
    }
  }
  function kind(k: string) {
    a.kind = k;
    a.in_port = k === "pop3" ? 995 : 993;
    a.in_security = "tls";
    a.in_host = a.in_host.replace(/^(imap|pop3?)\./, k === "pop3" ? "pop." : "imap.");
  }
  const PORTS: Record<string, [number, number, number]> = { tls: [993, 995, 465], starttls: [143, 110, 587], none: [143, 110, 25] };
</script>

{#snippet security(value: string, set: (v: string) => void)}
  <select {value} onchange={(e) => set(e.currentTarget.value)}><option value="tls">SSL/TLS</option><option value="starttls">STARTTLS</option><option value="none">{tr("Aucune (déconseillé)")}</option></select>
{/snippet}

<Modal title={isNew ? (a.kind === "dav" ? tr("Compte CalDAV / CardDAV") : tr("Ajouter un compte")) : tr("Compte {name}", { name: a.label })} onclose={() => !busy && (app.accountDlg = null)} width="620px">
  <form id="acc" onsubmit={(e) => (step === "mail" ? find(e) : (e.preventDefault(), step === "id" ? saveId() : save(true)))}>
    <fieldset class="plain" disabled={!!busy}>
      {#if step === "mail"}
        <div class="g">
          <span>{tr("Votre nom")}</span>
          <!-- svelte-ignore a11y_autofocus -->
          <input bind:value={a.name} placeholder={tr("Tel que le verront vos destinataires")} autofocus />
          <span>{tr("Adresse")}</span><input type="email" required bind:value={a.email} />
          <span>{tr("Mot de passe")}</span><input type="password" bind:value={password} autocomplete="off" />
          <span>{tr("Profil")}</span>
          <div class="r"><label><input type="radio" bind:group={a.profile} value="pro" /> {tr("Professionnel")}</label><label><input type="radio" bind:group={a.profile} value="perso" /> {tr("Personnel")}</label></div>
          <span>{tr("Sans mot de passe")}</span>
          <div class="r">{#each ["google", "microsoft"] as const as p (p)}<button type="button" class="by" title={tr("Se connecter avec {name}", { name: PROV[p] })} onclick={() => browser(p)}><Icon name="browser" size={15} /> {PROV[p]}</button>{/each}</div>
        </div>
        {#if hint}<p class="note"><Icon name="info" /> <span>{hint[1]()} <button type="button" class="lk" onclick={() => app.openLink(hint[2])}>{hint[2].includes("ovh") ? tr("Ouvrir le webmail") : tr("Le créer")}</button></span></p>{/if}
        <p class="muted small">{tr("Le mot de passe est gardé dans le trousseau du système, jamais dans un fichier.")} <button type="button" class="lk" onclick={() => (step = "server")}>{tr("Réglages manuels")}</button></p>
      {:else if step === "id"}
        {@const p = a.provider as Prov}
        <p class="top0">{tr("{name} n'accepte que les programmes déclarés chez lui. Cette déclaration est gratuite, se fait une seule fois et sert à tous vos comptes {name}.", { name: PROV[p] })}</p>
        <ol><li><button type="button" class="lk" onclick={() => app.openLink(STEPS[p].url)}>{tr("Ouvrir la page de {name}", { name: PROV[p] })}</button></li>{#each STEPS[p].list as t (t)}<li>{t}</li>{/each}</ol>
        <div class="g">
          <span>{tr("ID d'application")}</span><input bind:value={appId} required spellcheck="false" placeholder={p === "google" ? "….apps.googleusercontent.com" : "00000000-0000-0000-0000-000000000000"} />
          {#if p === "google"}<span>{tr("Code secret")}</span><input type="password" bind:value={appSecret} required autocomplete="off" />{/if}
        </div>
        {#if p === "google"}<p class="muted small">{tr("Plus simple pour un seul compte Gmail : un mot de passe d'application.")} <button type="button" class="lk" onclick={() => (app.openLink("https://myaccount.google.com/apppasswords"), (a.auth = "password"), (step = "mail"))}>{tr("Le créer")}</button></p>{/if}
      {:else}
        <datalist id="profiles">{#each [...new Set(["pro", "perso", ...app.profiles])] as p (p)}<option value={p}></option>{/each}</datalist>
        {#if a.kind === "dav"}
          <div class="g">
            <span>{tr("Nom")}</span><input bind:value={a.label} placeholder="Nextcloud" />
            <span>{tr("Adresse du serveur")}</span><input bind:value={a.dav_url} required placeholder="https://cloud.exemple.fr/remote.php/dav" />
            <span>{tr("Identifiant")}</span><input bind:value={a.login} required />
            <span>{tr("Mot de passe")}</span><input type="password" bind:value={password} autocomplete="off" placeholder={isNew ? "" : tr("(inchangé)")} />
            <span>{tr("Votre adresse")}</span><input type="email" bind:value={a.email} placeholder={tr("Pour les invitations")} />
            <span>{tr("Profil")}</span><input list="profiles" bind:value={a.profile} />
          </div>
        {:else}
          <div class="g">
            <span>{tr("Nom du compte")}</span><div class="r"><input bind:value={a.label} /><input type="color" bind:value={a.color} title={tr("Couleur")} /></div>
            <span>{tr("Votre nom")}</span><input bind:value={a.name} />
            <span>{tr("Adresse")}</span><input type="email" bind:value={a.email} required />
            <span>{tr("Profil")}</span>
            <input list="profiles" bind:value={a.profile} />
          </div>
          <fieldset><legend>{tr("Réception")}</legend>
            <div class="g">
              <span>{tr("Type")}</span><div class="r"><label><input type="radio" checked={a.kind === "imap"} onchange={() => kind("imap")} disabled={!isNew} /> IMAP</label><label><input type="radio" checked={a.kind === "pop3"} onchange={() => kind("pop3")} disabled={!isNew} /> POP3</label></div>
              <span>{tr("Serveur")}</span><div class="r"><input bind:value={a.in_host} required /><input class="port" type="number" bind:value={a.in_port} />{@render security(a.in_security, (v) => { a.in_security = v; a.in_port = PORTS[v][a.kind === "pop3" ? 1 : 0]; })}</div>
              <span>{tr("Connexion")}</span>
              <select bind:value={a.auth} onchange={() => a.auth === "oauth" && !a.provider && (a.provider = "google")}><option value="password">{tr("Mot de passe")}</option><option value="oauth">{tr("Navigateur (Google, Microsoft)")}</option></select>
              {#if a.auth === "oauth"}
                <span>{tr("Fournisseur")}</span><select bind:value={a.provider}><option value="google">Google</option><option value="microsoft">Microsoft</option></select>
              {:else}
                <span>{tr("Identifiant")}</span><input bind:value={a.login} placeholder={a.email} />
                <span>{tr("Mot de passe")}</span><input type="password" bind:value={password} autocomplete="off" placeholder={isNew ? "" : tr("(inchangé)")} />
              {/if}
            </div>
            {#if a.auth === "oauth" && !known(a.provider)}<p class="note"><Icon name="warning" /> <span>{tr("{name} exige un identifiant d'application, gratuit, à créer une seule fois. Sans lui, la connexion par navigateur est impossible.", { name: a.provider === "microsoft" ? "Microsoft" : "Google" })} <button type="button" class="lk" onclick={() => (step = "id")}>{tr("Le créer")}</button></span></p>
            {:else if hint && a.auth !== "oauth"}<p class="note"><Icon name="info" /> <span>{hint[1]()} <button type="button" class="lk" onclick={() => app.openLink(hint[2])}>{hint[2].includes("ovh") ? tr("Ouvrir le webmail") : tr("Le créer")}</button></span></p>{/if}
          </fieldset>
          <fieldset><legend>{tr("Envoi")}</legend>
            <div class="g">
              <span>{tr("Serveur")}</span><div class="r"><input bind:value={a.smtp_host} /><input class="port" type="number" bind:value={a.smtp_port} />{@render security(a.smtp_security, (v) => { a.smtp_security = v; a.smtp_port = PORTS[v][2]; })}</div>
            </div>
          </fieldset>
          <button type="button" class="lk" onclick={() => (advanced = !advanced)}>{advanced ? "▾" : "▸"} {tr("Autres réglages")}</button>
          {#if advanced}
            <div class="g">
              {#if a.auth !== "oauth"}<span>{tr("Identifiant d'envoi")}</span><div class="r"><input bind:value={a.smtp_login} placeholder={tr("Le même")} /><input type="password" bind:value={smtpPassword} placeholder={tr("Mot de passe d'envoi")} autocomplete="off" /></div>{/if}
              <span class="top">{tr("Autres adresses")}</span><textarea rows="2" bind:value={aliases} placeholder={tr("Une par ligne : Nom <adresse>")}></textarea>
              <span>{tr("Signature")}</span><select bind:value={a.signature}><option value="">{tr("Aucune")}</option>{#each app.lib.signature as s (s.id)}<option value={s.id}>{s.name}</option>{/each}</select>
              <span>{tr("En réponse")}</span><select bind:value={a.signature_reply}><option value="">{tr("La même")}</option>{#each app.lib.signature as s (s.id)}<option value={s.id}>{s.name}</option>{/each}</select>
              <span>{tr("Agendas, contacts")}</span><input bind:value={a.dav_url} placeholder={tr("Adresse CalDAV / CardDAV (facultatif)")} />
              <span>{tr("Hors connexion")}</span><select bind:value={a.offline_days}>{#each [[30, tr("30 jours")], [90, tr("3 mois")], [365, tr("1 an")], [0, tr("Tous les messages")]] as [n, l] (n)}<option value={n}>{l}</option>{/each}</select>
              <span>{tr("Vérifier toutes les")}</span><div class="r"><input class="port" type="number" min="1" max="1440" bind:value={a.poll_minutes} /> min {#if a.kind === "imap"}<span class="muted small">{tr("(en plus de la réception immédiate)")}</span>{/if}</div>
              <span></span><label><input type="checkbox" bind:checked={a.notify} /> {tr("Notifier les nouveaux messages")}</label>
              {#if a.kind === "imap"}<span></span><label><input type="checkbox" bind:checked={a.save_sent} /> {tr("Copier les messages envoyés dans « Envoyés »")}</label>
              {:else}<span></span><label><input type="checkbox" bind:checked={a.pop_delete} /> {tr("Supprimer du serveur après téléchargement")}</label>{/if}
              <span></span><label><input type="checkbox" bind:checked={a.insecure_tls} /> {tr("Accepter un certificat non reconnu (serveur privé seulement)")}</label>
              {#if !isNew}<span></span><label><input type="checkbox" bind:checked={a.enabled} /> {tr("Compte actif")}</label>{/if}
            </div>
          {/if}
        {/if}
      {/if}
    </fieldset>
    {#if error}<p class="err">{error}</p>{/if}
    {#if busy}<p class="muted">{busy}</p>{/if}
  </form>
  {#snippet actions()}
    {#if !isNew}<button onclick={remove} disabled={!!busy}>{tr("Retirer le compte…")}</button>{/if}
    <button class="primary" form="acc" disabled={!!busy}>{step === "mail" ? tr("Continuer") : step === "id" ? tr("Se connecter") : isNew ? tr("Ajouter") : tr("Enregistrer")}</button>
    {#if step === "server" && error && a.kind !== "dav" && a.auth !== "oauth"}<button disabled={!!busy} onclick={() => save(false)}>{tr("Enregistrer sans vérifier")}</button>{/if}
    <button onclick={() => (app.accountDlg = null)} disabled={!!busy}>{tr("Annuler")}</button>
  {/snippet}
</Modal>

<style>
  fieldset.plain { border: none !important; padding: 0; margin: 0; min-width: 0; }
  .g { display: grid; grid-template-columns: 130px 1fr; gap: 7px 10px; align-items: center; }
  .g > span { text-align: right; color: var(--muted); font-size: 12px; }
  .top { align-self: start; padding-top: 4px; }
  .r { display: flex; gap: 8px; align-items: center; }
  .r input:not([type="radio"], [type="color"], .port) { flex: 1; min-width: 0; }
  .port { width: 68px; }
  label { display: flex; gap: 5px; align-items: center; }
  fieldset:not(.plain) { border: 1px solid var(--chrome-border); margin: 10px 0 6px; padding: 6px 10px 10px 0; }
  legend { color: var(--brand); font-weight: 600; padding: 0 4px; margin-left: 10px; }
  textarea { font: inherit; resize: vertical; }
  .by { display: flex; align-items: center; gap: 6px; }
  .top0 { margin-top: 0; }
  ol { margin: 8px 0 12px; padding-left: 26px; line-height: 1.6; }
  .lk { border: none; background: none; color: var(--accent); padding: 2px 0; }
  .note { display: flex; gap: 8px; align-items: flex-start; background: var(--warn-bg); border: 1px solid var(--warn-border); padding: 7px 10px; font-size: 12px; margin: 10px 0 0 10px; }
  .small { font-size: 12px; }
  .err { color: var(--danger); white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; }
</style>
