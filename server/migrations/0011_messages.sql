-- Mensajes de texto con cada contacto. En la demo no salen de la base de datos.
ALTER TABLE contacts ADD COLUMN no_texts boolean NOT NULL DEFAULT false;

CREATE TABLE messages (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    organization_id uuid NOT NULL,
    location_id uuid NOT NULL,
    contact_id uuid NOT NULL,
    -- Sin persona: lo escribió el paciente.
    sent_by uuid REFERENCES users (id),
    body text NOT NULL CHECK (char_length(body) BETWEEN 1 AND 480),
    at timestamptz NOT NULL,
    -- Solo cuenta en los que llegan.
    is_read boolean NOT NULL DEFAULT false,
    FOREIGN KEY (organization_id, location_id, contact_id)
        REFERENCES contacts (organization_id, location_id, id) ON DELETE CASCADE
);
CREATE INDEX ON messages (contact_id, id);
CREATE INDEX ON messages (location_id) WHERE sent_by IS NULL AND NOT is_read;
