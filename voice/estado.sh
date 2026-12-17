#!/bin/sh
# Dice cómo está la clínica de ese número: abierta, menu (abierta y con menú) o cerrada.
# Detrás va un 1 si hay que grabar: «menu,1».
# El horario lo deja la aplicación. Sin él, o si caducó, se supone abierta: es mejor que suene.
horario=/var/spool/asterisk/horarios/$1
[ -r "$horario" ] || { printf abierta,0; exit; }
awk -v ahora="$(date +%s)" '
  $1 == "menu" { menu = $2; next }
  $1 == "grabar" { grabar = $2; next }
  { fin = $2 }
  $1 <= ahora && ahora < $2 { abierta = 1 }
  END {
    if (fin && fin <= ahora) abierta = 1
    printf "%s,%d", !abierta ? "cerrada" : menu ? "menu" : "abierta", grabar
  }' "$horario"
