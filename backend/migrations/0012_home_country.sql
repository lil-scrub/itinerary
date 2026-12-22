-- ISO 3166 code, picked in account settings. Decides the currency this person sees rates in;
-- without one they get the trip's home_currency.
ALTER TABLE users ADD COLUMN home_country TEXT CHECK (home_country ~ '^[A-Z]{2}$');
