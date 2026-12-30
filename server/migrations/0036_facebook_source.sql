-- Algunas clínicas ponen un número propio en Facebook: un origen más.
ALTER TABLE tracking_numbers DROP CONSTRAINT tracking_numbers_source_check,
    ADD CONSTRAINT tracking_numbers_source_check
        CHECK (source IN ('google_ads', 'google_profile', 'website', 'location_extension', 'facebook'));
ALTER TABLE web_visits DROP CONSTRAINT web_visits_source_check,
    ADD CONSTRAINT web_visits_source_check
        CHECK (source IN ('google_ads', 'google_profile', 'website', 'location_extension', 'facebook'));
ALTER TABLE call_sources DROP CONSTRAINT call_sources_source_check,
    ADD CONSTRAINT call_sources_source_check
        CHECK (source IN ('google_ads', 'google_profile', 'website', 'location_extension', 'facebook'));
