"""SMTP de test : identification obligatoire, remise à dovecot par LMTP."""
import smtplib
import time

from aiosmtpd.controller import Controller
from aiosmtpd.smtp import AuthResult


class Deliver:
    async def handle_DATA(self, server, session, env):
        try:
            with smtplib.LMTP("127.0.0.1", 2400) as l:
                # un par un : smtplib ne lit qu'une réponse LMTP par message
                for r in env.rcpt_tos:
                    l.sendmail(env.mail_from, [r], env.original_content)
        except smtplib.SMTPException as e:
            return f"550 {e}".replace("\n", " ")
        return "250 OK"


def login(server, session, envelope, mechanism, data):
    return AuthResult(success=data.password == b"secret", handled=False)


Controller(Deliver(), hostname="0.0.0.0", port=1025, authenticator=login, auth_require_tls=False, auth_required=True, data_size_limit=60_000_000).start()
while True:
    time.sleep(3600)
