-- Quién contestó cada tramo de una llamada.
CREATE TABLE call_answers (
    call_id uuid NOT NULL REFERENCES calls (id) ON DELETE CASCADE,
    leg smallint NOT NULL,
    user_id uuid NOT NULL REFERENCES users (id),
    PRIMARY KEY (call_id, leg)
);

-- Quién cambió los ajustes de una clínica, con lo que había antes y lo que quedó.
CREATE TABLE settings_changes (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    organization_id uuid NOT NULL,
    location_id uuid NOT NULL,
    user_id uuid NOT NULL REFERENCES users (id),
    at timestamptz NOT NULL DEFAULT now(),
    before jsonb NOT NULL,
    after jsonb NOT NULL,
    -- Qué cambió, ya resumido: «record_on», «hours»…
    changed jsonb NOT NULL,
    -- Sin borrado en cascada, como el registro de escuchas.
    FOREIGN KEY (organization_id, location_id) REFERENCES locations (organization_id, id)
);
CREATE INDEX ON settings_changes (location_id, id);
CREATE TRIGGER settings_changes_immutable BEFORE UPDATE ON settings_changes
    FOR EACH ROW EXECUTE FUNCTION reject_event_update();
