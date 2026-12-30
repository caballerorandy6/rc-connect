#!/bin/sh
# Avisa a la aplicación de que las llamadas que hubiera se cortaron y arranca la centralita.
eventos=/var/log/asterisk/cel-custom/eventos.csv
# La aplicación cifra y borra lo que deja aquí la centralita. Nadie más entra en estas carpetas.
for carpeta in /var/log/asterisk/cel-custom /var/spool/asterisk/mensajes /var/spool/asterisk/grabaciones; do
  chown asterisk:10001 "$carpeta"
  chmod 2770 "$carpeta"
done
mkdir -p /var/log/asterisk/seguridad
chown -R asterisk:asterisk /var/log/asterisk/seguridad
# La línea anterior pudo quedar a medias.
printf '\n%s.000000|{"extra":"restarted"}\n' "$(date +%s)" >> "$eventos"
chown asterisk:asterisk "$eventos"
# El certificado con el que se cifra la conexión de los teléfonos de mesa. Si no hay uno puesto, se crea
# uno firmado por la propia centralita: vale para cifrar, no para demostrar quién es.
llaves=/etc/asterisk/keys
mkdir -p "$llaves"
[ -s "$llaves/centralita.crt" ] || openssl req -x509 -newkey rsa:2048 -nodes -days 825 -subj "/CN=centralita" \
  -keyout "$llaves/centralita.key" -out "$llaves/centralita.crt" 2>/dev/null
chown -R root:asterisk "$llaves"
chmod 750 "$llaves"
chmod 640 "$llaves"/centralita.*

# Con dirección pública (EXTERNAL_IP), los aparatos de fuera necesitan saber a dónde mandar la voz.
externo=/etc/asterisk/externo.conf
: > "$externo"
[ -z "$EXTERNAL_IP" ] || printf '[transport-tls](+)\nexternal_media_address=%s\nexternal_signaling_address=%s\nlocal_net=172.28.6.0/24\n' "$EXTERNAL_IP" "$EXTERNAL_IP" > "$externo"

# La línea de fuera. Sin los tres datos de la operadora no hay línea: las llamadas no salen del servidor.
# La señal va cifrada y se comprueba que al otro lado está la operadora; la voz también va cifrada.
linea=/etc/asterisk/linea.conf
: > "$linea"
chown root:asterisk "$linea"
chmod 640 "$linea"
if [ -n "$LINEA_SERVIDOR" ] && [ -n "$LINEA_USUARIO" ] && [ -n "$LINEA_CLAVE" ]; then
  case "$LINEA_SERVIDOR$LINEA_USUARIO$LINEA_CLAVE$LINEA_ORIGENES" in
    *[!A-Za-z0-9._,/~+=@!-]*) echo "Los datos de la línea llevan algún signo que este archivo no admite." >&2; exit 1 ;;
  esac
  cat > "$linea" <<FIN
[transport-linea]
type=transport
protocol=tls
bind=0.0.0.0:5062
; Si la operadora abre una conexión nueva para entregar una llamada, hay que contestarle con certificado.
cert_file=/etc/asterisk/keys/centralita.crt
priv_key_file=/etc/asterisk/keys/centralita.key
method=tlsv1_2
verify_server=yes
ca_list_file=${LINEA_CA:-/etc/ssl/certs/ca-certificates.crt}
${EXTERNAL_IP:+external_media_address=$EXTERNAL_IP}
${EXTERNAL_IP:+external_signaling_address=$EXTERNAL_IP}
${EXTERNAL_IP:+local_net=172.28.6.0/24}

[linea-registro]
type=registration
transport=transport-linea
outbound_auth=linea
server_uri=sip:$LINEA_SERVIDOR:5061\\;transport=tls
client_uri=sip:$LINEA_USUARIO@$LINEA_SERVIDOR
contact_user=linea
retry_interval=60
expiration=600
; Lo que llegue por este registro es de la operadora.
line=yes
endpoint=linea

[linea]
type=auth
auth_type=userpass
username=$LINEA_USUARIO
password=$LINEA_CLAVE

[linea]
type=aor
contact=sip:$LINEA_SERVIDOR:5061\\;transport=tls
qualify_frequency=60

[linea]
type=endpoint
transport=transport-linea
context=desde-linea
outbound_auth=linea
aors=linea
from_domain=$LINEA_SERVIDOR
direct_media=no
disallow=all
allow=g722,ulaw
media_encryption=sdes
rtp_symmetric=yes
force_rport=yes
rewrite_contact=yes
rtp_timeout=60
rtp_timeout_hold=300
FIN
  # Las direcciones desde las que llama la operadora, si las publica: «192.0.2.10,192.0.2.11».
  [ -z "$LINEA_ORIGENES" ] || printf '\n[linea-origen]\ntype=identify\nendpoint=linea\nmatch=%s\n' "$LINEA_ORIGENES" >> "$linea"
fi

# La clave de cada puesto sale del secreto que comparte con la aplicación, que hace la misma cuenta.
# Sin secreto no arranca: es mejor que no haya teléfono a que cualquiera pueda entrar.
[ "${#VOICE_SECRET}" -ge 16 ] || { echo "Falta VOICE_SECRET, de al menos 16 caracteres." >&2; exit 1; }
claves=/etc/asterisk/claves.conf
: > "$claves"
chown root:asterisk "$claves"
chmod 640 "$claves"
puestos=/etc/asterisk/puestos.conf
: > "$puestos"
clave() {
  secreta=$(printf %s "$1" | openssl dgst -sha256 -hmac "$VOICE_SECRET" -r | cut -c1-32)
  printf '[%s]\ntype=auth\nauth_type=userpass\nusername=%s\npassword=%s\n\n' "$1" "$1" "$secreta" >> "$claves"
}
clave paciente
# Del 101 al 199: empiezan por uno para no chocar con el 911 ni con los demás números de tres cifras.
puesto=101
while [ "$puesto" -le 199 ]; do
  clave "$puesto"
  clave "m$puesto"
  printf '[%s](puesto)\nauth=%s\naors=%s\ncallerid=<%s>\n[%s](registro)\n\n[m%s](mesa)\nauth=m%s\naors=m%s\ncallerid=<%s>\n[m%s](aparato)\n\n' \
    "$puesto" "$puesto" "$puesto" "$puesto" "$puesto" "$puesto" "$puesto" "$puesto" "$puesto" "$puesto" >> "$puestos"
  puesto=$((puesto + 1))
done
exec asterisk -f -U asterisk
