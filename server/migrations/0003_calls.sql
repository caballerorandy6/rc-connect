CREATE TABLE calls (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL,
    location_id uuid NOT NULL,
    contact_id uuid,
    started_at timestamptz NOT NULL,
    -- Lo que sigue se recalcula con los eventos; no se edita a mano.
    ended_at timestamptz,
    outcome text NOT NULL DEFAULT 'in_progress',
    original_outcome text NOT NULL DEFAULT 'in_progress',
    legs smallint NOT NULL DEFAULT 0,
    FOREIGN KEY (organization_id, location_id) REFERENCES locations (organization_id, id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, location_id, contact_id)
        REFERENCES contacts (organization_id, location_id, id) ON DELETE CASCADE
);
CREATE INDEX ON calls (organization_id, location_id, started_at);

CREATE TABLE call_events (
    call_id uuid NOT NULL REFERENCES calls (id) ON DELETE CASCADE,
    key text NOT NULL,
    sequence integer NOT NULL,
    at timestamptz NOT NULL,
    detail jsonb NOT NULL,
    PRIMARY KEY (call_id, key)
);

-- Lo que ocurrió no se reescribe: una corrección es un evento más.
CREATE FUNCTION reject_event_update() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'los eventos de una llamada no se modifican';
END
$$;
CREATE TRIGGER call_events_immutable BEFORE UPDATE ON call_events
    FOR EACH ROW EXECUTE FUNCTION reject_event_update();
