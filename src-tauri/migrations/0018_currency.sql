ALTER TABLE payments ADD COLUMN currency TEXT;
ALTER TABLE payments ADD COLUMN foreign_units INTEGER;
ALTER TABLE payments ADD COLUMN rate_10000 INTEGER;
CREATE TABLE IF NOT EXISTS shift_foreign_counts (
    shift_id INTEGER NOT NULL REFERENCES shifts(id),
    currency TEXT NOT NULL,
    expected_units INTEGER NOT NULL CHECK(expected_units>0),
    counted_units INTEGER NOT NULL CHECK(counted_units>=0),
    PRIMARY KEY (shift_id,currency)
);
CREATE TRIGGER IF NOT EXISTS foreign_counts_no_update BEFORE UPDATE ON shift_foreign_counts
BEGIN SELECT RAISE(ABORT, 'Devisenbestände sind unveränderlich.'); END;
CREATE TRIGGER IF NOT EXISTS foreign_counts_no_delete BEFORE DELETE ON shift_foreign_counts
BEGIN SELECT RAISE(ABORT, 'Devisenbestände sind unveränderlich.'); END;
