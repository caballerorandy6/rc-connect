-- Extensión del teléfono de cada persona en la centralita.
ALTER TABLE users ADD COLUMN extension text UNIQUE;

-- A qué sede pertenece cada número.
CREATE TABLE phone_lines (
    number text PRIMARY KEY,
    organization_id uuid NOT NULL,
    location_id uuid NOT NULL,
    FOREIGN KEY (organization_id, location_id) REFERENCES locations (organization_id, id) ON DELETE CASCADE
);

CREATE TABLE voice_calls (
    call_id uuid PRIMARY KEY REFERENCES calls (id) ON DELETE CASCADE,
    voice_id text NOT NULL UNIQUE,
    -- El número que se marcó al principio. No cambia al transferir.
    dialed text NOT NULL,
    -- Diferencia entre el reloj de la demo y el real.
    shift interval NOT NULL,
    has_voicemail boolean NOT NULL DEFAULT false
);

-- Una sola fila: hasta qué byte se han leído los eventos de la centralita.
CREATE TABLE voice_log (
    id boolean PRIMARY KEY DEFAULT true CHECK (id),
    position bigint NOT NULL
);
INSERT INTO voice_log (position) VALUES (0);
