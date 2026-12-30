#!/bin/sh
# Dice cómo está la clínica de ese número: abierta, menu (abierta y con menú) o cerrada.
# Detrás van: un 1 si hay que grabar; los números a los que se desvía si nadie contesta y si está
# cerrada; los puestos en los que suena, y los de facturación, separados por guiones:
# «menu,1,8002,,101-102,103,». Al final, el teléfono de guardia. Lo que no hay queda vacío.
# Todo lo deja la aplicación. Sin horario, o si caducó, se supone abierta: es mejor que suene.
horario=/var/spool/asterisk/horarios/$1
[ -r "$horario" ] || { printf abierta,0,,,,,; exit; }
awk -v ahora="$(date +%s)" '
  $1 == "menu" { menu = $2; next }
  $1 == "grabar" { grabar = $2; next }
  $1 == "desvio" { desvio = $2; next }
  $1 == "desvio_cerrada" { cerrada = $2; next }
  $1 == "puestos" { puestos = $2; next }
  $1 == "facturacion" { facturacion = $2; next }
  $1 == "guardia" { guardia = $2; next }
  { fin = $2 }
  $1 <= ahora && ahora < $2 { abierta = 1 }
  END {
    if (fin && fin <= ahora) abierta = 1
    printf "%s,%d,%s,%s,%s,%s,%s", !abierta ? "cerrada" : menu ? "menu" : "abierta", grabar, desvio, cerrada, puestos, facturacion, guardia
  }' "$horario"
