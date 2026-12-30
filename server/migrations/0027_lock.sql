-- Pantalla bloqueada por inactividad: la sesión sigue para que suene el teléfono, pero no enseña datos.
ALTER TABLE sessions ADD COLUMN locked_at timestamptz;
