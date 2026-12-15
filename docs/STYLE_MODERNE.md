# La forme « Moderne »

Ce document décrit la forme moderne d'Orbimail pour pouvoir la reprendre dans Orbiterm. La première partie vaut
pour les deux applications ; la dernière dit quoi faire dans Orbiterm, écran par écran.

![Orbimail, style moderne, palette violette](images/moderne-violet.png)

![La même forme avec la palette brune](images/moderne-brun.png)

## Le principe

Une **palette** (les couleurs) et une **forme** (arrondis, espaces, disposition) sont deux choix séparés. Toute palette
existe dans les deux formes ; les thèmes classiques ne sont pas modifiés.

| Sur l'élément racine | Valeurs | Rôle |
|---|---|---|
| `data-theme` | `light`, `dark` | famille claire ou sombre |
| `data-skin` | absent (crème / brun), `graphite`, `graphite-light`, `cyber`, `ascii`, `violet` | palette |
| `data-form` | absent (classique), `modern` | forme |

Dans les composants, `theme.modern` (`theme.svelte.ts`) sert uniquement quand la **disposition** change, par exemple
pour remplacer les onglets verticaux par la colonne d'icônes. Tout le reste passe par le CSS.

## Les règles visuelles

1. **Deux surfaces, pas plus.** `--chrome` pour ce qui entoure (colonne d'icônes, barre latérale), `--panel` pour ce
   qu'on lit. C'est l'écart entre les deux qui sépare les zones, pas un trait.
2. **Presque aucune bordure.** Un trait d'un pixel reste entre deux colonnes de même couleur et autour des champs et des
   boutons secondaires. Pas de cadre autour d'une liste, d'un groupe ou d'une section.
3. **Une seule couleur vive**, `--accent` : action principale, élément actif, point « non lu ». Le reste est en `--text`
   ou `--muted`.
4. **La sélection est un fond doux**, jamais un cadre : `--selected`, soit 17 % d'accent dans la surface.
5. **Une action principale par écran**, en bouton plein. Les autres sont des icônes sans cadre, dont le fond apparaît au survol.
6. **Icônes au trait**, d'une seule couleur : celle du texte, ou l'accent quand l'élément est actif.
7. **Rien à l'écran sans utilité immédiate.** Pas de barre d'outils, menus à la demande, barre d'onglets visible
   seulement s'il y a des onglets, barre d'état seulement s'il y a quelque chose à signaler.
8. **Tout texte reste lisible** : contraste d'au moins 4,5 pour 1, même pour un texte secondaire sur une ligne sélectionnée.

## Les mesures

| Élément | Valeur |
|---|---|
| Texte | 13,5 px, interligne 1,5, Segoe UI Variable Text |
| Titre d'une vue / d'un document | 20 px / 21 px, graisse 600 |
| Petit titre de groupe, date, compteur | 12 px, `--muted` |
| Arrondi : bouton, champ, ligne de la barre latérale | 8 px |
| Arrondi : ligne d'une liste, bandeau, recherche | 10 px |
| Arrondi : menu, bouton de la colonne d'icônes | 12 px |
| Arrondi : fenêtre, palette de commandes | 16 px |
| Arrondi : étiquette, petit bouton dans une ligne | 6 px |
| Colonne d'icônes | 60 px de large, boutons de 42 px, icônes de 22 px (20 px en bas) |
| Ligne de la barre latérale | 32 px de haut, 10 px de marge de chaque côté |
| Bouton / champ | marge intérieure 6 × 14 px / 6 × 10 px |
| Barre d'onglets / onglet | 42 px / 30 px |
| Marge du contenu | 14 px (barres), 28 px (texte à lire), 24 px (fenêtres) |
| Séparation à déplacer | trait de 1 px, zone saisissable de 5 px |
| Ombre d'un menu / d'une fenêtre | `0 10px 34px` / `0 24px 70px`, couleur `--shadow` |
| Icônes | grille de 24, trait de 1,6, bouts ronds |

## Les fichiers

| Fichier | Contenu | Pour Orbiterm |
|---|---|---|
| `src/lib/modern-base.css` | couleurs dérivées, réglages par palette, boutons, champs, menus, fenêtres, palette de commandes | à copier tel quel |
| `src/lib/icons-line.ts` | icônes au trait | à copier, puis à compléter |
| `src/lib/themes.ts` | liste des thèmes, passage d'une forme à l'autre | à copier, en ajoutant `sorciere` à `IDS` et `NAMES` |
| `src/lib/modern.css` | vues propres à Orbimail | à lire comme exemple |
| `src/lib/theme.css` | palettes classiques, presque identique dans les deux applications | une ligne à reporter : la règle ASCII des bordures porte `:not([data-form])` |

L'ordre d'import compte : `theme.css`, `modern-base.css`, puis `modern.css`.

### Donner la forme moderne à une palette

Rien n'est obligatoire : la première règle de `modern-base.css` calcule bordures, sélection et fonds à partir de
`--text`, `--accent`, `--chrome` et `--panel`. On ajoute ensuite un bloc court, seulement pour ce qui doit changer :

```css
:root[data-form="modern"][data-skin="graphite"] {
  --chrome: #222427; /* surfaces plus calmes que dans la version classique */
  --accent: #8bbcf0; /* plus clair : lisible en petit texte */
}
```

L'essai « Passer en revue tous les thèmes » (`npm run essais`) applique chaque thème et mesure les contrastes.

### Écrire une règle pour une vue

Les styles des composants Svelte sont plus « lourds » qu'un simple sélecteur. Toutes les règles d'une vue vont donc dans
un bloc volontairement plus lourd :

```css
:root[data-form="modern"][data-theme][data-form] {
  & .tbar { height: 40px; border: none; }
}
```

Les règles générales (bouton, champ) sont au contraire dans `:where(…)`, pour que chaque composant garde les siennes.

## Application à Orbiterm

`MenuBar`, `Modal`, `ContextMenu` et `Toolbar` sont les mêmes composants dans les deux applications : avec
`modern-base.css`, menus et fenêtres sont déjà modernes.

### Branchement

1. Copier les trois fichiers, importer les deux CSS dans `+page.svelte`.
2. `theme.svelte.ts` : ajouter `modern: false`.
3. `+page.svelte` : dans l'effet du thème, poser `data-form` et `theme.modern` (reprendre celui d'Orbimail). Dans le menu
   Affichage, une case « Style moderne » et les thèmes de la forme choisie. « Mode sombre » doit garder la forme en cours.
