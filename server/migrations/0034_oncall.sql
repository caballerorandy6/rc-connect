-- El teléfono de guardia de la clínica: con la clínica cerrada, la llamada suena primero ahí.
-- Es un número de fuera, así que solo suena cuando el servidor tiene línea.
ALTER TABLE locations
    ADD COLUMN oncall_number text CHECK (oncall_number ~ '^\+1[2-9][0-9]{9}$');
