-- Phase 3: Lokaler, änderbarer Artikelkatalog.
-- Wird zusammen mit dem Anheben von user_version in einer Transaktion
-- ausgeführt. Die einmalige Erstbefüllung aus dem eingebetteten Katalog
-- erfolgt in derselben Transaktion nur, wenn noch kein Katalog existiert.
-- Verkäufe und Parkbestellungen speichern weiterhin eigene Snapshots und
-- verweisen bewusst nicht auf diese Tabellen.

CREATE TABLE IF NOT EXISTS catalog_meta (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    revision INTEGER NOT NULL CHECK (revision >= 1)
);

CREATE TABLE IF NOT EXISTS catalog_categories (
    id TEXT PRIMARY KEY,
    label TEXT NOT NULL,
    position INTEGER NOT NULL UNIQUE CHECK (position >= 0)
);

CREATE TABLE IF NOT EXISTS catalog_products (
    product_id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    unit_price_cents INTEGER NOT NULL CHECK (unit_price_cents > 0),
    category_id TEXT NOT NULL REFERENCES catalog_categories(id),
    vat_permille INTEGER NOT NULL CHECK (vat_permille IN (49, 100, 200)),
    vat_permille_with_extras INTEGER NOT NULL CHECK (vat_permille_with_extras IN (49, 100, 200)),
    button_label TEXT NOT NULL DEFAULT '',
    button_color TEXT NOT NULL DEFAULT 'auto'
        CHECK (button_color IN ('auto', 'orange', 'blue', 'green', 'rose', 'violet', 'yellow')),
    visible INTEGER NOT NULL DEFAULT 1 CHECK (visible IN (0, 1)),
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    position INTEGER NOT NULL UNIQUE CHECK (position >= 0)
);

CREATE TABLE IF NOT EXISTS catalog_extras (
    product_id TEXT NOT NULL REFERENCES catalog_products(product_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK (position >= 0),
    id TEXT NOT NULL,
    name TEXT NOT NULL,
    price_cents INTEGER NOT NULL CHECK (price_cents >= 0),
    PRIMARY KEY (product_id, id),
    UNIQUE (product_id, position)
);

CREATE INDEX IF NOT EXISTS idx_catalog_products_category ON catalog_products(category_id);
