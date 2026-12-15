#!/bin/bash
# Serveurs jetables pour les tests d'intégration (Debian) : IMAP 1143, POP3 1110, LMTP 2400 (dovecot),
# SMTP 1025 (aiosmtpd, remet le courrier à dovecot), CalDAV / CardDAV 5232 (radicale).
# Comptes : marie@test.lan et paul@test.lan, mot de passe « secret ».
# Paquets : dovecot-imapd dovecot-pop3d dovecot-lmtpd radicale python3-aiosmtpd
set -e
D=/tmp/orbimail-test
HERE=$(cd "$(dirname "$0")" && pwd)
[ "$1" = "stop" ] || [ -z "$1" ] || { echo "usage : $0 [stop]"; exit 1; }
[ -f $D/dovecot/master.pid ] && kill "$(cat $D/dovecot/master.pid)" 2>/dev/null || true
for p in smtp radicale; do [ -f $D/$p.pid ] && kill "$(cat $D/$p.pid)" 2>/dev/null || true; done
sleep 1
rm -rf $D
[ "$1" = "stop" ] && exit 0
mkdir -p $D/mail $D/dovecot $D/dav
id vtest >/dev/null 2>&1 || useradd -r -s /usr/sbin/nologin vtest
chown vtest $D/mail
for u in marie paul; do echo "$u@test.lan:{PLAIN}secret"; done > $D/users
cat > $D/dovecot.conf <<C
dovecot_config_version = 2.4.1
dovecot_storage_version = 2.4.1
base_dir = $D/dovecot
log_path = $D/dovecot.log
protocols = imap pop3 lmtp
ssl = no
auth_allow_cleartext = yes
mail_uid = vtest
mail_gid = vtest
first_valid_uid = 1
mail_home = $D/mail/%{user}
mail_driver = maildir
mail_path = ~/Maildir
mailbox_list_layout = fs
auth_mechanisms = plain login
passdb passwd-file {
  passwd_file_path = $D/users
}
userdb static {
  fields {
    uid = vtest
    gid = vtest
  }
}
namespace inbox {
  inbox = yes
  separator = /
  mailbox Drafts {
    special_use = \\Drafts
    auto = subscribe
  }
  mailbox Sent {
    special_use = \\Sent
    auto = subscribe
  }
  mailbox Trash {
    special_use = \\Trash
    auto = subscribe
  }
  mailbox Junk {
    special_use = \\Junk
    auto = subscribe
  }
  mailbox Archive {
    special_use = \\Archive
    auto = subscribe
  }
}
service imap-login {
  inet_listener imap {
    port = 1143
  }
  inet_listener imaps {
    port = 0
  }
}
service pop3-login {
  inet_listener pop3 {
    port = 1110
  }
  inet_listener pop3s {
    port = 0
  }
}
service lmtp {
  inet_listener lmtp {
    port = 2400
  }
}
C
dovecot -c $D/dovecot.conf
setsid nohup python3 "$HERE/smtp.py" > $D/smtp.log 2>&1 &
echo $! > $D/smtp.pid
for u in marie paul; do echo "$u@test.lan:secret"; done > $D/dav-users
cat > $D/radicale.conf <<C
[server]
hosts = 0.0.0.0:5232
[auth]
type = htpasswd
htpasswd_filename = $D/dav-users
htpasswd_encryption = plain
[storage]
filesystem_folder = $D/dav
C
setsid nohup radicale -C $D/radicale.conf > $D/radicale.log 2>&1 &
echo $! > $D/radicale.pid
# attend que tout réponde (jusqu'à 30 s sur une machine occupée)
for p in 1143 1110 1025 2400 5232; do
  for i in $(seq 1 150); do (exec 3<>/dev/tcp/127.0.0.1/$p) 2>/dev/null && break; sleep 0.2; done
  (exec 3<>/dev/tcp/127.0.0.1/$p) 2>/dev/null || { echo "le serveur du port $p ne démarre pas"; exit 1; }
done
A="http://marie%40test.lan:secret@127.0.0.1:5232/marie%40test.lan"
curl -s -o /dev/null -w "agenda %{http_code}\n" -X MKCOL "$A/agenda/" -d '<?xml version="1.0"?><mkcol xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><set><prop><resourcetype><collection/><C:calendar/></resourcetype><displayname>Bureau</displayname><C:supported-calendar-component-set><C:comp name="VEVENT"/><C:comp name="VTODO"/></C:supported-calendar-component-set></prop></set></mkcol>'
curl -s -o /dev/null -w "carnet %{http_code}\n" -X MKCOL "$A/carnet/" -d '<?xml version="1.0"?><mkcol xmlns="DAV:" xmlns:R="urn:ietf:params:xml:ns:carddav"><set><prop><resourcetype><collection/><R:addressbook/></resourcetype><displayname>Clients</displayname></prop></set></mkcol>'
ss -ltn | grep -E '1143|1110|1025|2400|5232' | awk '{print $4}'
