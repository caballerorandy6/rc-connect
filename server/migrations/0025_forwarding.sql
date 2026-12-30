-- Desvíos: en qué otra clínica de la red suena una llamada antes de ir al buzón.
ALTER TABLE locations
    ADD COLUMN forward_unanswered_to uuid,
    ADD COLUMN forward_closed_to uuid,
    ADD CONSTRAINT locations_forward_unanswered FOREIGN KEY (organization_id, forward_unanswered_to)
        REFERENCES locations (organization_id, id) ON DELETE SET NULL (forward_unanswered_to),
    ADD CONSTRAINT locations_forward_closed FOREIGN KEY (organization_id, forward_closed_to)
        REFERENCES locations (organization_id, id) ON DELETE SET NULL (forward_closed_to),
    -- Una clínica no se desvía a sí misma.
    ADD CONSTRAINT locations_forward_elsewhere
        CHECK (forward_unanswered_to IS DISTINCT FROM id AND forward_closed_to IS DISTINCT FROM id);
