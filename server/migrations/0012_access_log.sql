-- Quién escuchó cada audio se conserva aunque se borre la llamada, la grabación o el contacto.
ALTER TABLE recording_access
    ADD COLUMN organization_id uuid,
    ADD COLUMN location_id uuid,
    ADD COLUMN contact_id uuid;
UPDATE recording_access a SET organization_id = r.organization_id, location_id = r.location_id, contact_id = r.contact_id
    FROM recordings r WHERE r.id = a.recording_id;
UPDATE recording_access a SET organization_id = k.organization_id, location_id = k.location_id, contact_id = k.contact_id
    FROM calls k WHERE k.id = a.call_id;
-- Sin borrado en cascada: una sede con registro no se puede borrar sin decidir antes qué se hace con él.
ALTER TABLE recording_access
    ALTER COLUMN organization_id SET NOT NULL,
    ALTER COLUMN location_id SET NOT NULL,
    DROP CONSTRAINT recording_access_recording_id_fkey,
    DROP CONSTRAINT recording_access_call_id_fkey,
    ADD FOREIGN KEY (organization_id, location_id) REFERENCES locations (organization_id, id);
