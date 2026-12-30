-- La referencia que el proveedor da a cada fax: con ella se pregunta cómo acabó un envío
-- y se evita guardar dos veces uno recibido.
ALTER TABLE faxes ADD COLUMN carrier_ref text;
CREATE UNIQUE INDEX faxes_carrier_ref ON faxes (incoming, carrier_ref) WHERE carrier_ref IS NOT NULL;
