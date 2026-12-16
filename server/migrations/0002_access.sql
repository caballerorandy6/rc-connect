CREATE TABLE users (
    id uuid PRIMARY KEY,
    name text NOT NULL CHECK (name <> ''),
    email text NOT NULL UNIQUE CHECK (email = lower(email)),
    password_hash text NOT NULL,
    -- Configuración técnica. No da acceso a contactos, pagos ni grabaciones.
    is_platform_admin boolean NOT NULL DEFAULT false,
    is_demo boolean NOT NULL DEFAULT false
);

-- Permite que el resto de tablas exija que la sede sea de la misma empresa.
ALTER TABLE locations ADD UNIQUE (organization_id, id);

CREATE TABLE memberships (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    organization_id uuid NOT NULL REFERENCES organizations (id) ON DELETE CASCADE,
    -- Sin sede: vale para toda la empresa.
    location_id uuid,
    role text NOT NULL CHECK (role IN ('owner', 'supervisor', 'reception', 'marketing')),
    can_hear_recordings boolean NOT NULL DEFAULT false,
    FOREIGN KEY (organization_id, location_id) REFERENCES locations (organization_id, id) ON DELETE CASCADE,
    UNIQUE NULLS NOT DISTINCT (user_id, organization_id, location_id),
    CHECK (role <> 'owner' OR location_id IS NULL),
    CHECK (role NOT IN ('supervisor', 'reception') OR location_id IS NOT NULL),
    CHECK (role <> 'marketing' OR NOT can_hear_recordings)
);

-- Solo se guarda la huella del identificador: leer la tabla no permite entrar.
CREATE TABLE sessions (
    token_hash bytea PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    expires_at timestamptz NOT NULL
);

CREATE TABLE login_attempts (
    email text NOT NULL,
    at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX ON login_attempts (email, at);

CREATE TABLE contacts (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL,
    location_id uuid NOT NULL,
    name text NOT NULL,
    phone text NOT NULL,
    notes text NOT NULL DEFAULT '',
    -- Sin campaña: origen desconocido.
    campaign text,
    FOREIGN KEY (organization_id, location_id) REFERENCES locations (organization_id, id) ON DELETE CASCADE,
    UNIQUE (organization_id, location_id, id)
);

CREATE TABLE payments (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL,
    location_id uuid NOT NULL,
    contact_id uuid NOT NULL,
    amount_cents bigint NOT NULL CHECK (amount_cents > 0),
    currency text NOT NULL DEFAULT 'USD' CHECK (currency = 'USD'),
    paid_at timestamptz NOT NULL,
    FOREIGN KEY (organization_id, location_id, contact_id)
        REFERENCES contacts (organization_id, location_id, id) ON DELETE CASCADE
);

CREATE TABLE recordings (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL,
    location_id uuid NOT NULL,
    contact_id uuid NOT NULL UNIQUE,
    FOREIGN KEY (organization_id, location_id, contact_id)
        REFERENCES contacts (organization_id, location_id, id) ON DELETE CASCADE
);

-- Quién escuchó, o intentó escuchar, cada grabación.
CREATE TABLE recording_access (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    recording_id uuid NOT NULL REFERENCES recordings (id) ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users (id),
    allowed boolean NOT NULL,
    at timestamptz NOT NULL DEFAULT now()
);
