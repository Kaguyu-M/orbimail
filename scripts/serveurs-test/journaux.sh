#!/bin/bash
# Fin des journaux des serveurs de test.
for f in smtp radicale dovecot; do echo "== $f"; tail -n "${1:-15}" /tmp/orbimail-test/$f.log; done
ss -ltn | grep -cE '1143|1110|1025|2400|5232'
