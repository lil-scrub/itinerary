-- Time changes each person hasn't dismissed yet. One row per person and stop, however many times
-- it moves: old_day and old_start_time stay at what they last knew.
CREATE TABLE stop_changes (
    user_id        BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    stop_id        BIGINT NOT NULL REFERENCES stops (id) ON DELETE CASCADE,
    -- New on every change, so dismissing one can't hide a later one.
    id             BIGSERIAL UNIQUE,
    old_day        DATE NOT NULL,
    old_start_time TIME,
    changed_by     BIGINT REFERENCES users (id) ON DELETE SET NULL,
    PRIMARY KEY (user_id, stop_id)
);
CREATE INDEX stop_changes_stop_id_idx ON stop_changes (stop_id);
