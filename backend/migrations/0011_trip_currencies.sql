-- The exchange rate to show on the trip, as ISO 4217 codes. NULL means it's turned off.
ALTER TABLE trips
    ADD COLUMN local_currency TEXT CHECK (local_currency ~ '^[A-Z]{3}$'),
    ADD COLUMN home_currency TEXT CHECK (home_currency ~ '^[A-Z]{3}$'),
    ADD CONSTRAINT trips_currency_pair CHECK (
        (local_currency IS NULL) = (home_currency IS NULL) AND local_currency <> home_currency
    );
