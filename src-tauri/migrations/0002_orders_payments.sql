-- Phase 2: Parkbestellungen, Zahlungen, USt-Aufschlüsselung und Storno.
-- Die Migration wird in einer Transaktion ausgeführt und rekonstruiert
-- bestehende Phase-1-Verkäufe verlustfrei (inklusive ID-Reihenfolge).

CREATE TABLE sales_v2 (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    request_id TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL,
    is_demo_bar_sale INTEGER NOT NULL CHECK (is_demo_bar_sale IN (0, 1)),
    total_cents INTEGER NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    discount_cents INTEGER NOT NULL DEFAULT 0,
    change_cents INTEGER NOT NULL DEFAULT 0,
    parked_order_id TEXT,
    is_reversal INTEGER NOT NULL DEFAULT 0 CHECK (is_reversal IN (0, 1)),
    reversal_of_sale_id INTEGER REFERENCES sales(id),
    reversal_reason TEXT
);

INSERT INTO sales_v2 (id, request_id, created_at, is_demo_bar_sale, total_cents)
SELECT id, request_id, created_at, is_demo_bar_sale, total_cents FROM sales;

CREATE TABLE sale_lines_v2 (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    sale_id INTEGER NOT NULL REFERENCES sales(id) ON DELETE CASCADE,
    line_index INTEGER NOT NULL CHECK (line_index >= 0),
    line_id TEXT NOT NULL,
    product_id TEXT NOT NULL,
    name TEXT NOT NULL,
    unit_price_cents INTEGER NOT NULL CHECK (unit_price_cents >= 0),
    quantity INTEGER NOT NULL CHECK (quantity > 0),
    extras_json TEXT NOT NULL DEFAULT '[]',
    note TEXT NOT NULL DEFAULT '',
    vat_rate INTEGER NOT NULL DEFAULT 20 CHECK (vat_rate >= 0 AND vat_rate <= 100),
    line_total_cents INTEGER NOT NULL,
    discount_cents INTEGER NOT NULL DEFAULT 0,
    discounted_gross_cents INTEGER NOT NULL,
    UNIQUE (sale_id, line_index),
    UNIQUE (sale_id, line_id)
);

INSERT INTO sale_lines_v2 (
    id, sale_id, line_index, line_id, product_id, name, unit_price_cents,
    quantity, extras_json, note, vat_rate, line_total_cents, discount_cents, discounted_gross_cents
)
SELECT
    id, sale_id, line_index, 'legacy-' || line_index, product_id, name,
    unit_price_cents, quantity, '[]', '', 20, line_total_cents, 0, line_total_cents
FROM sale_lines;

DROP TABLE sale_lines;
DROP TABLE sales;
ALTER TABLE sales_v2 RENAME TO sales;
ALTER TABLE sale_lines_v2 RENAME TO sale_lines;

CREATE TABLE payments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    sale_id INTEGER NOT NULL REFERENCES sales(id) ON DELETE CASCADE,
    payment_index INTEGER NOT NULL CHECK (payment_index >= 0),
    method TEXT NOT NULL CHECK (method IN ('cash', 'card')),
    amount_cents INTEGER NOT NULL,
    tendered_cents INTEGER NOT NULL,
    confirmed INTEGER NOT NULL CHECK (confirmed IN (0, 1)),
    change_cents INTEGER NOT NULL DEFAULT 0,
    UNIQUE (sale_id, payment_index),
    UNIQUE (sale_id, method)
);

CREATE TABLE sale_vat (
    sale_id INTEGER NOT NULL REFERENCES sales(id) ON DELETE CASCADE,
    vat_rate INTEGER NOT NULL CHECK (vat_rate >= 0 AND vat_rate <= 100),
    gross_cents INTEGER NOT NULL,
    net_cents INTEGER NOT NULL,
    vat_cents INTEGER NOT NULL,
    PRIMARY KEY (sale_id, vat_rate)
);

CREATE TABLE parked_orders (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    discount_cents INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE parked_order_lines (
    parked_id TEXT NOT NULL REFERENCES parked_orders(id) ON DELETE CASCADE,
    line_index INTEGER NOT NULL CHECK (line_index >= 0),
    line_id TEXT NOT NULL,
    product_id TEXT NOT NULL,
    name TEXT NOT NULL,
    unit_price_cents INTEGER NOT NULL CHECK (unit_price_cents >= 0),
    quantity INTEGER NOT NULL CHECK (quantity > 0),
    extras_json TEXT NOT NULL DEFAULT '[]',
    note TEXT NOT NULL DEFAULT '',
    vat_rate INTEGER NOT NULL DEFAULT 20 CHECK (vat_rate >= 0 AND vat_rate <= 100),
    PRIMARY KEY (parked_id, line_index),
    UNIQUE (parked_id, line_id)
);

CREATE INDEX IF NOT EXISTS idx_sale_lines_sale_id ON sale_lines(sale_id);
CREATE INDEX IF NOT EXISTS idx_payments_sale_id ON payments(sale_id);
CREATE INDEX IF NOT EXISTS idx_sale_vat_sale_id ON sale_vat(sale_id);
CREATE INDEX IF NOT EXISTS idx_parked_order_lines_parked_id ON parked_order_lines(parked_id);
CREATE INDEX IF NOT EXISTS idx_sales_created_at ON sales(created_at);
CREATE UNIQUE INDEX IF NOT EXISTS idx_sales_parked_order_unique
    ON sales(parked_order_id) WHERE parked_order_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS idx_sales_reversal_unique
    ON sales(reversal_of_sale_id) WHERE reversal_of_sale_id IS NOT NULL;
