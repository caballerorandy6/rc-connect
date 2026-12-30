-- También quién pone o quita una etiqueta de cita en una llamada.
ALTER TABLE access_log DROP CONSTRAINT access_log_kind_check;
ALTER TABLE access_log ADD CONSTRAINT access_log_kind_check
    CHECK (kind IN ('sign_in', 'rejected', 'list', 'view', 'cost', 'import', 'account', 'fax_open', 'fax_filed', 'call_tag'));
