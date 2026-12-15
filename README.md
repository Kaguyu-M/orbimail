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
| Vie privée | images distantes bloquées, **mouchards** repérés et nommés, alerte quand un lien ne mène pas où il le dit, désabonnement en un clic, **OpenPGP** (signature, chiffrement) |
| Agenda, tâches | CalDAV, agendas locaux ou en ligne (ICS), vues jour / semaine / mois / liste, répétitions, rappels, invitations envoyées et reçues, ajout rapide « Déjeuner demain 12h30 @ Lyon » |
| Contacts | CardDAV et carnets locaux, listes de diffusion, fusion des doublons, anniversaires, import vCard et CSV |
| Autres | notes, toutes les pièces jointes en une vue, flux RSS / Atom, Teams / Slack / WhatsApp Web en onglets |
| Données | import et export (mbox, eml, ics, vcf, csv), sauvegarde automatique, restauration |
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
- **Outlook.com, Microsoft 365** : Microsoft n'accepte que la connexion par navigateur, d'une application déclarée. Créez un
  identifiant gratuit sur [entra.microsoft.com](https://entra.microsoft.com) (type « client public »), puis collez-le dans Paramètres → Avancé.
  Exchange (EWS, Graph) n'est pas pris en charge : le compte doit autoriser IMAP et SMTP.

## Sécurité

Mots de passe et clés : uniquement dans le trousseau du système (Gestionnaire d'identifiants Windows, Secret Service sous
Linux). Les messages gardés hors connexion sont dans un fichier **non chiffré** de votre profil : chiffrez le disque
(BitLocker, LUKS) si le poste peut être volé.

## Licence

MIT. Voir [`LICENSE`](LICENSE).
