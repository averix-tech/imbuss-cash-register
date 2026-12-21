CREATE TABLE employees (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    role TEXT NOT NULL CHECK(role IN ('leitung','mitarbeiter')),
    pin_hash TEXT,
    active INTEGER NOT NULL CHECK(active IN (0,1)),
    created_at TEXT NOT NULL
);
CREATE TRIGGER employees_no_delete BEFORE DELETE ON employees
BEGIN SELECT RAISE(ABORT, 'Mitarbeiter können nur deaktiviert werden.'); END;

CREATE TABLE employee_requests (request_id TEXT PRIMARY KEY, digest TEXT NOT NULL);
CREATE TRIGGER employee_requests_no_update BEFORE UPDATE ON employee_requests
BEGIN SELECT RAISE(ABORT, 'Die Anfrage ist unveränderlich.'); END;
CREATE TRIGGER employee_requests_no_delete BEFORE DELETE ON employee_requests
BEGIN SELECT RAISE(ABORT, 'Die Anfrage ist unveränderlich.'); END;

ALTER TABLE sales ADD COLUMN employee_id TEXT REFERENCES employees(id);
ALTER TABLE sales ADD COLUMN employee_name TEXT;
ALTER TABLE cash_movements ADD COLUMN employee_id TEXT REFERENCES employees(id);
ALTER TABLE cash_movements ADD COLUMN employee_name TEXT;
ALTER TABLE shifts ADD COLUMN opened_by_id TEXT REFERENCES employees(id);
ALTER TABLE shifts ADD COLUMN opened_by_name TEXT;
ALTER TABLE shifts ADD COLUMN closed_by_id TEXT REFERENCES employees(id);
ALTER TABLE shifts ADD COLUMN closed_by_name TEXT;
