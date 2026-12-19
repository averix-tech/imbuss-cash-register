-- Phase 3 Nachbesserung: Generationszähler der Verkaufsdatei.
-- Jede dauerhafte Änderung an Verkäufen, Stornos, Erstattungen,
-- Parkbestellungen und Sortiment erhöht den Zähler in derselben
-- Transaktion. Das Zahlungsjournal (checkout.sqlite3) führt den zuletzt
-- bestätigten Stand. Eine ältere oder neuere Verkaufsdatei aus einer
-- Sicherung passt dadurch nicht mehr zum Journal und wird gesperrt.
-- Wird zusammen mit dem Anheben von user_version in einer Transaktion
-- ausgeführt.

CREATE TABLE IF NOT EXISTS ledger_generation (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    generation INTEGER NOT NULL CHECK (generation >= 0)
);

INSERT OR IGNORE INTO ledger_generation (slot, generation) VALUES (1, 0);
