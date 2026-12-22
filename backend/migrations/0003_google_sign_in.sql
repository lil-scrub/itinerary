-- Google's permanent ID for the account. Emails can change, this doesn't.
ALTER TABLE users ADD COLUMN google_sub TEXT UNIQUE;
-- People who only use Google have no password.
ALTER TABLE users ALTER COLUMN password_hash DROP NOT NULL;
ALTER TABLE users ADD CONSTRAINT users_can_sign_in CHECK (password_hash IS NOT NULL OR google_sub IS NOT NULL);
