-- Lo que se hace con cada cita entra en el registro común sin tocar lo que ya había.
ALTER VIEW contact_events RENAME TO contact_events_before_appointments;
CREATE VIEW contact_events AS
SELECT * FROM contact_events_before_appointments
UNION ALL
SELECT 'appointment-' || e.id, e.at, a.organization_id, a.location_id, a.contact_id, e.user_id,
       jsonb_build_object('kind', 'appointment', 'change', e.detail)
FROM appointment_events e JOIN appointments a ON a.id = e.appointment_id;
