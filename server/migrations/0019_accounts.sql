-- Quien recibe una contraseña temporal tiene que poner la suya antes de ver nada.
ALTER TABLE users ADD COLUMN must_change_password boolean NOT NULL DEFAULT false;

-- También quién crea una cuenta, cambia permisos o contraseñas.
ALTER TABLE access_log DROP CONSTRAINT access_log_kind_check;
ALTER TABLE access_log ADD CONSTRAINT access_log_kind_check
    CHECK (kind IN ('sign_in', 'rejected', 'list', 'view', 'cost', 'import', 'account'));
