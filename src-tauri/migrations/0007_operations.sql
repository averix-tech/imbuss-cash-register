-- Phase 4: Schichten, Kassenbewegungen und dauerhaftes Buchungsjournal.
-- Wird zusammen mit dem Anheben von user_version in einer Transaktion
-- ausgeführt und ist wiederholbar (IF NOT EXISTS, INSERT OR IGNORE):
-- jeder Altverkauf, jedes Altstorno und jede bereits bestätigte
-- Kartenerstattung wird genau einmal übernommen.
--
-- Betragskonvention je Journalzeile (ganzzahlige Cent, vorzeichenbehaftet):
--   amount_cents  Betrag des Vorgangs (Verkauf +, Storno −, Einlage +,
--                 Entnahme −, Kartenerstattung − als reine Bestätigung,
--                 Anfangs-/Istbestand als Saldo)
--   cash_cents    tatsächliche Bargeldbewegung in der Lade (nie gegebenes
--                 Bargeld, nur gespeicherte Baranteile)
-- Umsatz entsteht ausschließlich aus 'sale' und 'reversal'.

CREATE TABLE IF NOT EXISTS shifts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    open_request_id TEXT NOT NULL UNIQUE,
    opened_at TEXT NOT NULL,
    opening_cents INTEGER NOT NULL CHECK (opening_cents >= 0),
    -- 1 solange offen, sonst NULL: höchstens eine offene Schicht.
    open_slot INTEGER UNIQUE CHECK (open_slot = 1),
    close_request_id TEXT UNIQUE,
    closed_at TEXT,
    counted_cents INTEGER CHECK (counted_cents >= 0),
    expected_cents INTEGER,
    difference_cents INTEGER,
    close_note TEXT NOT NULL DEFAULT '',
    CHECK (
        (open_slot = 1 AND close_request_id IS NULL AND closed_at IS NULL
            AND counted_cents IS NULL AND expected_cents IS NULL AND difference_cents IS NULL)
        OR
        (open_slot IS NULL AND close_request_id IS NOT NULL AND closed_at IS NOT NULL
            AND counted_cents IS NOT NULL AND expected_cents IS NOT NULL
            AND difference_cents = counted_cents - expected_cents)
    )
);

CREATE TABLE IF NOT EXISTS cash_movements (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    request_id TEXT NOT NULL UNIQUE,
    shift_id INTEGER NOT NULL REFERENCES shifts(id),
    created_at TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('deposit', 'withdrawal')),
    amount_cents INTEGER NOT NULL CHECK (amount_cents > 0),
    reason TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS journal_entries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN
        ('sale', 'reversal', 'card_refund', 'shift_open', 'deposit', 'withdrawal', 'shift_close')),
    shift_id INTEGER REFERENCES shifts(id),
    sale_id INTEGER REFERENCES sales(id),
    movement_id INTEGER REFERENCES cash_movements(id),
    amount_cents INTEGER NOT NULL,
    cash_cents INTEGER NOT NULL,
    legacy INTEGER NOT NULL DEFAULT 0 CHECK (legacy IN (0, 1)),
    CHECK (
        (kind = 'sale' AND sale_id IS NOT NULL AND movement_id IS NULL AND amount_cents >= 0)
        OR (kind = 'reversal' AND sale_id IS NOT NULL AND movement_id IS NULL AND amount_cents <= 0)
        OR (kind = 'card_refund' AND sale_id IS NOT NULL AND movement_id IS NULL
            AND amount_cents <= 0 AND cash_cents = 0)
        OR (kind IN ('shift_open', 'shift_close') AND shift_id IS NOT NULL AND sale_id IS NULL
            AND movement_id IS NULL AND amount_cents >= 0 AND cash_cents = 0 AND legacy = 0)
        OR (kind = 'deposit' AND shift_id IS NOT NULL AND movement_id IS NOT NULL
            AND sale_id IS NULL AND amount_cents > 0 AND cash_cents = amount_cents AND legacy = 0)
        OR (kind = 'withdrawal' AND shift_id IS NOT NULL AND movement_id IS NOT NULL
            AND sale_id IS NULL AND amount_cents < 0 AND cash_cents = amount_cents AND legacy = 0)
    )
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_journal_sale_once
    ON journal_entries(kind, sale_id) WHERE sale_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS idx_journal_movement_once
    ON journal_entries(movement_id) WHERE movement_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS idx_journal_shift_event_once
    ON journal_entries(kind, shift_id) WHERE kind IN ('shift_open', 'shift_close');
