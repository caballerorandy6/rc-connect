-- Números por origen: cada uno dice de dónde viene quien llama.
CREATE TABLE tracking_numbers (
    number text PRIMARY KEY,
    organization_id uuid NOT NULL,
    location_id uuid NOT NULL,
    -- 'website': los que se reparten entre los visitantes de la web.
    source text NOT NULL CHECK (source IN ('google_ads', 'google_profile', 'website')),
    -- El nombre con el que sale en Resultados.
    campaign text NOT NULL CHECK (campaign <> ''),
    FOREIGN KEY (organization_id, location_id) REFERENCES locations (organization_id, id) ON DELETE CASCADE
);
CREATE INDEX ON tracking_numbers (location_id, source);

-- La clave pública que lleva el código de la web de cada clínica. No es un secreto.
ALTER TABLE locations ADD COLUMN site_key text UNIQUE;

-- Qué número vio cada visitante de la web. Sin nada que lo identifique: ni dirección ni navegador.
CREATE TABLE web_visits (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    number text NOT NULL REFERENCES tracking_numbers (number) ON DELETE CASCADE,
    source text NOT NULL CHECK (source IN ('google_ads', 'google_profile', 'website')),
    -- La campaña del anuncio (utm_campaign), si venía.
    ad_campaign text,
    -- El clic de Google Ads, para poder avisarle de la llamada.
    gclid text,
    at timestamptz NOT NULL
);
CREATE INDEX ON web_visits (number, at);

-- Por qué número entró cada llamada.
CREATE TABLE call_sources (
    call_id uuid PRIMARY KEY REFERENCES calls (id) ON DELETE CASCADE,
    number text NOT NULL,
    source text NOT NULL CHECK (source IN ('google_ads', 'google_profile', 'website')),
    campaign text NOT NULL,
    ad_campaign text,
    gclid text
);
CREATE INDEX ON call_sources (number);

-- Lo que hay que contarle a Google Ads. Se guarda antes de enviarlo: si falla, no se pierde.
CREATE TABLE ad_conversions (
    call_id uuid PRIMARY KEY REFERENCES calls (id) ON DELETE CASCADE,
    -- Sin clic conocido, Google la reconoce por quién llamó y cuándo.
    gclid text,
    caller text,
    at timestamptz NOT NULL,
    status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'sent', 'failed')),
    reported_at timestamptz
);
CREATE INDEX ON ad_conversions (status) WHERE status = 'pending';
