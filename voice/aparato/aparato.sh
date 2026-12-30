#!/bin/sh
# Se registra como el aparato de un puesto (m102 es el de la extensión 102), descuelga solo
# y emite un tono de 1320 Hz para que la prueba sepa que el audio llega. Con LLAMAR, marca ese número al arrancar.
# La señal va por TLS y la voz por SRTP: sin cifrar, la centralita no lo admite.
# pjsua se cierra si se queda sin teclado: se le deja uno que nunca escribe.
# CENTRALITA es la dirección de la centralita; sin ella, la de la demo local.
# Su clave es la de ese puesto: la misma cuenta que hace la centralita con el secreto.
clave=$(printf %s "${PUESTO:-m102}" | openssl dgst -sha256 -hmac "$VOICE_SECRET" -r | cut -c1-32)
sleep infinity | pjsua \
  --id "sip:${PUESTO:-m102}@${CENTRALITA:-172.28.6.10};transport=tls" \
  --registrar "sip:${CENTRALITA:-172.28.6.10}:5061;transport=tls" \
  --realm "*" --username "${PUESTO:-m102}" --password "$clave" \
  --null-audio --no-udp --no-vad \
  --use-tls --use-srtp 2 --srtp-secure 1 \
  --auto-answer 200 --play-file /tono.wav --auto-play \
  --reg-timeout 60 --log-level 3 --app-log-level 3 \
  ${LLAMAR:+"sip:${LLAMAR}@${CENTRALITA:-172.28.6.10}:5061;transport=tls"}
