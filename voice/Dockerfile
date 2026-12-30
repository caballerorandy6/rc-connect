FROM alpine:3.24
RUN apk add --no-cache asterisk asterisk-opus asterisk-sounds-en asterisk-srtp ca-certificates openssl \
    && mkdir -p /var/run/asterisk /var/spool/asterisk/mensajes /var/spool/asterisk/grabaciones /var/spool/asterisk/horarios /var/spool/asterisk/avisos \
    && chown asterisk:asterisk /var/run/asterisk /var/spool/asterisk/mensajes /var/spool/asterisk/grabaciones \
    && chown 10001 /var/spool/asterisk/horarios
COPY asterisk/ /etc/asterisk/
COPY sonidos/ /usr/share/asterisk/sounds/rc/
COPY arrancar.sh estado.sh voz.sh /usr/local/bin/
CMD ["sh", "/usr/local/bin/arrancar.sh"]
