-- Die Zahlungsspalte wird auch bei einzeln übernommenen Altzahlungen in store.rs ergänzt.
CREATE TABLE IF NOT EXISTS pending_movement (
    slot INTEGER PRIMARY KEY CHECK(slot=1),
    request_id TEXT NOT NULL,
    payload TEXT NOT NULL
);
ALTER TABLE journal_entries ADD COLUMN tip_cents INTEGER NOT NULL DEFAULT 0
    CHECK (tip_cents = 0 OR (kind = 'sale' AND tip_cents > 0) OR (kind = 'reversal' AND tip_cents < 0));
