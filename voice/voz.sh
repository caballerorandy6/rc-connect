#!/bin/sh
# Dice en qué carpeta están los avisos grabados de la clínica de ese número: «aviso», «cerrada»,
# «grabacion» y «menu». Primero los que se hayan grabado para ella en el servidor, luego los que
# vienen con la centralita y, si no tiene, los generales, que no dicen ningún nombre.
# Todos los números de una clínica comparten avisos: la aplicación deja en «avisos» el principal.
clave=$(awk '$1 == "avisos" { print $2 }' "/var/spool/asterisk/horarios/$1" 2>/dev/null)
clave=${clave:-$1}
for carpeta in /var/spool/asterisk/avisos /usr/share/asterisk/sounds/rc; do
  # Tiene que estar el juego entero: un menú sin su aviso de buzón dejaría la llamada en silencio.
  if [ -r "$carpeta/$clave/aviso.wav16" ] && [ -r "$carpeta/$clave/cerrada.wav16" ] \
    && [ -r "$carpeta/$clave/grabacion.wav16" ] && [ -r "$carpeta/$clave/menu.wav16" ]; then
    printf %s "$carpeta/$clave"
    exit
  fi
done
printf /usr/share/asterisk/sounds/rc/general
