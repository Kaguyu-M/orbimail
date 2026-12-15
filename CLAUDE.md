# Orbimail — consignes pour Claude Code

Client mail, agenda et contacts Windows + Linux (Tauri 2 + Rust, SvelteKit / Svelte 5), apparence reprise d'Orbiterm.
Fonctionnalités : `README.md` ; écarts avec les autres clients : `docs/COMPARAISON.md`.

## Langue et style

- Répondre **en français**. Commits et docs : français. Commentaires du code : anglais.
- Interface bilingue : le texte français sert de clé, `tr("Fermer")` (valeurs `{n}`, jamais `${…}`), anglais dans
  `src/lib/i18n-en.ts` ; côté Rust `tr!("français", "English")`. `npm run i18n` doit afficher 0 problème.
- `README.md` et `README.en.md` changent ensemble.
- Commits : auteur `Kaguyu-M <213601983+Kaguyu-M@users.noreply.github.com>`, jamais une autre adresse.
- Thème = palette (`data-skin`, `data-theme`) + forme (`data-form`), liste dans `src/lib/themes.ts`. Forme moderne : `modern-base.css`
  (commun avec Orbiterm), `modern.css` (vues d'Orbimail), `icons-line.ts`, disposition sous `theme.modern` ; règles et reprise dans
  Orbiterm : `docs/STYLE_MODERNE.md`. Vérifier chaque écran dans un thème classique, un moderne **et** ASCII moderne.
- Pas d'assistant IA pour l'instant (décision de l'utilisateur).
- Ne pas modifier les thèmes crème et brun. Paquets : pas d'AppImage.

## Commandes

```bash
npm run check && npm run i18n && npm test && npm run build
cd src-tauri && cargo test --locked && cargo clippy --locked --all-targets -- -D warnings
npm run installer                 # Windows : construit, installe et lance, sans GitHub
```
- Serveurs d'essai (Debian sous WSL) : `scripts/serveurs-test/lancer.sh` (IMAP 1143, POP3 1110, SMTP 1025, DAV 5232, comptes
  `marie@test.lan` et `paul@test.lan`) ; il remet les boîtes à zéro. `courriers.py` y dépose des messages d'exemple.
  Puis `ORBIMAIL_TEST_HOST=localhost cargo test --test serveurs -- --ignored --test-threads=1`.
- Essais complets, à lancer avant d'installer ou de publier : `npm run essais` (code, vrais protocoles, parcours dans une copie
  isolée sous Windows), `npm run essais -- linux` (vrai paquet .deb sur les VM de test), `npm run essais -- tout`. Résultats et
  captures dans `essais-resultats/`. Parcours : `scripts/essais/parcours.mjs`, à compléter avec chaque nouvelle fonction.
  Les VM sont dans `.essais.json` (non publié), leur mot de passe dans la variable `ORBIMAIL_VM_PW`, jamais dans un fichier.
- Recherche des serveurs d'une adresse : `discover.rs` ; essai réel (DNS, OVH) : `cargo test --lib hosted_at_ovh -- --ignored`.
- Essais de l'interface : `ORBIMAIL_CONFIG_DIR` et `WEBVIEW2_USER_DATA_FOLDER` (dossiers jetables), `ORBIMAIL_LOG=info`. Retirer les comptes d'essai ensuite
  (leurs mots de passe sont dans le trousseau).
- Supprimer `src-tauri/target/debug` après un gros chantier.

## Règles de code

- Mots de passe et clés : uniquement dans le trousseau. Jamais dans un fichier, un export, un journal ou un commit.
- Le HTML des messages est nettoyé par `clean.rs` et affiché dans une iframe isolée : jamais de `{@html}` d'un message.
  Les images distantes passent par Rust, jamais par la page (CSP).
- Toute modification d'un message est appliquée localement puis mise en file (`ops`) : l'interface n'attend pas le serveur.
- Jamais de glisser-déposer HTML5 (désactivé par Tauri sous Windows) : `drag.svelte.ts`, événements pointeur.
- Nouvel appel de plugin Tauri : vérifier `src-tauri/capabilities/default.json`.

## Publication

Étiquette `vX.Y.Z` (= `package.json`, `tauri.conf.json`, `Cargo.toml`), **seulement quand l'utilisateur le demande**.
