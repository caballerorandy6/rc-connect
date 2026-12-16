"""Genera el aviso del buzón de cada número, en español y en inglés, con la voz Kokoro.

No hace falta instalar nada. Desde esta carpeta, con kokoro-v1.0.onnx y voices-v1.0.bin descargados de
https://github.com/thewh1teagle/kokoro-onnx/releases/tag/model-files-v1.1 (no se guardan en el repositorio):

docker run --rm -v "$PWD:/w" -w /w python:3.12-slim sh -c \
  "apt-get update -q && apt-get install -qy ffmpeg && pip install -q kokoro-onnx==0.6.1 soundfile && python generar.py"
"""

import subprocess

import numpy as np
import soundfile as sf
from kokoro_onnx import Kokoro

CLINICS = {"8001": "Clínica Jacaranda", "8002": "Clínica Cedro"}
# No se pide el motivo: el buzón no debe guardar datos médicos.
SPANISH = (
    "Gracias por llamar a {}. En este momento no podemos atenderle. "
    "Deje su nombre y su teléfono después de la señal, y le devolveremos la llamada."
)
ENGLISH = (
    "Thank you for calling. We can't take your call right now. "
    "Please leave your name and number after the tone, and we'll call you back."
)

kokoro = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
english, rate = kokoro.create(ENGLISH, voice="af_heart", speed=1.05, lang="en-us")
for number, clinic in CLINICS.items():
    spanish, rate = kokoro.create(SPANISH.format(clinic), voice="ef_dora", speed=1.0, lang="es-419")
    pause = np.zeros(rate // 2, dtype=spanish.dtype)
    sf.write("original.wav", np.concatenate([spanish, pause, english]), rate)
    # 16 kHz: más nítido que el teléfono normal cuando la llamada lo permite.
    subprocess.run(
        ["ffmpeg", "-loglevel", "error", "-y", "-i", "original.wav",
         "-af", "silenceremove=start_periods=1:start_threshold=-45dB,loudnorm=I=-18:TP=-2",
         "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le", "-f", "wav", f"aviso-{number}.wav16"],
        check=True,
    )
