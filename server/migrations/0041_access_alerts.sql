-- Los avisos a dirección por un acceso fuera de lo normal: muchas contraseñas incorrectas seguidas
-- en una cuenta, o una persona que abre muchas fichas o escucha muchos audios en poco tiempo.
-- Como mucho uno por persona, caso y día en cada empresa: la base de datos no deja anotar el segundo.
CREATE TABLE access_alerts (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations (id),
    user_id uuid NOT NULL REFERENCES users (id),
    kind text NOT NULL CHECK (kind IN ('passwords', 'records', 'recordings')),
    -- El día en la hora de la empresa.
    day date NOT NULL,
    at timestamptz NOT NULL,
    -- Las clínicas donde pasó. Vacío: la cuenta vale para toda la empresa.
    location_ids uuid[] NOT NULL DEFAULT '{}',
    UNIQUE (organization_id, user_id, kind, day)
);
CREATE TRIGGER access_alerts_immutable BEFORE UPDATE ON access_alerts
    FOR EACH ROW EXECUTE FUNCTION reject_event_update();

-- Cada aviso entra en el registro común, una línea por clínica, sin tocar lo que ya había.
ALTER VIEW contact_events RENAME TO contact_events_before_alerts;
CREATE VIEW contact_events AS
SELECT * FROM contact_events_before_alerts
UNION ALL
SELECT 'alert-' || a.id || COALESCE('-' || l.id, ''), a.at, a.organization_id, l.id, NULL::uuid, a.user_id,
       jsonb_build_object('kind', 'alert', 'alert', a.kind)
FROM access_alerts a LEFT JOIN LATERAL unnest(a.location_ids) AS l (id) ON true;
