-- Todo lo que pasa con cada paciente y en cada clínica, junto y con la misma forma.
-- Es una vista: cada parte de la aplicación guarda lo suyo en su tabla y aquí solo se reúne,
-- así que no hay nada que pueda quedar distinto en dos sitios.
-- Una parte nueva (fax, buzón…) añade su tramo con otra migración; la pantalla de Actividad
-- y el historial de la ficha lo enseñan sin más cambios en las consultas.
CREATE VIEW contact_events AS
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
-- Sin el texto: solo que hubo un mensaje.
SELECT 'message-' || m.id, m.at, m.organization_id, m.location_id, m.contact_id, m.sent_by,
       jsonb_build_object('kind', 'message')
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
