-- Phase 2 Nachbesserung: getrennter Erstattungsstatus für Kartenstornos und
-- korrekte Kennzeichnung des steuerlichen Barumsatzes (inkl. Karte und Split).
-- Wird zusammen mit dem Anheben von user_version in einer Transaktion
-- ausgeführt; schlägt ein Schritt fehl, bleibt die Datenbank unverändert.
--
-- refund_status:
--   none      Verkaufszahlung oder sofort ausgezahlter Baranteil eines Stornos
--   open      Kartenerstattung gebucht, Terminalerstattung nicht bestätigt
--   unknown   migrierte Kartenerstattung mit ungeklärtem Terminalstatus
--   confirmed Kartenerstattung bestätigt, refund_confirmed_at ist gesetzt

ALTER TABLE payments ADD COLUMN refund_status TEXT NOT NULL DEFAULT 'none'
    CHECK (refund_status IN ('none', 'open', 'unknown', 'confirmed'));
ALTER TABLE payments ADD COLUMN refund_confirmed_at TEXT;

-- Steuerlicher Barumsatz (§ 131b BAO) ist unabhängig von der Zahlungsart:
-- alle positiven Verkäufe (bar, Karte, Split) und deren negative
-- Stornogegenbuchungen. Die tatsächliche Bargeldbewegung steht in payments.
UPDATE sales
SET is_demo_bar_sale = CASE
    WHEN is_reversal = 0 AND total_cents > 0 THEN 1
    WHEN is_reversal = 1 AND total_cents < 0 THEN 1
    ELSE 0
END;

-- Bisherige Phase-2-Kartenstornos haben die Bestätigung fälschlich aus dem
-- Original übernommen. Konservativ als ungeklärt und unbestätigt migrieren;
-- eine spätere Bestätigung erfolgt ausschließlich über confirm_card_refund.
-- Das Original bleibt unverändert.
UPDATE payments
SET confirmed = 0,
    refund_status = 'unknown',
    refund_confirmed_at = NULL
WHERE method = 'card'
  AND sale_id IN (SELECT id FROM sales WHERE is_reversal = 1);
