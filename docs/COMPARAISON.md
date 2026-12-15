# Orbimail et les autres clients

État à la version 0.1.0.

## Repris d'eM Client

| Fonction d'eM Client | Orbimail |
|---|---|
| Plus de 2 comptes (payant) | oui, sans limite |
| Report d'un message, alerte sans réponse (payant) | oui, gardés sur ce poste (pas synchronisés) |
| Envoi programmé, annulation de l'envoi (payant) | oui ; le poste doit être allumé à l'heure dite |
| Publipostage (payant) | oui |
| Notes sur les messages et les contacts (payant) | oui, gardées sur ce poste pour les messages |
| Traduction (payant) | **non** |
| Assistant IA (option payante) | **non**, retiré à la demande ; l'ancienne version est dans l'historique Git |
| Actions rapides, règles, modèles, textes rapides | oui |
| Agenda, tâches, contacts, panneau de la personne | oui |
| PGP | oui |
| S/MIME | **non** |
| Exchange (EWS), Google Agenda et Contacts par leurs API | **non** ; CalDAV et CardDAV seulement |
| Réunion en ligne créée depuis l'agenda (Teams, Zoom, Meet) | **non** |
| Messagerie instantanée intégrée (XMPP) | Teams, Slack, WhatsApp Web… en onglets |
| Pièces jointes envoyées par un nuage (OneDrive, Dropbox, Nextcloud…) | **non** |
| Catégories de la boîte de réception | **non** ; étiquettes, règles et dossiers intelligents |
| Suppression des messages en double | **non** ; contacts seulement |
| Import direct d'Outlook ou de Thunderbird | **non** ; fichiers mbox, eml, ics, vcf et csv |
| Éditeur de thèmes | **non** ; huit palettes fournies, dont six à la fois en style classique et en style moderne |
| Applications mobiles | **non** |

## Repris de Thunderbird et de Betterbird

| Fonction | Orbimail |
|---|---|
| Boîte unifiée, dossiers intelligents, étiquettes, flux RSS | oui |
| Recherche par expression régulière (Betterbird) | oui, `/expression/` |
| Conditions de règle en expression régulière (Betterbird) | oui |
| OpenPGP intégré | oui |
| Extensions | **non** |
| Antispam qui apprend | **non** : celui du serveur, et les règles |
| Forums Usenet (NNTP) | **non** |

## Autres limites connues

- Pas de mise à jour depuis l'application.
- La copie locale des messages n'est pas chiffrée.
- Connexion Google ou Microsoft par navigateur : l'utilisateur doit fournir un identifiant d'application.
