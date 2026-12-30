-- Qué partes de la aplicación usa cada clínica. Una fila: está encendida.
CREATE TABLE location_modules (
    location_id uuid NOT NULL REFERENCES locations (id) ON DELETE CASCADE,
    module text NOT NULL CHECK (module IN ('texting')),
    PRIMARY KEY (location_id, module)
);
-- Las clínicas que ya existían siguen como estaban.
INSERT INTO location_modules (location_id, module) SELECT id, 'texting' FROM locations;
