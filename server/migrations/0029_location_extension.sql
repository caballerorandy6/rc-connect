-- El número que Google enseña junto al anuncio, con la dirección de la clínica: un origen más.
ALTER TABLE tracking_numbers DROP CONSTRAINT tracking_numbers_source_check,
    ADD CONSTRAINT tracking_numbers_source_check
        CHECK (source IN ('google_ads', 'google_profile', 'website', 'location_extension'));
ALTER TABLE web_visits DROP CONSTRAINT web_visits_source_check,
    ADD CONSTRAINT web_visits_source_check
        CHECK (source IN ('google_ads', 'google_profile', 'website', 'location_extension'));
ALTER TABLE call_sources DROP CONSTRAINT call_sources_source_check,
    ADD CONSTRAINT call_sources_source_check
        CHECK (source IN ('google_ads', 'google_profile', 'website', 'location_extension'));
