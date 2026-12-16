CREATE TABLE organizations (
    id uuid PRIMARY KEY,
    name text NOT NULL UNIQUE CHECK (name <> ''),
    timezone text NOT NULL,
    default_locale text NOT NULL CHECK (default_locale IN ('es', 'en')),
    is_demo boolean NOT NULL DEFAULT false
);

CREATE TABLE locations (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations (id) ON DELETE CASCADE,
    name text NOT NULL CHECK (name <> ''),
    UNIQUE (organization_id, name)
);

-- Una sola fila: la hora que ve la demo. Solo cambia cuando alguien la mueve.
CREATE TABLE demo_clock (
    id boolean PRIMARY KEY DEFAULT true CHECK (id),
    now timestamptz NOT NULL
);
