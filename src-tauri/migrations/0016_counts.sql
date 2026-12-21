CREATE TABLE IF NOT EXISTS shift_cash_counts (
    shift_id INTEGER NOT NULL REFERENCES shifts(id),
    phase TEXT NOT NULL CHECK(phase IN ('open','close')),
    denomination_cents INTEGER NOT NULL CHECK(denomination_cents IN
        (50000,20000,10000,5000,2000,1000,500,200,100,50,20,10,5,2,1)),
    quantity INTEGER NOT NULL CHECK(quantity>=0),
    PRIMARY KEY (shift_id,phase,denomination_cents)
);
CREATE TRIGGER IF NOT EXISTS counts_no_update BEFORE UPDATE ON shift_cash_counts
BEGIN SELECT RAISE(ABORT, 'Zähllisten sind unveränderlich.'); END;
CREATE TRIGGER IF NOT EXISTS counts_no_delete BEFORE DELETE ON shift_cash_counts
BEGIN SELECT RAISE(ABORT, 'Zähllisten sind unveränderlich.'); END;
