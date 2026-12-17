-- Horario de cada clínica, en su hora local. Un día sin fila está cerrado; sin ninguna fila, siempre suena.
CREATE TABLE opening_hours (
    location_id uuid NOT NULL REFERENCES locations (id) ON DELETE CASCADE,
    -- De lunes (1) a domingo (7).
    weekday smallint NOT NULL CHECK (weekday BETWEEN 1 AND 7),
    opens time NOT NULL,
    closes time NOT NULL,
    PRIMARY KEY (location_id, weekday),
    CHECK (opens < closes)
);

CREATE TABLE closed_days (
    location_id uuid NOT NULL REFERENCES locations (id) ON DELETE CASCADE,
    day date NOT NULL,
    PRIMARY KEY (location_id, day)
);

ALTER TABLE locations ADD COLUMN phone_menu boolean NOT NULL DEFAULT false;

ALTER TABLE calls
    ADD COLUMN after_hours boolean NOT NULL DEFAULT false,
    -- Lo que eligió en el menú.
    ADD COLUMN topic text CHECK (topic IN ('appointments', 'billing'));
