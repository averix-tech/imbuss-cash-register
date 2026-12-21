CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS settings_requests (
    request_id TEXT PRIMARY KEY,
    payload TEXT NOT NULL
);
CREATE TRIGGER IF NOT EXISTS settings_requests_no_update BEFORE UPDATE ON settings_requests
BEGIN SELECT RAISE(ABORT, 'Gespeicherte Einstellungen sind unveränderlich.'); END;
CREATE TRIGGER IF NOT EXISTS settings_requests_no_delete BEFORE DELETE ON settings_requests
BEGIN SELECT RAISE(ABORT, 'Gespeicherte Einstellungen sind unveränderlich.'); END;
