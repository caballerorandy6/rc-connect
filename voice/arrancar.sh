#!/bin/sh
# Avisa a la aplicación de que las llamadas que hubiera se cortaron y arranca la centralita.
eventos=/var/log/asterisk/cel-custom/eventos.csv
# La aplicación cifra y borra lo que deja aquí la centralita. Nadie más entra en estas carpetas.
for carpeta in /var/log/asterisk/cel-custom /var/spool/asterisk/mensajes /var/spool/asterisk/grabaciones; do
  chown asterisk:10001 "$carpeta"
  chmod 2770 "$carpeta"
done
# La línea anterior pudo quedar a medias.
printf '\n%s.000000|{"extra":"restarted"}\n' "$(date +%s)" >> "$eventos"
chown asterisk:asterisk "$eventos"
exec asterisk -f -U asterisk
