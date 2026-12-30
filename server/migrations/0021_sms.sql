-- Mensajes de texto de verdad: cada clínica escribe desde su propio número, y solo cuando
-- las operadoras han aprobado su registro (10DLC). Recibir no depende de eso.
ALTER TABLE locations ADD COLUMN sms_number text UNIQUE;
ALTER TABLE locations ADD COLUMN sms_registration text NOT NULL DEFAULT 'none'
    CHECK (sms_registration IN ('none', 'pending', 'approved', 'rejected'));
-- Las que ya usaban los mensajes siguen pudiendo escribir.
UPDATE locations l SET sms_registration = 'approved'
WHERE EXISTS (SELECT 1 FROM location_modules x WHERE x.location_id = l.id AND x.module = 'texting');

-- Qué fue de cada mensaje que sale: entregado al proveedor, entregado al teléfono o rechazado.
ALTER TABLE messages ADD COLUMN status text NOT NULL DEFAULT 'delivered'
    CHECK (status IN ('received', 'sending', 'delivered', 'failed'));
UPDATE messages SET status = 'received' WHERE sent_by IS NULL;
ALTER TABLE messages ADD CONSTRAINT messages_status_side CHECK ((sent_by IS NULL) = (status = 'received'));
