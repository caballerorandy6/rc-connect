# Una operadora de mentira para probar la línea de fuera sin contratar ninguna: admite el registro
# de la centralita, contesta lo que esta marca y le manda llamadas a sus números.
FROM alpine:3.24
RUN apk add --no-cache asterisk asterisk-srtp openssl
# Lo demás de la configuración es lo de la centralita; cambian las cuentas y las rutas.
COPY asterisk/ /etc/asterisk/
COPY operadora/pjsip.conf operadora/extensions.conf /etc/asterisk/
COPY operadora/operadora.sh /usr/local/bin/
CMD ["sh", "/usr/local/bin/operadora.sh"]
