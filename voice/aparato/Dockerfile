# Un teléfono SIP corriente, sin navegador, para probar lo que hará un aparato de mesa.
FROM alpine:3.24
RUN apk add --no-cache openssl pjsua sox \
    && sox -n -r 16000 -c 1 -b 16 /tono.wav synth 5 sine 1320 gain -12
COPY aparato.sh /usr/local/bin/
CMD ["sh", "/usr/local/bin/aparato.sh"]
