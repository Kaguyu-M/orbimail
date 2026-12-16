# Orbimail et les autres clients

État après la version 0.1.2.

## Repris d'eM Client

| Fonction d'eM Client | Orbimail |
|---|---|
| Plus de 2 comptes (payant) | oui, sans limite |
| Report d'un message, alerte sans réponse (payant) | oui, gardés sur ce poste (pas synchronisés) |
| Envoi programmé, annulation de l'envoi (payant) | oui ; le poste doit être allumé à l'heure dite |
| Publipostage (payant) | oui |
| Notes sur les messages et les contacts (payant) | oui, gardées sur ce poste pour les messages |
| Traduction (payant) | oui, avec votre clé DeepL ou un serveur LibreTranslate (le vôtre, par exemple) ; rien n'est envoyé sans un clic |
| Assistant IA (option payante) | **non**, retiré à la demande ; l'ancienne version est dans l'historique Git |
| Actions rapides, règles, modèles, textes rapides | oui |
| Agenda, tâches, contacts, panneau de la personne | oui |
| PGP | oui |
| S/MIME | oui : signature, chiffrement, certificats .p12 / .pfx ; clés RSA et P-256 (chiffrement : RSA). La révocation d'un certificat n'est pas contrôlée |
| Exchange (EWS), Google Agenda et Contacts par leurs API | **non** ; CalDAV et CardDAV seulement |
| Réunion en ligne créée depuis l'agenda (Teams, Zoom, Meet) | **non** |
| Messagerie instantanée intégrée (XMPP) | Teams, Slack, WhatsApp Web… en onglets |
| Pièces jointes envoyées par un nuage (OneDrive, Dropbox, Nextcloud…) | **non** |
| Catégories de la boîte de réception | **non** ; étiquettes, règles et dossiers intelligents |
| Suppression des messages en double | oui, par dossier ou pour tout un compte ; les copies vont à la corbeille |
| Import direct d'Outlook ou de Thunderbird | oui : profil Thunderbird, fichiers Outlook .pst (pas les .ost, dont le contenu est sur le serveur) ; mots de passe à ressaisir |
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
| Antispam qui apprend | oui, à activer dans Paramètres → Lecture ; il apprend et décide sur ce poste |
| Forums Usenet (NNTP) | **non** |

## Autres limites connues

- Mise à jour depuis l'application : installeur Windows seulement, et pour les versions signées ; ailleurs, Orbimail prévient et ouvre la page de téléchargement.
- Le chiffrement de la copie locale est proposé, pas imposé. Les pièces jointes ouvertes passent en clair par le dossier temporaire, vidé au démarrage suivant.
- Connexion Google ou Microsoft par navigateur : une fois par fournisseur, il faut créer un identifiant d'application gratuit ; Orbimail donne la marche à suivre.
