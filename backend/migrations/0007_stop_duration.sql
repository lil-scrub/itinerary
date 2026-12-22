ALTER TABLE stops ADD COLUMN duration_minutes INT CHECK (duration_minutes BETWEEN 1 AND 1440);
