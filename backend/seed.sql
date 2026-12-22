-- Demo accounts and trips for local development: `mise run db:seed`.
-- Safe to rerun: it replaces the @demo.test accounts and the trips they own, nothing else.
-- They have no passwords. Use the account switcher at the bottom of the local site.

DELETE FROM trips t USING trip_members m, users u
WHERE m.trip_id = t.id AND m.role = 'owner' AND u.id = m.user_id AND u.email LIKE '%@demo.test';
DELETE FROM users WHERE email LIKE '%@demo.test';

INSERT INTO users (email, name, google_sub) VALUES
    ('sam@demo.test', 'Sam', 'demo-sam'),
    ('priya@demo.test', 'Priya', 'demo-priya'),
    ('theo@demo.test', 'Theo', 'demo-theo'),
    ('noor@demo.test', 'Noor', 'demo-noor'); -- has no trips, for checking the empty page

-- Sees rates in dollars. The others haven't set a country, so they get the trip's own home currency.
UPDATE users SET home_country = 'US' WHERE email = 'priya@demo.test';

-- The first name in `accounts` owns the trip. `others` are people without an account.
CREATE FUNCTION pg_temp.add_trip(
    trip_name TEXT, place TEXT, starts INT, days INT, accounts TEXT[], others TEXT[]
) RETURNS BIGINT LANGUAGE plpgsql AS $$
DECLARE trip BIGINT;
BEGIN
    INSERT INTO trips (name, destination, start_date, end_date)
    VALUES (trip_name, place, CURRENT_DATE + starts, CURRENT_DATE + starts + days - 1)
    RETURNING id INTO trip;
    INSERT INTO trip_members (trip_id, user_id, role)
    SELECT trip, u.id, CASE WHEN a.n = 1 THEN 'owner' ELSE 'member' END
    FROM unnest(accounts) WITH ORDINALITY a (name, n)
    JOIN users u ON u.email = lower(a.name) || '@demo.test';
    INSERT INTO travelers (trip_id, name, user_id)
    SELECT trip, a.name, u.id
    FROM unnest(accounts || others) WITH ORDINALITY a (name, n)
    LEFT JOIN users u ON u.email = lower(a.name) || '@demo.test' AND a.name = ANY (accounts)
    ORDER BY a.n;
    RETURN trip;
END $$;

-- `day` counts from 1. `who` is NULL for the whole group.
CREATE FUNCTION pg_temp.add_stop(
    trip BIGINT, day INT, at TIME, stop_title TEXT, who TEXT[], added_by TEXT,
    place TEXT DEFAULT '', note TEXT DEFAULT '', url TEXT DEFAULT '', minutes INT DEFAULT NULL
) RETURNS VOID LANGUAGE plpgsql AS $$
DECLARE stop BIGINT;
BEGIN
    INSERT INTO stops (trip_id, day, start_time, title, address, notes, link, created_by, for_everyone, duration_minutes)
    SELECT trip, t.start_date + day - 1, at, stop_title, place, note, url, u.id, who IS NULL, minutes
    FROM trips t, users u WHERE t.id = trip AND u.email = lower(added_by) || '@demo.test'
    RETURNING id INTO stop;
    INSERT INTO stop_travelers (stop_id, traveler_id)
    SELECT stop, id FROM travelers WHERE trip_id = trip AND name = ANY (who);
END $$;

