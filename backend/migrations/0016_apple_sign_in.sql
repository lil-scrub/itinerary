-- Apple's permanent ID for the account, from Sign in with Apple in the iOS app.
ALTER TABLE users ADD COLUMN apple_sub TEXT UNIQUE;
ALTER TABLE users DROP CONSTRAINT users_can_sign_in;
ALTER TABLE users ADD CONSTRAINT users_can_sign_in
    CHECK (password_hash IS NOT NULL OR google_sub IS NOT NULL OR apple_sub IS NOT NULL);
