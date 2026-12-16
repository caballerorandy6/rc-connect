-- Una tarea por llamada: la clave lo garantiza.
CREATE TABLE tasks (
    call_id uuid PRIMARY KEY REFERENCES calls (id) ON DELETE CASCADE,
    kind text NOT NULL CHECK (kind IN ('callback', 'review')),
    status text NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'booked', 'dismissed', 'answered')),
    opened_at timestamptz NOT NULL,
    due_at timestamptz NOT NULL,
    assignee_id uuid REFERENCES users (id),
    -- Intentar no es hablar: se guardan por separado.
    first_attempt_at timestamptz,
    contacted_at timestamptz,
    appointment_at timestamptz,
    closed_at timestamptz,
    CHECK ((status = 'open') = (closed_at IS NULL)),
    CHECK ((status = 'booked') = (appointment_at IS NOT NULL))
);
CREATE INDEX ON tasks (opened_at) WHERE status = 'open';

CREATE TABLE task_events (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    call_id uuid NOT NULL REFERENCES tasks (call_id) ON DELETE CASCADE,
    at timestamptz NOT NULL,
    -- Sin persona: lo hizo el sistema.
    user_id uuid REFERENCES users (id),
    detail jsonb NOT NULL
);
CREATE INDEX ON task_events (call_id, id);
CREATE TRIGGER task_events_immutable BEFORE UPDATE ON task_events
    FOR EACH ROW EXECUTE FUNCTION reject_event_update();