CREATE INDEX IF NOT EXISTS idx_journal_created_at ON journal_entries(created_at);
CREATE INDEX IF NOT EXISTS idx_journal_shift ON journal_entries(shift_id);
CREATE INDEX IF NOT EXISTS idx_cash_movements_shift ON cash_movements(shift_id);

-- Journal, Bewegungen und abgeschlossene Schichten sind unveränderlich.
CREATE TRIGGER IF NOT EXISTS journal_entries_no_update BEFORE UPDATE ON journal_entries
BEGIN SELECT RAISE(ABORT, 'Das Buchungsjournal ist unveränderlich.'); END;
CREATE TRIGGER IF NOT EXISTS journal_entries_no_delete BEFORE DELETE ON journal_entries
BEGIN SELECT RAISE(ABORT, 'Das Buchungsjournal ist unveränderlich.'); END;
CREATE TRIGGER IF NOT EXISTS cash_movements_no_update BEFORE UPDATE ON cash_movements
BEGIN SELECT RAISE(ABORT, 'Kassenbewegungen sind unveränderlich.'); END;
CREATE TRIGGER IF NOT EXISTS cash_movements_no_delete BEFORE DELETE ON cash_movements
BEGIN SELECT RAISE(ABORT, 'Kassenbewegungen sind unveränderlich.'); END;
CREATE TRIGGER IF NOT EXISTS cash_movements_open_shift BEFORE INSERT ON cash_movements
WHEN (SELECT open_slot FROM shifts WHERE id = NEW.shift_id) IS NOT 1
BEGIN SELECT RAISE(ABORT, 'Die Schicht ist nicht offen.'); END;
CREATE TRIGGER IF NOT EXISTS shifts_closed_immutable BEFORE UPDATE ON shifts
WHEN OLD.open_slot IS NULL
BEGIN SELECT RAISE(ABORT, 'Abgeschlossene Schichten sind unveränderlich.'); END;
CREATE TRIGGER IF NOT EXISTS shifts_no_delete BEFORE DELETE ON shifts
BEGIN SELECT RAISE(ABORT, 'Schichten sind unveränderlich.'); END;
CREATE TRIGGER IF NOT EXISTS journal_entries_open_shift BEFORE INSERT ON journal_entries
WHEN NEW.kind <> 'shift_close' AND NEW.shift_id IS NOT NULL
    AND (SELECT open_slot FROM shifts WHERE id = NEW.shift_id) IS NOT 1
BEGIN SELECT RAISE(ABORT, 'Die Schicht ist nicht offen.'); END;

-- Einmalige, chronologische Übernahme des Altbestands (ohne Schicht).
INSERT OR IGNORE INTO journal_entries
    (created_at, kind, shift_id, sale_id, movement_id, amount_cents, cash_cents, legacy)
SELECT at, kind, NULL, sale_id, NULL, amount, cash, 1 FROM (
    SELECT COALESCE(strftime('%Y-%m-%dT%H:%M:%fZ', s.created_at), s.created_at) AS at,
           CASE WHEN s.is_reversal = 1 THEN 'reversal' ELSE 'sale' END AS kind,
           s.id AS sale_id,
           s.total_cents AS amount,
           COALESCE((SELECT SUM(p.amount_cents) FROM payments p
                     WHERE p.sale_id = s.id AND p.method = 'cash'), 0) AS cash,
           0 AS seq
    FROM sales s
    UNION ALL
    SELECT COALESCE(strftime('%Y-%m-%dT%H:%M:%fZ', p.refund_confirmed_at), p.refund_confirmed_at),
           'card_refund', p.sale_id, p.amount_cents, 0, 1
    FROM payments p JOIN sales s ON s.id = p.sale_id
    WHERE s.is_reversal = 1 AND p.method = 'card' AND p.refund_status = 'confirmed'
      AND p.refund_confirmed_at IS NOT NULL
)
ORDER BY at, sale_id, seq;

-- Der Kopf gilt ab der nächsten Belegnummer. Eine Änderung nach einer
-- Buchung erzeugt eine neue Fassung, auch bei späteren Nachdrucken.
CREATE TABLE IF NOT EXISTS receipt_profiles (
    first_sale_id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    address TEXT NOT NULL,
    register_id TEXT NOT NULL
);
INSERT OR IGNORE INTO receipt_profiles VALUES (1, 'Imbuss-bude', 'Demostand 1, 1010 Wien', 'DEMO-01');
