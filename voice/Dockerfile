FROM alpine:3.24
RUN apk add --no-cache asterisk asterisk-opus asterisk-sounds-en asterisk-srtp \
    && mkdir -p /var/run/asterisk /var/spool/asterisk/mensajes \
    && chown asterisk:asterisk /var/run/asterisk /var/spool/asterisk/mensajes
COPY asterisk/ /etc/asterisk/
COPY sonidos/*.wav16 /usr/share/asterisk/sounds/en/
COPY arrancar.sh /usr/local/bin/
CMD ["sh", "/usr/local/bin/arrancar.sh"]
