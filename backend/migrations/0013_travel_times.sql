-- Whether this person also sees public transport times between stops.
ALTER TABLE users ADD COLUMN show_transit BOOLEAN NOT NULL DEFAULT false;
-- Billable Routes requests, counted apart from Places because each has its own free allowance.
ALTER TABLE google_usage ADD COLUMN routes INT NOT NULL DEFAULT 0;
