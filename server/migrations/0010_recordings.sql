-- Grabar es una decisión de cada clínica. Quien llama oye antes un aviso.
ALTER TABLE locations ADD COLUMN record_calls boolean NOT NULL DEFAULT false;
ALTER TABLE voice_calls ADD COLUMN has_recording boolean NOT NULL DEFAULT false;

-- Hasta ahora, lo único que se escuchaba de una llamada era su mensaje de voz.
ALTER TABLE recording_access ADD COLUMN voicemail boolean NOT NULL DEFAULT false;
UPDATE recording_access SET voicemail = call_id IS NOT NULL;
ALTER TABLE recording_access ADD CHECK (NOT voicemail OR call_id IS NOT NULL);
