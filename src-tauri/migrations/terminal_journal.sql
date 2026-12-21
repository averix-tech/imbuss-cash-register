-- Additive migration of checkout.sqlite3, in the same backup and generation
-- protocol as reservation. Older reservations keep their manual semantics.
CREATE TABLE IF NOT EXISTS main.terminal_config (
    slot INTEGER PRIMARY KEY CHECK(slot=1), settings TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS main.terminal_attempt (
    request_id TEXT PRIMARY KEY, attempt TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE UNIQUE INDEX IF NOT EXISTS main.terminal_reference ON terminal_attempt (
    json_extract(attempt,'$.config.provider'),json_extract(attempt,'$.config.merchant'),
    json_extract(attempt,'$.state.reference')
) WHERE json_extract(attempt,'$.state.reference') <> ''
    AND json_extract(attempt,'$.config.provider') IN ('stripe','sumup');

-- An explicit choice is independent of the current provider and survives restart.
CREATE TABLE IF NOT EXISTS main.manual_card_choices (
    request_id TEXT PRIMARY KEY
);
