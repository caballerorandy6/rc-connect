-- Cuántos años guarda cada empresa sus llamadas y sus mensajes de texto. Vacío: no se borran.
-- Nace vacío en todas, también en las que ya existen: esta migración no borra nada.
ALTER TABLE organizations
    ADD COLUMN keep_calls_years smallint CHECK (keep_calls_years IN (1, 2, 3, 5, 7)),
    ADD COLUMN keep_texts_years smallint CHECK (keep_texts_years IN (1, 2, 3, 5, 7)),
    -- El último día que se repasó, en la hora de la empresa: se repasa una vez al día.
    ADD COLUMN purged_on date;

-- Diferencia entre el reloj de la demo y el real, como en las llamadas: el plazo cuenta con la hora de verdad.
ALTER TABLE messages ADD COLUMN shift interval NOT NULL DEFAULT '0';
CREATE INDEX ON messages (organization_id, at);

-- Al borrar llamadas antiguas, en la ficha queda solo el día de la primera. Sin él, quien ya había
-- llamado contaría en el informe como alguien que llama por primera vez.
ALTER TABLE contacts ADD COLUMN first_called_on date;

-- La cita se conserva y sigue contando como salida de una llamada, aunque la llamada ya no esté.
ALTER TABLE appointments ADD COLUMN call_deleted boolean NOT NULL DEFAULT false;

-- Las cifras de una semana, guardadas antes de borrar nada de ella. Solo totales y nombres del equipo.
CREATE TABLE weekly_figures (
    location_id uuid NOT NULL REFERENCES locations (id) ON DELETE CASCADE,
    week_start date NOT NULL,
    figures jsonb NOT NULL,
    saved_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (location_id, week_start)
);
CREATE TRIGGER weekly_figures_immutable BEFORE UPDATE ON weekly_figures
    FOR EACH ROW EXECUTE FUNCTION reject_event_update();

-- Cuánto se borró en cada tanda. Se anota a la vez que se borra, sin nada de quién era.
CREATE TABLE purges (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations (id),
    -- El día en la hora de la empresa.
    day date NOT NULL,
    at timestamptz NOT NULL,
    calls bigint NOT NULL CHECK (calls >= 0),
    texts bigint NOT NULL CHECK (texts >= 0)
);
CREATE INDEX ON purges (organization_id, day);
CREATE TRIGGER purges_immutable BEFORE UPDATE ON purges
    FOR EACH ROW EXECUTE FUNCTION reject_event_update();

-- También quién cambia esos plazos.
ALTER TABLE access_log DROP CONSTRAINT access_log_kind_check;
ALTER TABLE access_log ADD CONSTRAINT access_log_kind_check
    CHECK (kind IN ('sign_in', 'rejected', 'list', 'view', 'cost', 'import', 'account', 'fax_open', 'fax_filed',
                    'call_tag', 'retention'));

-- Lo borrado entra en el registro común, una línea por día, sin tocar lo que ya había.
ALTER VIEW contact_events RENAME TO contact_events_before_retention;
CREATE VIEW contact_events AS
SELECT * FROM contact_events_before_retention
UNION ALL
SELECT 'purge-' || p.organization_id || '-' || p.day, max(p.at), p.organization_id, NULL::uuid, NULL::uuid, NULL::uuid,
       jsonb_build_object('kind', 'purge', 'calls', sum(p.calls)::bigint, 'texts', sum(p.texts)::bigint)
FROM purges p GROUP BY p.organization_id, p.day;
