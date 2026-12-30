#!/bin/sh
# Crea su certificado, lo deja a la vista de la centralita para que pueda comprobarlo, y arranca.
llaves=/etc/asterisk/keys
mkdir -p "$llaves" /compartido
openssl req -x509 -newkey rsa:2048 -nodes -days 30 -subj "/CN=operadora" -addext "subjectAltName=DNS:operadora" \
  -keyout "$llaves/operadora.key" -out "$llaves/operadora.crt" 2>/dev/null
cp "$llaves/operadora.crt" /compartido/operadora.crt
chown -R asterisk:asterisk "$llaves"
mkdir -p /var/log/asterisk/cel-custom /var/log/asterisk/seguridad
chown -R asterisk:asterisk /var/log/asterisk
: > /tmp/salientes
chown asterisk /tmp/salientes
exec asterisk -f -U asterisk
