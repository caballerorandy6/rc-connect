-- Si la misma persona vuelve a llamar sin que nadie conteste, la llamada se suma a su tarea abierta.
-- Así se le devuelve la llamada una vez, y cada llamada perdida sigue contando en los informes.
ALTER TABLE tasks
    ADD COLUMN part_of uuid REFERENCES tasks (call_id) ON DELETE CASCADE,
    DROP CONSTRAINT tasks_status_check,
    ADD CONSTRAINT tasks_status_check CHECK (status IN ('open', 'joined', 'booked', 'dismissed', 'answered')),
    ADD CHECK (status <> 'joined' OR part_of IS NOT NULL),
    ADD CHECK (status <> 'open' OR part_of IS NULL);
CREATE INDEX ON tasks (part_of) WHERE part_of IS NOT NULL;
