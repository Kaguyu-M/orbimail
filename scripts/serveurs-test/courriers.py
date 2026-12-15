#!/usr/bin/env python3
"""Dépose des courriers d'exemple chez marie@test.lan (conversation, invitation, lettre
d'information, hameçonnage, pièces jointes) pour essayer l'interface."""
import base64
import re
import smtplib
import time
from datetime import datetime, timedelta, timezone
from email import policy
from email.message import EmailMessage
from email.utils import format_datetime

PNG = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAoAAAAKCAYAAACNMs+9AAAAFUlEQVR42mNk+M9Qz0AEYBxVSF+FABJADveWkH6oAAAAAElFTkSuQmCC")
NOW = datetime.now(timezone.utc)


def mail(sender, subject, html, hours, mid, ref=None, to="Marie Durand <marie@test.lan>", **head):
    m = EmailMessage()
    m["From"], m["To"], m["Subject"] = sender, to, subject
    m["Date"] = format_datetime(NOW - timedelta(hours=hours))
    m["Message-ID"] = f"<{mid}@test.lan>"
    if ref:
        m["In-Reply-To"] = m["References"] = f"<{ref}@test.lan>"
    for k, v in head.items():
        m[k.replace("_", "-")] = v
    m.set_content(re.sub(r"<[^>]+>", "", re.sub(r"</p>|<br>", "\n", html)))
    m.add_alternative(html, subtype="html")
    return m


out = []
paul = "Paul Martin <paul@test.lan>"
out.append(mail(paul, "Devis rénovation du bureau", "<p>Bonjour Marie,</p><p>Vous trouverez ci-joint le devis pour la rénovation du bureau. Pouvez-vous me donner votre accord avant vendredi ?</p><p>Cordialement,<br>Paul</p>", 50, "devis1"))
out[-1].add_attachment(b"%PDF-1.4 essai", maintype="application", subtype="pdf", filename="Devis 2026-114.pdf")
out[-1].add_attachment(PNG, maintype="image", subtype="png", filename="plan.png")
out.append(mail(paul, "Re: Devis rénovation du bureau", "<p>Petite précision : le délai est de trois semaines, et l'acompte de 1 200 € est à verser avant le 10.</p><blockquote>Vous trouverez ci-joint le devis…</blockquote>", 26, "devis2", "devis1"))
out.append(mail(paul, "Re: Devis rénovation du bureau", "<p>Avez-vous pu regarder ? Je bloque l'équipe pour lundi.</p>", 2, "devis3", "devis2", Importance="high", X_Priority="1"))
out.append(mail("Gazette du Libre <lettre@gazette.example>", "Les nouveautés de décembre", "<div style='background:#f4f0ff;padding:20px'><h1 style='color:#6d28d9'>La Gazette</h1><p>Trois logiciels libres à découvrir ce mois-ci.</p><img src='https://gazette.example/banniere.png' width=400 height=120><p><a href='https://gazette.example/lire'>Lire la suite</a></p><img src='https://pixel.example/t.gif' width=1 height=1></div>", 5, "gazette", List_Unsubscribe="<mailto:stop@gazette.example?subject=stop>, <https://gazette.example/stop>", List_Id="<gazette.example>"))
out.append(mail('"Service client Ma Banque" <secu@mabanque.fr.evil.example>', "URGENT : votre compte sera bloqué", "<p>Cher client,</p><p>Confirmez vos informations : <a href='http://mabanque.fr.evil.example/login'>https://www.mabanque.fr/connexion</a></p>", 8, "banque"))
start = (NOW + timedelta(days=1)).replace(hour=13, minute=0, second=0, microsecond=0)
ics = f"""BEGIN:VCALENDAR\r
VERSION:2.0\r
PRODID:-//essai//FR\r
METHOD:REQUEST\r
BEGIN:VEVENT\r
UID:reunion-1@test.lan\r
DTSTAMP:{NOW:%Y%m%dT%H%M%SZ}\r
DTSTART:{start:%Y%m%dT%H%M%SZ}\r
DTEND:{start + timedelta(hours=1):%Y%m%dT%H%M%SZ}\r
SUMMARY:Point d'équipe\r
LOCATION:Salle Pluton\r
ORGANIZER;CN=Paul Martin:mailto:paul@test.lan\r
ATTENDEE;CN=Marie Durand;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:marie@test.lan\r
END:VEVENT\r
END:VCALENDAR\r
"""
m = mail(paul, "Invitation : Point d'équipe", "<p>Bonjour, voici l'invitation pour demain.</p>", 1, "invit")
m.add_alternative(ics, subtype="calendar", params={"method": "REQUEST"})
out.append(m)
out.append(mail("Léa Petit <lea@famille.example>", "Photos du week-end 🏔️", "<p>Coucou ! Regarde comme il faisait beau. On remet ça en janvier ?</p><p>Bises, Léa</p>", 30, "photos"))
out[-1].add_attachment(PNG, maintype="image", subtype="png", filename="montagne.png")
for i in range(40):
    out.append(mail(f"Collègue {i % 7 + 1} <collegue{i % 7 + 1}@test.lan>", f"Compte rendu n° {i + 1}", f"<p>Voici le compte rendu numéro {i + 1}. Rien de particulier cette semaine.</p>", 60 + i * 17, f"cr{i}-{int(time.time())}"))

with smtplib.LMTP("127.0.0.1", 2400) as s:
    for m in out:
        s.sendmail(m["From"], ["marie@test.lan"], m.as_bytes(policy=policy.SMTP))
print(len(out), "courriers déposés")