4. `prefs.ts` : `UI_THEMES` vient désormais de `themes.ts`. Les noms déjà enregistrés restent valables.
5. `Icon.svelte` : `(theme.modern && lineIcon(name)) || …`, comme dans Orbimail.
6. Icônes au trait à dessiner, par ordre d'importance :
   - sessions : `ssh` `terminal` `shell` `wsl` `rdp` `vnc` `sftp` `ftp` `telnet` `rlogin` `serial` `mosh` `session` `sessions` ;
   - outils : `tunnel` `multiexec` `split` `macro` `record` `play` `stop` `servers` `network` `scan` `ports` `wol` `packages`
     `xserver` `xserver_off` `display` ;
   - petits signes : `back` `forward` `chevron` `caret` `gamepad` `flex`, qui peuvent attendre.

### Écran par écran

| Écran | Aujourd'hui | Forme moderne |
|---|---|---|
| Onglets verticaux (`.vtabs`, 24 px) | texte tourné | colonne d'icônes (`.rail`) : Sessions, Outils, Macros, SFTP ; en bas tunnels, paramètres, menu |
| Barre d'outils (`Toolbar`) | gros boutons avec texte | supprimée : MultiExec, écran partagé et serveurs dans la colonne d’icônes, le reste dans les menus |
| Barre latérale | connexion rapide, mini-barre, filtre | bouton plein « Nouvelle session », puis un seul champ qui filtre et connecte |
| Arbre des sessions (`.row`, 20 px) | lignes collées, cadre de sélection | lignes de 30 px, arrondi 8 px, fond `--selected`. Garder un réglage serré : certains ont des centaines de sessions |
| Onglets (`.tab`) | languettes de 27 px | pastilles de 30 px ; le point d'état reste **le premier élément**. La barre reste visible dès la première session |
| Bandeau du terminal (`.tbar`) | fond `--chrome`, « Fin » en rouge plein | fond `--panel`, boutons sans cadre, rouge seulement au survol |
| Écran partagé (`.pane`) | cadres | 8 px d'espace entre les terminaux, arrondi 10 px, 2 px d'accent autour de l'actif |
| Suivi du serveur (`.info`) | barre de 22 px | texte `--muted`, jauges arrondies, couleur d'alerte seulement en cas de charge forte |
| SFTP (`.item`, 20 px) | lignes collées | lignes de 28 px, actions au survol, chemin dans un champ sans cadre |
| Accueil (`.card`) | carte encadrée | pas de carte : grand champ de recherche, sessions récentes en lignes |
| Barre d'état (`.status`) | toujours là | seulement si tunnel, serveur, MultiExec ou enregistrement de macro actif |

### À ne pas faire

- **Ne pas changer les couleurs du terminal.** Elles suivent leur propre réglage (`termthemes.ts`) ; la forme s'arrête
  au bord du terminal, avec 8 à 12 px de marge autour.
- **Ne pas cacher un état important** : MultiExec, enregistrement de macro et tunnel actif doivent rester visibles en permanence.
- **Ne pas perdre de lignes de terminal.** Compter la hauteur totale des barres : elle doit rester inférieure ou égale à
  celle de la forme classique (barre d'outils comprise).
- **Vues natives** (RDP, navigateur) : elles passent au-dessus de la page et ignorent les arrondis. Leur garder un bord droit.
- **Colonne d'icônes** : chaque bouton a un `title` et un `aria-label`, puisqu'il n'a plus de texte.

### Ordre conseillé

1. Branchement et palettes : menus et fenêtres changent aussitôt, sans risque pour le reste.
2. Icônes des sessions, barre latérale et arbre.
3. Colonne d'icônes à la place des onglets verticaux et de la barre d'outils.
4. Onglets, bandeau du terminal, écran partagé.
5. SFTP, accueil, outils, barre d'état.

À chaque étape : vérifier la forme classique (elle ne doit pas bouger), une palette claire, une sombre et ASCII.
