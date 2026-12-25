#!/bin/sh
# Kurzbefehl «sesam» nur beim Entfernen löschen, nicht beim Update
if [ "$1" = remove ] || [ "$1" = purge ]; then
  [ -L /usr/bin/sesam ] && rm -f /usr/bin/sesam
fi
exit 0
