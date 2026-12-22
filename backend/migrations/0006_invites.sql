-- One link per trip. NULL means there's no working link. Kept readable so the owner can copy it again.
ALTER TABLE trips ADD COLUMN invite_token TEXT UNIQUE;
