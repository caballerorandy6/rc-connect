-- La clínica puede pedir que el aviso de un fax lleve el documento adjunto, como hacía su servicio
-- anterior. Apagado de fábrica: el documento sale de la aplicación hacia un buzón de correo.
ALTER TABLE locations ADD COLUMN fax_attach boolean NOT NULL DEFAULT false;
-- El fax que acompaña a un aviso. Si el fax se borra, el aviso ya no tiene qué llevar.
ALTER TABLE emails ADD COLUMN fax_id uuid REFERENCES faxes (id) ON DELETE SET NULL;
