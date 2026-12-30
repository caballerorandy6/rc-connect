-- Fax de cada clínica. El documento se guarda cifrado, con la misma clave que los audios.
ALTER TABLE location_modules DROP CONSTRAINT location_modules_module_check;
ALTER TABLE location_modules ADD CONSTRAINT location_modules_module_check
    CHECK (module IN ('texting', 'fax'));

-- El número de fax de la clínica y a quién se avisa por correo cuando llega uno.
ALTER TABLE locations ADD COLUMN fax_number text UNIQUE;
ALTER TABLE locations ADD COLUMN fax_email text;

CREATE TABLE faxes (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL,
    location_id uuid NOT NULL,
    -- En la ficha de qué paciente se archivó. Lo decide una persona: quien envía un fax casi nunca es el paciente.
    contact_id uuid,
    incoming boolean NOT NULL,
    -- Quién lo envió desde la aplicación.
    sent_by uuid REFERENCES users (id),
    -- El número del otro lado.
    number text NOT NULL,
    -- Vacío: no se pudo contar.
    pages integer CHECK (pages > 0),
    status text NOT NULL CHECK (status IN ('received', 'sending', 'sent', 'failed')),
    is_read boolean NOT NULL DEFAULT false,
    at timestamptz NOT NULL,
    sealed bytea NOT NULL,
    CHECK (incoming = (sent_by IS NULL)),
    CHECK (incoming = (status = 'received')),
    FOREIGN KEY (organization_id, location_id) REFERENCES locations (organization_id, id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, location_id, contact_id)
        REFERENCES contacts (organization_id, location_id, id) ON DELETE SET NULL (contact_id)
);
CREATE INDEX ON faxes (location_id, at DESC);

-- Los correos de aviso. No llevan nada del paciente ni el documento: solo que hay algo que mirar.
CREATE TABLE emails (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations (id) ON DELETE CASCADE,
    recipient text NOT NULL,
    subject text NOT NULL,
    body text NOT NULL,
    at timestamptz NOT NULL,
    -- Vacío: todavía no ha salido.
    sent_at timestamptz
);

-- También quién abre un fax y quién lo archiva en una ficha.
ALTER TABLE access_log DROP CONSTRAINT access_log_kind_check;
ALTER TABLE access_log ADD CONSTRAINT access_log_kind_check
    CHECK (kind IN ('sign_in', 'rejected', 'list', 'view', 'cost', 'import', 'account', 'fax_open', 'fax_filed'));

-- Cada fax entra en el registro común sin tocar lo que ya había.
ALTER VIEW contact_events RENAME TO contact_events_before_fax;
CREATE VIEW contact_events AS
SELECT * FROM contact_events_before_fax
UNION ALL
SELECT 'fax-' || f.id, f.at, f.organization_id, f.location_id, f.contact_id, f.sent_by,
       jsonb_build_object('kind', 'fax', 'incoming', f.incoming, 'pages', f.pages, 'status', f.status)
FROM faxes f;
