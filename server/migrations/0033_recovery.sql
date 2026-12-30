-- Quien olvida su contraseña pide una temporal por correo. Vale media hora y no borra la de siempre:
-- así nadie deja a otro sin entrar por pedirla en su nombre.
ALTER TABLE users
    ADD COLUMN recovery_hash text,
    ADD COLUMN recovery_expires_at timestamptz,
    ADD COLUMN recovery_asked_at timestamptz;
