-- Google's ID for the stop's place, from an imported link. Google's terms let us keep the ID but
-- not the address it leads to, so that's fetched each time it's shown and never stored.
ALTER TABLE stops ADD COLUMN google_place_id TEXT;
