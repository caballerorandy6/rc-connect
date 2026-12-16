-- El teléfono de quien llama, aunque no sea un contacto. Vacío si lo oculta.
ALTER TABLE voice_calls ADD COLUMN caller text;

-- Escuchar un mensaje de voz se anota igual que escuchar una grabación.
ALTER TABLE recording_access
    ALTER COLUMN recording_id DROP NOT NULL,
    ADD COLUMN call_id uuid REFERENCES calls (id) ON DELETE CASCADE,
    ADD CONSTRAINT recording_access_one_audio CHECK (num_nonnulls(recording_id, call_id) = 1);
