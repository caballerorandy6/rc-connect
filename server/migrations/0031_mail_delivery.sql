-- Para enviar los avisos de verdad: cuántas veces se ha intentado cada uno y cuándo se anotó,
-- con la hora real. Un aviso que lleva más de un día esperando ya no se envía.
ALTER TABLE emails
    ADD COLUMN attempts integer NOT NULL DEFAULT 0,
    ADD COLUMN tried_at timestamptz,
    ADD COLUMN queued_at timestamptz NOT NULL DEFAULT now();
