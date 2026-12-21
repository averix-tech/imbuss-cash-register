CREATE TABLE IF NOT EXISTS drawer_openings (
    id INTEGER PRIMARY KEY,
    request_id TEXT UNIQUE NOT NULL,
    created_at TEXT NOT NULL,
    shift_id INTEGER REFERENCES shifts(id),
    sale_id INTEGER UNIQUE REFERENCES sales(id),
    employee_id TEXT REFERENCES employees(id),
    employee_name TEXT,
    reason TEXT NOT NULL CHECK(reason IN ('sale','manual')),
    outcome TEXT CHECK(outcome IN ('sent','unclear','failed')),
    CHECK ((reason='sale')=(sale_id IS NOT NULL))
);
CREATE INDEX IF NOT EXISTS drawer_shift ON drawer_openings(shift_id);
CREATE TRIGGER IF NOT EXISTS drawer_no_delete BEFORE DELETE ON drawer_openings
BEGIN SELECT RAISE(ABORT, 'Ladenöffnungen sind unveränderlich.'); END;
-- Nur die einmalige Rückmeldung ist zulässig. NULL bedeutet unterbrochen oder noch ausständig.
CREATE TRIGGER IF NOT EXISTS drawer_no_update BEFORE UPDATE ON drawer_openings
WHEN OLD.outcome IS NOT NULL OR NEW.outcome IS NULL
 OR NEW.id IS NOT OLD.id OR NEW.request_id IS NOT OLD.request_id
 OR NEW.created_at IS NOT OLD.created_at OR NEW.shift_id IS NOT OLD.shift_id
 OR NEW.sale_id IS NOT OLD.sale_id OR NEW.employee_id IS NOT OLD.employee_id
 OR NEW.employee_name IS NOT OLD.employee_name OR NEW.reason IS NOT OLD.reason
BEGIN SELECT RAISE(ABORT, 'Ladenöffnungen sind unveränderlich.'); END;
