-- También quién consulta una lista entera y las contraseñas incorrectas.
ALTER TABLE access_log DROP CONSTRAINT access_log_kind_check;
ALTER TABLE access_log ADD CONSTRAINT access_log_kind_check
    CHECK (kind IN ('sign_in', 'rejected', 'list', 'view', 'cost', 'import'));
