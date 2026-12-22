-- Billable Google Maps requests per day (UTC), so a deploy or restart doesn't reset the limit.
CREATE TABLE google_usage (
    day      DATE PRIMARY KEY,
    requests INT NOT NULL
);
