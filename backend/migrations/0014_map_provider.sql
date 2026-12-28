-- Place IDs only mean something to the map service that issued them, so each records which one.
ALTER TABLE stops RENAME COLUMN google_place_id TO place_id;
ALTER TABLE stops ADD COLUMN place_provider TEXT;
UPDATE stops SET place_provider = 'google' WHERE place_id IS NOT NULL;
ALTER TABLE stops ADD CONSTRAINT stops_place_provider_check
    CHECK ((place_id IS NULL) = (place_provider IS NULL));
