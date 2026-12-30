-- Cada llamada al 911 hecha desde un puesto: de qué clínica y desde qué extensión.
-- Sirve para avisar una sola vez a la dirección aunque la centralita lo repita.
CREATE TABLE emergency_calls (
    voice_id text PRIMARY KEY,
    organization_id uuid NOT NULL,
    location_id uuid NOT NULL,
    extension text NOT NULL,
    at timestamptz NOT NULL,
    FOREIGN KEY (organization_id, location_id) REFERENCES locations (organization_id, id) ON DELETE CASCADE
);
