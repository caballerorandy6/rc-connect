"""Genera los avisos de cada clínica, en español y en inglés, con la voz Kokoro.

Sin argumentos hace los de la demo y los generales, que no dicen ningún nombre y valen para la
clínica que todavía no tiene los suyos. Para una clínica real, su número principal y su nombre:

  python generar.py +17135550123 "Clínica Olmo"

deja la carpeta «+17135550123», que en el servidor se copia a /var/lib/rc-connect/avisos.

No hace falta instalar nada. Desde esta carpeta, con kokoro-v1.0.onnx y voices-v1.0.bin descargados de
https://github.com/thewh1teagle/kokoro-onnx/releases/tag/model-files-v1.1 (no se guardan en el repositorio):

docker run --rm -v "$PWD:/w" -w /w python:3.12-slim sh -c \
  "apt-get update -q && apt-get install -qy ffmpeg && pip install -q kokoro-onnx==0.6.1 soundfile && python generar.py"
"""

import subprocess
import sys
from itertools import product
from pathlib import Path

import numpy as np
import soundfile as sf
from kokoro_onnx import Kokoro

CLINICS = {"8001": "Clínica Jacaranda", "8002": "Clínica Cedro", "general": ""}
if len(sys.argv) == 3:
    CLINICS = {sys.argv[1]: sys.argv[2]}
elif len(sys.argv) != 1:
    sys.exit('Uso: python generar.py [número principal "Nombre de la clínica"]')
# No se pide el motivo: el buzón no debe guardar datos médicos.
MESSAGES = {
    "aviso": (
        "Gracias por llamar{}. En este momento no podemos atenderle. "
        "Deje su nombre y su teléfono después de la señal, y le devolveremos la llamada.",
        "Thank you for calling. We can't take your call right now. "
        "Please leave your name and number after the tone, and we'll call you back.",
    ),
    "cerrada": (
        "Gracias por llamar{}. Ahora estamos cerrados. "
        "Si es una emergencia, cuelgue y llame al nueve, uno, uno. "
        "Si no, deje su nombre y su teléfono después de la señal, y le llamaremos cuando abramos.",
        "Thank you for calling. We are closed right now. "
        "If this is an emergency, hang up and dial nine one one. "
        "Otherwise, leave your name and number after the tone, and we'll call you when we open.",
    ),
    "grabacion": (
        "Esta llamada puede quedar grabada.",
        "This call may be recorded.",
    ),
    "menu": (
        "Gracias por llamar{}. Para citas, marque uno. Para facturación, marque dos. O espere en la línea.",
        "For appointments, press one. For billing, press two. Or stay on the line.",
    ),
}

kokoro = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
for (number, clinic), (kind, (in_spanish, in_english)) in product(CLINICS.items(), MESSAGES.items()):
    target = Path(number) / f"{kind}.wav16"
    if target.exists():
        continue  # Para repetir uno, se borra antes.
    target.parent.mkdir(exist_ok=True)
    english, rate = kokoro.create(in_english, voice="af_heart", speed=1.05, lang="en-us")
    spanish, rate = kokoro.create(in_spanish.format(f" a {clinic}" if clinic else ""), voice="ef_dora", speed=1.0, lang="es-419")
    pause = np.zeros(rate // 2, dtype=spanish.dtype)
    sf.write("original.wav", np.concatenate([spanish, pause, english]), rate)
    # 16 kHz: más nítido que el teléfono normal cuando la llamada lo permite.
    subprocess.run(
        ["ffmpeg", "-loglevel", "error", "-y", "-i", "original.wav",
         "-af", "silenceremove=start_periods=1:start_threshold=-45dB,loudnorm=I=-18:TP=-2",
         "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le", "-f", "wav", str(target)],
        check=True,
    )
