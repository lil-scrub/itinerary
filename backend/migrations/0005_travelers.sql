-- The people going on a trip. Not everyone has an account: user_id links the ones who do.
CREATE TABLE travelers (
    id      BIGSERIAL PRIMARY KEY,
    trip_id BIGINT NOT NULL REFERENCES trips (id) ON DELETE CASCADE,
    name    TEXT NOT NULL,
    user_id BIGINT REFERENCES users (id) ON DELETE SET NULL,
    UNIQUE (trip_id, user_id)
);
CREATE UNIQUE INDEX travelers_trip_name_idx ON travelers (trip_id, lower(name));

INSERT INTO travelers (trip_id, name, user_id)
SELECT m.trip_id, u.name, u.id FROM trip_members m JOIN users u ON u.id = m.user_id;

-- A flag rather than "no rows means everyone", so removing the only person on a stop
-- doesn't quietly turn it into a group stop.
ALTER TABLE stops ADD COLUMN for_everyone BOOLEAN NOT NULL DEFAULT TRUE;

CREATE TABLE stop_travelers (
    stop_id     BIGINT NOT NULL REFERENCES stops (id) ON DELETE CASCADE,
    traveler_id BIGINT NOT NULL REFERENCES travelers (id) ON DELETE CASCADE,
    PRIMARY KEY (stop_id, traveler_id)
);
CREATE INDEX stop_travelers_traveler_id_idx ON stop_travelers (traveler_id);
