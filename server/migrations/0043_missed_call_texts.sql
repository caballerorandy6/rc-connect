-- El mensaje que sale solo cuando alguien llama y nadie le atiende. Encendido en todas las clínicas,
-- también en las que ya existen.
ALTER TABLE locations
    ADD COLUMN missed_call_text boolean NOT NULL DEFAULT true,
    -- Desde cuándo: las llamadas que terminaron antes no reciben nada. Cambia al volver a encenderlo.
    ADD COLUMN missed_call_text_since timestamptz NOT NULL DEFAULT now();

-- Sin persona ya no quiere decir siempre que lo escribió el paciente: también puede haber salido solo.
ALTER TABLE messages
    ADD COLUMN automatic boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT messages_automatic_nobody CHECK (NOT automatic OR sent_by IS NULL),
    DROP CONSTRAINT messages_status_side,
    ADD CONSTRAINT messages_status_side CHECK ((sent_by IS NULL AND NOT automatic) = (status = 'received'));
DROP INDEX messages_location_id_idx;
CREATE INDEX messages_unread ON messages (location_id) WHERE sent_by IS NULL AND NOT automatic AND NOT is_read;

-- Qué se decidió con cada llamada perdida. La clave impide que una misma llamada mande dos mensajes,
-- aunque sus eventos se repitan, haya dos procesos o la aplicación se reinicie.
CREATE TABLE missed_call_texts (
    call_id uuid PRIMARY KEY REFERENCES calls (id) ON DELETE CASCADE,
    -- Vacío: salió. Si no, por qué no.
    skipped text CHECK (skipped IN ('answered', 'late', 'off', 'no_sender', 'no_phone', 'opted_out', 'attended', 'recent')),
    decided_at timestamptz NOT NULL DEFAULT now()
);
-- Nada retroactivo: lo que ya había terminado se da por decidido.
INSERT INTO missed_call_texts (call_id, skipped) SELECT id, 'late' FROM calls WHERE ended_at IS NOT NULL;
CREATE INDEX calls_missed ON calls (ended_at)
    WHERE outcome IN ('missed', 'busy', 'failed', 'voicemail');

-- El registro común distingue el mensaje automático del que escribe el paciente. Es la vista de la
-- migración 0018, que las siguientes fueron ampliando por encima; solo cambia el tramo de los mensajes.
CREATE OR REPLACE VIEW contact_events_before_fax AS
SELECT 'call-' || k.id AS id, k.started_at AS at, k.organization_id, k.location_id, k.contact_id,
       NULL::uuid AS user_id,
       jsonb_build_object('kind', 'call', 'call_id', k.id, 'outcome', k.outcome,
           'seconds', floor(EXTRACT(EPOCH FROM k.ended_at - k.started_at))::int,
           'answered_by', ARRAY(
               SELECT u.name FROM call_answers a JOIN users u ON u.id = a.user_id
               WHERE a.call_id = k.id ORDER BY a.leg)) AS what
FROM calls k
UNION ALL
-- Las que hace el equipo desde la aplicación, ya terminadas.
SELECT 'outbound-' || o.id, o.started_at, o.organization_id, o.location_id, o.contact_id, o.user_id,
       jsonb_build_object('kind', 'outbound', 'seconds',
           CASE WHEN o.answered_at IS NOT NULL
                THEN EXTRACT(EPOCH FROM o.ended_at - o.answered_at)::int END)
FROM outbound_calls o WHERE o.ended_at IS NOT NULL
UNION ALL
SELECT 'task-' || e.id, e.at, k.organization_id, k.location_id, k.contact_id, e.user_id,
       jsonb_build_object('kind', 'task', 'change', e.detail - 'note')
FROM task_events e JOIN calls k ON k.id = e.call_id WHERE e.user_id IS NOT NULL
UNION ALL
SELECT 'correction-' || e.call_id || e.key, e.at, k.organization_id, k.location_id, k.contact_id,
       (e.detail ->> 'by')::uuid,
       jsonb_build_object('kind', 'correction', 'call_id', k.id,
           'outcome', e.detail -> 'outcome', 'reason', e.detail -> 'reason')
FROM call_events e JOIN calls k ON k.id = e.call_id WHERE e.detail ->> 'kind' = 'corrected'
UNION ALL
-- Sin el texto: solo que hubo un mensaje, y si salió solo.
SELECT 'message-' || m.id, m.at, m.organization_id, m.location_id, m.contact_id, m.sent_by,
       jsonb_build_object('kind', 'message', 'automatic', m.automatic)
FROM messages m
UNION ALL
SELECT 'listen-' || a.id, a.at, a.organization_id, a.location_id, a.contact_id, a.user_id,
       jsonb_build_object('kind', 'listen', 'voicemail', a.voicemail, 'allowed', a.allowed)
FROM recording_access a
UNION ALL
SELECT 'settings-' || s.id, s.at, s.organization_id, s.location_id, NULL, s.user_id,
       jsonb_build_object('kind', 'settings', 'changed', s.changed)
FROM settings_changes s
UNION ALL
SELECT 'access-' || a.id, a.at, a.organization_id, a.location_id, a.contact_id, a.user_id,
       a.detail || jsonb_build_object('kind', a.kind)
FROM access_log a;
