-- La agenda: una por clínica. Con quién se atiende va anotado en cada cita, no en agendas aparte.
ALTER TABLE location_modules DROP CONSTRAINT location_modules_module_check;
ALTER TABLE location_modules ADD CONSTRAINT location_modules_module_check
    CHECK (module IN ('texting', 'fax', 'appointments'));

CREATE TABLE appointments (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL,
    location_id uuid NOT NULL,
    contact_id uuid NOT NULL,
    -- La llamada de la que salió. Vacío: se agendó sin llamada.
    call_id uuid REFERENCES calls (id) ON DELETE SET NULL,
    starts_at timestamptz NOT NULL,
    minutes integer NOT NULL CHECK (minutes BETWEEN 5 AND 480 AND minutes % 5 = 0),
    -- Con quién: el médico o la persona que la atiende. Vacío: no se dijo.
    provider text NOT NULL DEFAULT '' CHECK (char_length(provider) <= 80),
    reason text NOT NULL DEFAULT '' CHECK (char_length(reason) <= 200),
    status text NOT NULL DEFAULT 'booked' CHECK (status IN ('booked', 'attended', 'missed', 'cancelled')),
    -- Sin persona: la trajo la aplicación de una cita guardada antes de que hubiera agenda.
    booked_by uuid REFERENCES users (id),
    booked_at timestamptz NOT NULL,
    FOREIGN KEY (organization_id, location_id) REFERENCES locations (organization_id, id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, location_id, contact_id)
        REFERENCES contacts (organization_id, location_id, id) ON DELETE CASCADE
);
CREATE INDEX ON appointments (location_id, starts_at);
CREATE INDEX ON appointments (contact_id, starts_at);
CREATE INDEX ON appointments (call_id) WHERE call_id IS NOT NULL;

-- Qué se hizo con cada cita y quién: agendarla, moverla, marcar si vino. No se cambia.
CREATE TABLE appointment_events (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    appointment_id uuid NOT NULL REFERENCES appointments (id) ON DELETE CASCADE,
    at timestamptz NOT NULL,
    user_id uuid REFERENCES users (id),
    detail jsonb NOT NULL
);
CREATE INDEX ON appointment_events (appointment_id, id);
CREATE TRIGGER appointment_events_immutable BEFORE UPDATE ON appointment_events
    FOR EACH ROW EXECUTE FUNCTION reject_event_update();

-- Las citas que la bandeja ya guardó pasan a la agenda, si se sabe de quién eran.
INSERT INTO appointments (id, organization_id, location_id, contact_id, call_id, starts_at, minutes, booked_at)
SELECT gen_random_uuid(), k.organization_id, k.location_id, k.contact_id, k.id, t.appointment_at, 30, t.closed_at
FROM tasks t JOIN calls k ON k.id = t.call_id
WHERE t.status = 'booked' AND k.contact_id IS NOT NULL;
