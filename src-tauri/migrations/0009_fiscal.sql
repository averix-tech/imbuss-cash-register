-- Ein Kassenstand pro Datenbankpaar. Die Fiskalnummer ist unabhängig von sales.id.
CREATE TABLE IF NOT EXISTS fiscal_state (
    slot INTEGER PRIMARY KEY CHECK(slot=1),
    config TEXT NOT NULL
);
INSERT OR IGNORE INTO fiscal_state VALUES (1,'{}');
CREATE TABLE IF NOT EXISTS fiscal_receipts (
    number INTEGER PRIMARY KEY CHECK(number>0),
    request_id TEXT NOT NULL UNIQUE,
    sale_id INTEGER UNIQUE REFERENCES sales(id),
    kind TEXT NOT NULL,
    period TEXT,
    receipt TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS fiscal_period ON fiscal_receipts(period);
CREATE TABLE IF NOT EXISTS fiscal_events (
    id INTEGER PRIMARY KEY,
    recorded_at TEXT NOT NULL,
    event TEXT NOT NULL
);
CREATE TRIGGER IF NOT EXISTS fiscal_no_update BEFORE UPDATE ON fiscal_receipts
BEGIN SELECT RAISE(ABORT,'Festgeschriebener Fiskalbeleg'); END;
CREATE TRIGGER IF NOT EXISTS fiscal_no_delete BEFORE DELETE ON fiscal_receipts
BEGIN SELECT RAISE(ABORT,'Festgeschriebener Fiskalbeleg'); END;
CREATE TRIGGER IF NOT EXISTS fiscal_events_no_update BEFORE UPDATE ON fiscal_events
BEGIN SELECT RAISE(ABORT,'Festgeschriebenes RKSV-Ereignis'); END;
CREATE TRIGGER IF NOT EXISTS fiscal_events_no_delete BEFORE DELETE ON fiscal_events
BEGIN SELECT RAISE(ABORT,'Festgeschriebenes RKSV-Ereignis'); END;
