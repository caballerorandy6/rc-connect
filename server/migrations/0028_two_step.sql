-- Verificación en dos pasos: un código del móvil además de la contraseña. Cada persona decide si la usa.
ALTER TABLE users
    ADD COLUMN totp_secret bytea,
    -- Mientras la activa: no vale para entrar hasta que demuestra que su móvil da el código.
    ADD COLUMN totp_pending bytea,
    -- El último código aceptado: el mismo no vale dos veces.
    ADD COLUMN totp_last_step bigint;