DO $$
DECLARE t BIGINT;
BEGIN
    -- Happening now: today is day 2, when the group splits up and meets again for the show.
    t := pg_temp.add_trip('Lisbon with the family', 'Portugal', -1, 4,
        ARRAY['Sam', 'Priya', 'Theo'], ARRAY['Mum', 'Ben', 'Grandad']);
    -- http://localhost:5173/join/demo-lisbon
    UPDATE trips SET invite_token = 'demo-lisbon', local_currency = 'EUR', home_currency = 'GBP' WHERE id = t;
    PERFORM pg_temp.add_stop(t, 1, '15:00', 'Check in at the hotel', NULL, 'Sam', 'Rua Augusta, Lisboa');
    PERFORM pg_temp.add_stop(t, 1, '19:30', 'Dinner nearby', NULL, 'Priya', minutes => 90);
    PERFORM pg_temp.add_stop(t, 2, '09:30', 'Pastéis de Belém', NULL, 'Sam', 'Rua de Belém 84, Lisboa', 'Go early, the line gets long', 'https://pasteisdebelem.pt/');
    PERFORM pg_temp.add_stop(t, 2, '12:30', 'Lunch at Time Out Market', ARRAY['Sam', 'Priya'], 'Priya', 'Av. 24 de Julho 49, Lisboa', minutes => 75);
    PERFORM pg_temp.add_stop(t, 2, '14:00', 'Stroll along the river', ARRAY['Sam', 'Priya'], 'Priya', minutes => 90);
    PERFORM pg_temp.add_stop(t, 2, '13:00', 'National Tile Museum', ARRAY['Theo', 'Mum', 'Ben'], 'Theo', 'Rua da Madre de Deus 4, Lisboa', minutes => 120);
    PERFORM pg_temp.add_stop(t, 2, '13:00', 'Resting at the hotel', ARRAY['Grandad'], 'Sam');
    PERFORM pg_temp.add_stop(t, 2, '17:00', 'Fado show and dinner', NULL, 'Theo', 'Alfama, Lisboa', 'Booked under Theo', minutes => 180);
    PERFORM pg_temp.add_stop(t, 3, '10:00', 'Train to Sintra', ARRAY['Sam', 'Theo', 'Ben'], 'Theo', 'Rossio station, Lisboa', minutes => 40);
    PERFORM pg_temp.add_stop(t, 3, '11:00', 'Shopping in Chiado', ARRAY['Priya', 'Mum'], 'Priya');
    PERFORM pg_temp.add_stop(t, 3, '20:00', 'Sunset drinks', NULL, 'Sam', 'Miradouro da Senhora do Monte, Lisboa');
    PERFORM pg_temp.add_stop(t, 4, NULL, 'Pack and buy gifts', NULL, 'Sam');

    -- Coming up, owned by someone else, so Sam can't delete it.
    t := pg_temp.add_trip('Ski weekend', 'Chamonix, France', 45, 3, ARRAY['Priya', 'Sam'], ARRAY['Jo']);
    PERFORM pg_temp.add_stop(t, 1, '18:00', 'Pick up rental skis', NULL, 'Priya');
    PERFORM pg_temp.add_stop(t, 2, '09:00', 'Beginner lesson', ARRAY['Sam', 'Jo'], 'Priya', '', 'Meet at the ski school desk', minutes => 180);
    PERFORM pg_temp.add_stop(t, 2, '09:00', 'Off-piste with a guide', ARRAY['Priya'], 'Priya');
    PERFORM pg_temp.add_stop(t, 2, '19:00', 'Fondue', NULL, 'Sam');

    -- Only Theo can see this one.
    t := pg_temp.add_trip('Edinburgh solo', 'Scotland', 20, 2, ARRAY['Theo'], '{}');
    PERFORM pg_temp.add_stop(t, 1, '11:00', 'Climb Arthur''s Seat', NULL, 'Theo', 'Holyrood Park, Edinburgh');

    t := pg_temp.add_trip('Kyoto', 'Japan', -200, 5, ARRAY['Theo', 'Sam', 'Priya'], '{}');
    PERFORM pg_temp.add_stop(t, 1, '08:00', 'Fushimi Inari shrine', NULL, 'Theo', 'Fushimi Inari Taisha, Kyoto');
    PERFORM pg_temp.add_stop(t, 2, '10:00', 'Nishiki Market', NULL, 'Sam', 'Nishiki Market, Kyoto');
END $$;
