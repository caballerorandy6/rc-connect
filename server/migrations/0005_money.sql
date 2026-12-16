-- El identificador del origen permite repetir una importación sin duplicar nada.
ALTER TABLE payments
    ALTER COLUMN id SET DEFAULT gen_random_uuid(),
    ADD COLUMN external_id text,
    ADD UNIQUE (organization_id, external_id),
    ADD UNIQUE (organization_id, location_id, id);

CREATE TABLE refunds (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id uuid NOT NULL,
    location_id uuid NOT NULL,
    payment_id uuid NOT NULL,
    amount_cents bigint NOT NULL CHECK (amount_cents > 0),
    refunded_at timestamptz NOT NULL,
    external_id text,
    FOREIGN KEY (organization_id, location_id, payment_id)
        REFERENCES payments (organization_id, location_id, id) ON DELETE CASCADE,
    UNIQUE (organization_id, external_id)
);
CREATE INDEX ON refunds (payment_id);

-- Cero es un gasto conocido. Si no hay fila, el gasto no se sabe.
CREATE TABLE campaign_spend (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id uuid NOT NULL,
    location_id uuid NOT NULL,
    campaign text NOT NULL CHECK (campaign <> ''),
    amount_cents bigint NOT NULL CHECK (amount_cents >= 0),
    spent_at timestamptz NOT NULL,
    external_id text,
    FOREIGN KEY (organization_id, location_id) REFERENCES locations (organization_id, id) ON DELETE CASCADE,
    UNIQUE (organization_id, external_id)
);

-- Cuota mensual de cada sede, hoy y con la propuesta. Vacío: no se sabe.
CREATE TABLE location_costs (
    location_id uuid PRIMARY KEY REFERENCES locations (id) ON DELETE CASCADE,
    current_cents bigint CHECK (current_cents >= 0),
    proposed_cents bigint CHECK (proposed_cents >= 0)
);
