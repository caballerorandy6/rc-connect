#!/bin/sh
# Avisa a la aplicación de que las llamadas que hubiera se cortaron y arranca la centralita.
eventos=/var/log/asterisk/cel-custom/eventos.csv
# La línea anterior pudo quedar a medias.
printf '\n%s.000000|{"extra":"restarted"}\n' "$(date +%s)" >> "$eventos"
chown asterisk:asterisk "$eventos"
exec asterisk -f -U asterisk -vvv
