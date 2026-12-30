-- Llamadas que hace el equipo a un número de fuera. Van aparte: no cuentan como llamadas recibidas.
CREATE TABLE outbound_calls (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    -- Identificador de la llamada en la centralita.
    voice_id text NOT NULL UNIQUE,
    organization_id uuid NOT NULL,
    location_id uuid NOT NULL,
    -- Vacío si el teléfono no es de un contacto, o es de más de uno.
    contact_id uuid,
    -- Quién marcó. Vacío si la extensión no es de nadie de la empresa.
    user_id uuid REFERENCES users (id),
    phone text NOT NULL,
    -- Diferencia entre el reloj de la demo y el real.
    shift interval NOT NULL,
    started_at timestamptz NOT NULL,
    answered_at timestamptz,
    ended_at timestamptz,
    FOREIGN KEY (organization_id, location_id) REFERENCES locations (organization_id, id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, location_id, contact_id)
        REFERENCES contacts (organization_id, location_id, id) ON DELETE CASCADE
);
CREATE INDEX ON outbound_calls (location_id, started_at);
