# Orbimail

**Français** · [English](README.en.md)

Client de messagerie tout-en-un pour Windows et Linux : courrier, agendas, contacts, tâches, notes, flux RSS et
messageries d'équipe dans une seule fenêtre à onglets. Application originale, dont les fonctions s'inspirent d'eM Client,
Thunderbird et Betterbird, et l'apparence d'[Orbiterm](https://github.com/Kaguyu-M/orbiterm).

> Version 0.1 : première version, encore jeune. Gardez une copie de vos messages sur le serveur (IMAP).

| Domaine | Fonctionnalités |
|---|---|
| Comptes | IMAP (réception immédiate), POP3, SMTP ; nombre de comptes illimité ; réglages trouvés à partir de l'adresse, y compris pour un domaine hébergé chez OVH, Google, Microsoft, Gandi, Infomaniak… ; mot de passe dans le trousseau du système ; adresses secondaires ; profils **professionnel / personnel** avec heures de silence propres à chacun |
| Courrier | boîte de réception unifiée, conversations, dossiers intelligents, favoris, étiquettes, épingles, notes sur un message, **report à plus tard**, **alerte sans réponse**, conversation ignorée, « Annuler » après archivage, déplacement ou suppression, consultation hors connexion |
| Recherche | texte intégral et opérateurs (`de:` `à:` `sujet:` `dossier:` `tag:` `avec:pj` `est:nonlu` `après:7j` `plus:5M` `/expression/`, `-` pour exclure) |
| Rédaction | éditeur enrichi ou texte brut, signatures par compte, modèles, textes rapides (mot + Tab), **annulation de l'envoi**, **envoi programmé**, publipostage, accusé de lecture, alerte de pièce jointe oubliée |
| Automatisation | règles à l'arrivée, actions rapides (Ctrl+1 à 9), palette de commandes (Ctrl+K), raccourcis modifiables |
| Vie privée | images distantes bloquées, **mouchards** repérés et nommés, alerte quand un lien ne mène pas où il le dit, désabonnement en un clic, signature et chiffrement **OpenPGP** et **S/MIME**, copie locale chiffrée en option, **antispam qui apprend** sur ce poste, traduction par le service de votre choix |
| Agenda, tâches | CalDAV, agendas locaux ou en ligne (ICS), vues jour / semaine / mois / liste, répétitions, rappels, invitations envoyées et reçues, ajout rapide « Déjeuner demain 12h30 @ Lyon » |
| Contacts | CardDAV et carnets locaux, listes de diffusion, fusion des doublons, anniversaires, import vCard et CSV |
| Autres | notes, toutes les pièces jointes en une vue, flux RSS / Atom, Teams / Slack / WhatsApp Web en onglets |
| Données | **reprise de Thunderbird et d'Outlook** (courrier, contacts, agendas, tâches, réglages des comptes), import et export (mbox, eml, ics, vcf, csv), sauvegarde automatique, restauration |
| Mise à jour | nouvelle version signalée ; sous Windows, installée depuis l'application après vérification de sa signature |
| Apparence | français et anglais, style moderne épuré ou style classique, chacun en crème, brun, gris clair, gris sombre, cyberpunk ou ASCII ; violet clair ou sombre en moderne |

Ce qui manque par rapport à eM Client, Thunderbird et Betterbird : [`docs/COMPARAISON.md`](docs/COMPARAISON.md).

## Installer depuis les sources

Il faut [Node.js](https://nodejs.org) 22 et [Rust](https://rustup.rs) stable.

```bash
npm ci
npm run installer            # Windows : construit, installe pour l'utilisateur, lance
npx tauri build              # Linux : .deb et .rpm dans src-tauri/target/release/bundle
```

`npm run installer` peut être relancé après chaque modification : comptes, messages et réglages sont conservés.

## Connecter un compte

- **La plupart des fournisseurs** : adresse et mot de passe suffisent.
- **Domaine chez OVH** : adresse complète et mot de passe de l'adresse (celui du webmail). Le serveur est trouvé seul, aussi
  pour les offres Email Pro et Exchange.
- **Gmail, iCloud, Yahoo** : créez un *mot de passe d'application* (Orbimail donne le lien).
- **Outlook.com, Microsoft 365** : bouton « Microsoft » de la fenêtre d'ajout, puis connexion dans le navigateur. La première fois,
  Microsoft demande un identifiant d'application, gratuit : Orbimail ouvre la page et donne les étapes. Le bouton « Google » marche de même.
  Exchange (EWS, Graph) n'est pas pris en charge : le compte doit autoriser IMAP et SMTP.

## Venir d'un autre programme

Menu Fichier → « Venir de Thunderbird ou d'Outlook… ». Le profil Thunderbird et les fichiers Outlook (.pst) sont trouvés seuls ou
choisis à la main ; ils ne sont que lus. Un second import ne double rien. Les mots de passe ne sont pas repris.

## Sécurité

Mots de passe et clés : uniquement dans le trousseau du système (Gestionnaire d'identifiants Windows, Secret Service sous
Linux).

Les messages gardés hors connexion sont dans un fichier de votre profil, en clair au départ. Paramètres → Sécurité →
« Chiffrer la copie locale… » le chiffre (SQLCipher, AES-256), ainsi que les sauvegardes. Notez la **clé de secours** affichée :
elle est demandée si le trousseau est perdu ou pour restaurer une sauvegarde sur un autre ordinateur, et personne ne peut la
retrouver. L'ancien fichier en clair est supprimé, mais un disque peut en garder des traces : chiffrer aussi le disque
(BitLocker, LUKS) reste la meilleure protection contre le vol.

## Licence

MIT. Voir [`LICENSE`](LICENSE).
