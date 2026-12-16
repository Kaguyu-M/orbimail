// What a person does in Orbimail, step by step. Every step fails with a sentence saying what was
// expected. "t.server" looks at what the test servers really hold, outside the application.
const j = JSON.stringify;

export const THEMES = [
  ["light", "Crème"],
  ["modern-light", "Moderne"],
];

/** [name, async (t) => void]; t = { eval, reopen, server, theme, mark } */
export const STEPS = [
  ["Démarrer avec un dossier vide", async (t) => {
    await t.eval(`await until("l'interface", () => one("button")); const b = await inv("boot");
      if (b.accounts.some((a) => a.kind !== "local")) throw new Error("des comptes existent déjà : la copie n'est pas isolée");
      await inv("prefs_save", { prefs: { ...b.prefs, lang: "fr", uiTheme: ${j(t.theme)}, undo_seconds: 3 } }); setTimeout(() => location.reload(), 50);`);
    await t.pause(2500);
    await t.eval(`await button("Ajouter un compte"); const s = document.documentElement.dataset.form === "modern";
      if (s !== ${j(t.theme.startsWith("modern"))}) throw new Error("le thème demandé n'est pas appliqué");`);
  }],
  ["Rechercher une mise à jour, n'en installer aucune sans vérification", (t) => t.eval(`
    const u = await inv("update_check"); if (!/^\\d+(\\.\\d+)+$/.test(u.latest) || !u.url.includes("/v" + u.latest)) throw new Error("réponse inattendue : " + JSON.stringify(u));
    for (const [c, a] of [["update_install", {}], ["update_download", { version: "0.0.1" }], ["update_download", { version: "9.9.9/../x" }]])
      if (await inv(c, a).then(() => true, () => false)) throw new Error(c + " accepté sans raison");`)],
  ["Connexion par navigateur : marche à suivre pour l'identifiant", (t) => t.eval(`
    for (const [name, fields] of [["Microsoft", 1], ["Google", 2]]) {
      await click("Ajouter un compte"); await click("Se connecter avec " + name);
      await until("la marche à suivre", () => all(".modal ol li").length >= 4 && all(".modal .g input").length === fields);
      await click("Annuler", ".modal button"); await until("la fermeture", () => !one(".modal"));
    }`)],
  ["Ajouter un compte (courrier, agenda, contacts)", (t) => t.eval(`
    await click("Ajouter un compte");
    const i = await until("la fenêtre du compte", () => { const l = all(".modal input"); return l.length > 2 && l; });
    type(i[0], "Marie Durand"); type(i[1], "marie@test.lan"); type(i[2], "secret");
    await click("Réglages manuels"); await click("▸ Autres réglages");
    const srv = all(".modal span").filter((x) => text(x) === "Serveur").map((x) => x.nextElementSibling);
    for (const [e, port] of [[srv[0], 1143], [srv[1], 1025]]) {
      type(one("select", e), "none"); await wait(80); type(one("input", e), ${j(t.host)}); type(one(".port", e), port);
    }
    type(field("Agendas, contacts"), "http://${t.host}:5232/");
    await wait(150); await click("Ajouter", ".modal button[form=acc]");
    await until("l'enregistrement du compte", () => { const e = one(".modal .err"); if (e) window.__last = text(e); return !one(".modal"); }, 40000)
      .catch((e) => { throw new Error(window.__last || e.message); });
    if ((await inv("boot")).accounts.filter((a) => a.kind === "imap").length !== 1) throw new Error("compte absent");`)],
  ["Recevoir le courrier", (t) => t.eval(`
    if (!all(".tree button.row").some(shown)) key("1", "Digit1", { altKey: true });
    await view("Réception"); await row("Les nouveautés de décembre"); await row("Devis rénovation du bureau");`)],
  ["Lire un message, images distantes bloquées", (t) => t.eval(`
    (await row("Les nouveautés de décembre")).click();
    await until("le message", () => text(one(".reader h1")) === "Les nouveautés de décembre" && one(".reader iframe"));
    await until("le bandeau des images bloquées", () => all(".reader .band").some((b) => text(b).includes("bloquée")));
    await until("le contenu du message", () => one(".reader iframe").getBoundingClientRect().height > 60);`)],
  ["Prévenir d'un lien trompeur", (t) => t.eval(`
    (await row("URGENT")).click(); await until("le message", () => text(one(".reader h1")).startsWith("URGENT"));
    const a = await until("le lien", () => all("a[href]", one(".reader iframe").contentDocument).find((x) => text(x).includes("www.mabanque.fr")));
    a.click(); await until("l'alerte avec la vraie adresse", () => all(".modal").some((m) => text(m).includes("mabanque.fr.evil.example")));
    await click("Annuler", ".modal button"); await until("la fermeture de l'alerte", () => !one(".modal"));`)],
  ["Répondre (reçu chez le destinataire)", async (t) => {
    await t.eval(`(await row("Invitation : Point d'équipe")).click(); await until("le message", () => text(one(".reader h1")).startsWith("Invitation"));
      await click("Répondre", ".reader .bar button");
      await until("la rédaction", () => all(".cp").find(shown)); await write("C'est noté ${t.mark}");
      await wait(300); await click("Envoyer", ".cp button.send");
      await until("la fermeture de la rédaction", () => !all(".cp").some(shown));
      await until("la fin de l'envoi", async () => !(await inv("outbox_list")).length, 40000);`);
    await t.server("la réponse chez Paul", "mail/paul@test.lan", t.mark);
  }],
  ["Écrire un message et le recevoir", async (t) => {
    await t.eval(`
    key("n", "KeyN", { ctrlKey: true });
    const cp = await until("la rédaction", () => all(".cp").find(shown)); await wait(300);
    const to = one(".head .l input", cp); type(to, "marie@test.lan"); key("Enter", "Enter", {}, to); await wait(200);
    type(field("Objet", cp), "Essai ${t.mark}"); await wait(300);
    await write("Bonjour é");
    await wait(300); await click("Envoyer", ".cp button.send"); await until("la fermeture de la rédaction", () => !all(".cp").some(shown));
`);
    await t.server("le message envoyé", "mail/marie@test.lan", `Subject:.*${t.mark}`);
    await t.eval(`await view("Réception"); await until("le message dans la boîte de réception", () => rows().some((x) => text(x).includes("Essai ${t.mark}")), 45000);`);
  }],
  ["Rechercher", (t) => t.eval(`
    const s = one("[data-search]"); type(s, "avec:pj sujet:photos");
    await until("un seul résultat", () => rows().length === 1 && text(rows()[0]).includes("Photos"));
    type(s, ""); await row("Les nouveautés de décembre");`)],
  ["Archiver puis annuler", (t) => t.eval(`
    const has = () => rows().some((x) => text(x).includes("Photos du week-end"));
    (await row("Photos du week-end")).click(); await until("le message", () => text(one(".reader h1")).startsWith("Photos"));
    await click("Archiver", ".reader .bar button"); await until("le départ du message", () => !has());
    await click("Annuler", ".toast button"); await until("le retour du message", has); await wait(4000);
    if (!has()) throw new Error("le message annulé a tout de même été archivé");`)],
  ["Accepter une invitation", async (t) => {
    await t.eval(`(await row("Invitation : Point d'équipe")).click(); await click("Accepter", ".invite button");
      await until("la réponse envoyée", async () => !(await inv("outbox_list")).length, 40000);`);
  }],
  ["Ajouter un événement (reçu par le serveur d'agenda)", async (t) => {
    await t.eval(`key("2", "Digit2", { altKey: true }); const c = await until("l'agenda", () => all(".cal").find(shown));
      const f = one("form input", c); type(f, "Déjeuner ${t.mark} demain 12h30"); f.form.requestSubmit();
      await until("la fiche", () => one(".modal input.title")); choose(field("Agenda"), "Bureau"); await wait(150); await click("Enregistrer", ".modal button"); await until("l'événement affiché", () => text(c).includes("Déjeuner ${t.mark}"));`);
    await t.server("l'événement", "dav", `SUMMARY.*${t.mark}`);
  }],
  ["Ajouter un contact (reçu par le serveur de contacts)", async (t) => {
    await t.eval(`key("3", "Digit3", { altKey: true }); await click("Contact", ".v .bar button.primary");
      const l = await until("la fiche", () => all(".modal input").length > 3 && all(".modal .g input:not([type=file])"));
      type(l[0], "Essai"); type(l[1], "${t.mark}"); choose(field("Carnet"), "Clients"); await wait(150); await click("Enregistrer", ".modal button");
      await until("le contact affiché", () => all(".v .list .c").some((x) => text(x).includes("${t.mark}")));`);
    await t.server("le contact", "dav", `FN.*${t.mark}`);
  }],
  ["Ouvrir chaque page des paramètres", (t) => t.eval(`
    key(",", "Comma", { ctrlKey: true }); const n = (await until("les paramètres", () => { const l = all(".modal .tabs button"); return l.length && l; })).length;
    for (let i = 0; i < n; i++) { const b = all(".modal .tabs button")[i]; b.click(); await wait(300); if (!all(".modal button, .modal input").length || text(one(".modal")).length < 60) throw new Error("page vide : " + text(b)); }
    await click("Fermer", ".modal button"); await until("la fermeture", () => !one(".modal")); key("1", "Digit1", { altKey: true });`)],
  ["Passer en revue tous les thèmes, textes lisibles", (t) => t.eval(`
    const px = document.createElement("canvas").getContext("2d", { willReadFrequently: true }), probe = document.body.appendChild(document.createElement("i"));
    const rgb = (v) => { probe.style.color = "var(--" + v + ")"; px.fillStyle = getComputedStyle(probe).color; px.fillRect(0, 0, 1, 1); return [...px.getImageData(0, 0, 1, 1).data].slice(0, 3); };
    const lum = (v) => { const [r, g, b] = rgb(v).map((x) => ((x /= 255), x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4)); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
    const ratio = (a, b) => { const x = lum(a), y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };
    const pairs = "text/panel text/chrome text/hover text/selected muted/panel muted/chrome muted/hover muted/selected accent/panel accent/chrome accent/selected accent-text/accent danger/panel ok/panel text/ok-bg text/warn-bg".split(" ");
    key(",", "Comma", { ctrlKey: true }); const s = () => all(".modal select").find((x) => x.querySelector("optgroup"));
    const list = all("option", await until("le choix du thème", s)), first = s().value, bad = [];
    if (list.filter((o) => o.value.startsWith("modern-of-")).length !== list.filter((o) => !o.value.startsWith("modern")).length) bad.push("un thème classique n'a pas sa version moderne");
    for (const id of list.map((o) => o.value)) {
      type(s(), id); await wait(150); const modern = id.startsWith("modern");
      if ((document.documentElement.dataset.form === "modern") !== modern || !!one(".rail") !== modern) bad.push(id + " : mauvaise forme");
      if (modern) for (const p of pairs) { const r = ratio(...p.split("/")); if (r < 4.5) bad.push(id + " " + p + " " + r.toFixed(1)); }
    }
    type(s(), first); probe.remove(); await wait(200); await click("Fermer", ".modal button"); if (bad.length) throw new Error(bad.join(", "));`)],
  ["Redémarrer : compte et mot de passe retrouvés", async (t) => {
    await t.reopen();
    await t.eval(`await until("l'interface", () => one("button")); const a = (await until("le compte", async () => (await inv("boot")).accounts.filter((x) => x.kind === "imap")))[0];
      // both servers again, with the password of the system keyring
      await inv("account_save", { account: a, password: null, smtpPassword: null, test: true }); await wait(1500);
      if (!all(".tree button.row").some(shown)) key("1", "Digit1", { altKey: true });
      await view("Réception"); await row("Essai ${t.mark}");`);
  }],
  ["Chiffrer la copie locale, redémarrer, revenir en clair", async (t) => {
    const security = `key(",", "Comma", { ctrlKey: true }); await click("Sécurité", ".modal .tabs button");`;
    await t.eval(security + `await click("Chiffrer la copie locale…", ".modal button"); await click("Chiffrer", ".modal footer button");
      await until("la clé de secours", () => /^([0-9A-F]{4}-){15}[0-9A-F]{4}/.test(text(one(".modal .info"))), 60000);
      one(".modal .info").closest(".modal").querySelector("footer button.primary").click(); await button("Ne plus chiffrer…");`);
    await t.reopen();
    await t.eval(`await until("l'interface", () => one("button")); if (!(await inv("vault_on"))) throw new Error("la copie n'est plus chiffrée");
      if (!all(".tree button.row").some(shown)) key("1", "Digit1", { altKey: true });
      await view("Réception"); await row("Essai ${t.mark}"); ` + security + `
      await click("Ne plus chiffrer…", ".modal button"); await click("Ne plus chiffrer", ".modal footer button.primary, .modal footer button.danger");
      await button("Chiffrer la copie locale…"); if (await inv("vault_on")) throw new Error("toujours chiffrée");
      await click("Fermer", ".modal button"); await row("Essai ${t.mark}");`);
  }],
  ["Retirer le compte, sans laisser le mot de passe", (t) => t.eval(`
    const l = (await inv("boot")).accounts.filter((a) => a.kind !== "local"); if (!l.length) throw new Error("aucun compte à retirer");
    for (const a of l) { await inv("account_delete", { id: a.id });
      const kept = await inv("account_save", { account: a, password: null, smtpPassword: null, test: true }).then(() => true, () => false);
      if (kept) { await inv("account_delete", { id: a.id }); throw new Error("mot de passe resté dans le trousseau"); } }
    if ((await inv("boot")).accounts.some((a) => a.kind !== "local")) throw new Error("compte toujours présent");`)],
  // last: what it imports would be in the way of the other steps
  ["Reprendre le courrier de Thunderbird", async (t) => {
    await t.eval(`setTimeout(() => location.reload(), 50);`); await t.pause(2500);
    await t.eval(`await button("Ajouter un compte"); key(",", "Comma", { ctrlKey: true });
    await click("Avancé", ".modal .tabs button"); await click("Venir de Thunderbird ou d'Outlook…", ".modal button"); await click("Thunderbird — essai", ".modal button");
    await until("les dossiers trouvés", () => all(".modal .list label").length === 2 && text(one(".modal")).includes("luc@exemple.invalid"));
    await click("Importer", ".modal footer button"); await until("la fin de l'import", () => text(one(".modal")).includes("Import terminé"));
    await click("Fermer", ".modal footer button"); await view("2025"); await row("Facture reprise");
    await inv("account_delete", { id: "local" }); if ((await inv("boot")).accounts.length) throw new Error("dossiers locaux toujours là");`);
  }],
];
