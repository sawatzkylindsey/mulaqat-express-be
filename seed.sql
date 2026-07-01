-- Sample data for local testing.
-- Run AFTER starting the server once (the server applies migrations on startup):
--     psql "$DATABASE_URL" -f seed.sql

-- One shared login per source. Password is plaintext by design (see README).
INSERT INTO login (source, password) VALUES
    ('headquarters', 'buspass123')
ON CONFLICT (source) DO NOTHING;

-- A roomy morning route and a tiny evening route (handy for provoking a 409).
INSERT INTO route (source, departure_time, info, lock_version) VALUES
    ('headquarters', '2026-07-02T09:00:00Z',
     '{"seats": 50, "window_start": "2026-07-02T09:00:00Z", "window_end": "2026-07-02T09:30:00Z"}', 0),
    ('headquarters', '2026-07-02T17:00:00Z',
     '{"seats": 2,  "window_start": "2026-07-02T17:00:00Z", "window_end": "2026-07-02T17:30:00Z"}', 0);
