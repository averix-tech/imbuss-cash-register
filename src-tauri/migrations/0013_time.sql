CREATE TABLE IF NOT EXISTS time_entries (
    id INTEGER PRIMARY KEY,
    request_id TEXT UNIQUE NOT NULL,
    employee_id TEXT NOT NULL REFERENCES employees(id),
    employee_name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('in','out','break_start','break_end')),
    at TEXT NOT NULL,
    recorded_at TEXT NOT NULL,
    recorded_by_id TEXT NOT NULL REFERENCES employees(id),
    note TEXT NOT NULL,
    replaces_id INTEGER UNIQUE REFERENCES time_entries(id)
);
CREATE INDEX IF NOT EXISTS time_by_employee ON time_entries(employee_id,at);
CREATE TRIGGER IF NOT EXISTS time_entries_no_update BEFORE UPDATE ON time_entries
BEGIN SELECT RAISE(ABORT, 'Zeitbuchungen sind unveränderlich.'); END;
CREATE TRIGGER IF NOT EXISTS time_entries_no_delete BEFORE DELETE ON time_entries
BEGIN SELECT RAISE(ABORT, 'Zeitbuchungen sind unveränderlich.'); END;
