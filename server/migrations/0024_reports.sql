-- Etiquetas de una llamada: si pidió cita y si quedó agendada.
CREATE TABLE call_tags (
    call_id uuid NOT NULL REFERENCES calls (id) ON DELETE CASCADE,
    tag text NOT NULL CHECK (tag IN ('appointment_requested', 'appointment_booked')),
    -- Sin persona: la puso la aplicación al guardarse una cita en la bandeja.
    user_id uuid REFERENCES users (id),
    at timestamptz NOT NULL,
    PRIMARY KEY (call_id, tag)
);

-- A quién se envía el informe de la semana.
ALTER TABLE locations ADD COLUMN report_email text;

-- Qué semanas tienen ya su informe: no se envía dos veces.
CREATE TABLE weekly_reports (
    location_id uuid NOT NULL REFERENCES locations (id) ON DELETE CASCADE,
    -- El lunes de esa semana, en la hora de la clínica.
    week_start date NOT NULL,
    sent_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (location_id, week_start)
);
