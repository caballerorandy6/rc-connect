-- Cómo llama el proveedor a cada mensaje: con ello se sabe a cuál se refiere cuando avisa de
-- si se entregó, y se evita guardar dos veces uno recibido.
ALTER TABLE messages ADD COLUMN carrier_ref text;
CREATE UNIQUE INDEX messages_carrier_ref ON messages (carrier_ref) WHERE carrier_ref IS NOT NULL;
