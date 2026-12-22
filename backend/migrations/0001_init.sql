CREATE TABLE greetings (
    id         BIGSERIAL PRIMARY KEY,
    message    TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO greetings (message) VALUES ('Hello from Postgres, via Rust!');
