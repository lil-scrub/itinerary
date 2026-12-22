CREATE TABLE trips (
    id          BIGSERIAL PRIMARY KEY,
    name        TEXT NOT NULL,
    destination TEXT NOT NULL DEFAULT '',
    start_date  DATE NOT NULL,
    end_date    DATE NOT NULL CHECK (end_date >= start_date),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Who can open a trip. Everyone here can edit it; only the owner can delete it.
CREATE TABLE trip_members (
    trip_id   BIGINT NOT NULL REFERENCES trips (id) ON DELETE CASCADE,
    user_id   BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role      TEXT NOT NULL CHECK (role IN ('owner', 'member')),
    joined_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (trip_id, user_id)
);
CREATE INDEX trip_members_user_id_idx ON trip_members (user_id);

CREATE TABLE stops (
    id         BIGSERIAL PRIMARY KEY,
    trip_id    BIGINT NOT NULL REFERENCES trips (id) ON DELETE CASCADE,
    day        DATE NOT NULL,
    -- Local time at the destination. NULL means any time that day.
    start_time TIME,
    title      TEXT NOT NULL,
    address    TEXT NOT NULL DEFAULT '',
    notes      TEXT NOT NULL DEFAULT '',
    link       TEXT NOT NULL DEFAULT '',
    created_by BIGINT REFERENCES users (id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Goes up on every edit, so two people can't silently overwrite each other.
    version    INT NOT NULL DEFAULT 1
);
CREATE INDEX stops_trip_day_idx ON stops (trip_id, day, start_time);
