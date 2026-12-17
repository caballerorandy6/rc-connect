-- Quién entra, quién abre la ficha de un paciente y quién cambia cuotas o importa movimientos.
CREATE TABLE access_log (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations (id),
    -- Vacío: vale para toda la empresa.
    location_id uuid,
    -- Sin referencia: el registro se conserva aunque se borre el contacto.
    contact_id uuid,
    user_id uuid NOT NULL REFERENCES users (id),
    at timestamptz NOT NULL,
    kind text NOT NULL CHECK (kind IN ('sign_in', 'view', 'cost', 'import')),
    detail jsonb NOT NULL DEFAULT '{}',
    FOREIGN KEY (organization_id, location_id) REFERENCES locations (organization_id, id)
);
CREATE INDEX ON access_log (user_id, contact_id, at);
CREATE TRIGGER access_log_immutable BEFORE UPDATE ON access_log
    FOR EACH ROW EXECUTE FUNCTION reject_event_update();
