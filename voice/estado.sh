#!/bin/sh
# Dice cómo está la clínica de ese número: abierta, menu (abierta y con menú) o cerrada.
# El horario lo deja la aplicación. Sin él, o si caducó, se supone abierta: es mejor que suene.
horario=/var/spool/asterisk/horarios/$1
[ -r "$horario" ] || { printf abierta; exit; }
awk -v ahora="$(date +%s)" '
  $1 == "menu" { menu = $2; next }
  { fin = $2 }
  $1 <= ahora && ahora < $2 { abierta = 1 }
  END {
    if (fin && fin <= ahora) abierta = 1
    printf "%s", !abierta ? "cerrada" : menu ? "menu" : "abierta"
  }' "$horario"
