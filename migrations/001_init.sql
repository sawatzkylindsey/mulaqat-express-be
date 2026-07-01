-- Core business logic tables: routes and tickets.

CREATE TABLE route (
    id BIGSERIAL PRIMARY KEY,
    source TEXT NOT NULL,
    departure_time TIMESTAMPTZ NOT NULL,
    info JSONB NOT NULL,
    lock_version INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX idx_route_source ON route (source);

CREATE TABLE ticket (
    ticket_number INTEGER PRIMARY KEY,
    rfid TEXT NOT NULL,
    route_id BIGINT NOT NULL REFERENCES route (id),
    checked_in BOOLEAN NOT NULL DEFAULT FALSE
);

CREATE INDEX idx_ticket_route ON ticket (route_id);
CREATE UNIQUE INDEX idx_ticket_rfid ON ticket (rfid);

-- Access control. One shared login per source (jamatkhana location). Passwords are
-- plaintext by design: they gate against unintended internet access, and there is no
-- PII anywhere in this system.
CREATE TABLE login (
    source TEXT PRIMARY KEY,
    password TEXT NOT NULL
);
