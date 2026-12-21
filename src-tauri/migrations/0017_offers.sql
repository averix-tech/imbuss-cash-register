ALTER TABLE catalog_products ADD COLUMN open_price INTEGER NOT NULL DEFAULT 0 CHECK(open_price IN (0,1));
CREATE TABLE catalog_bundles (
    id TEXT PRIMARY KEY, name TEXT NOT NULL, button_label TEXT NOT NULL,
    button_color TEXT NOT NULL, button_art TEXT NOT NULL,
    category_id TEXT NOT NULL REFERENCES catalog_categories(id),
    visible INTEGER NOT NULL, archived INTEGER NOT NULL,
    position INTEGER NOT NULL UNIQUE, price_cents INTEGER NOT NULL CHECK(price_cents>0)
);
CREATE TABLE catalog_bundle_items (
    bundle_id TEXT NOT NULL REFERENCES catalog_bundles(id),
    position INTEGER NOT NULL, product_id TEXT NOT NULL REFERENCES catalog_products(product_id),
    name TEXT NOT NULL, price_cents INTEGER NOT NULL CHECK(price_cents>0),
    vat_permille INTEGER NOT NULL CHECK(vat_permille IN (49,100,200)),
    PRIMARY KEY(bundle_id,position)
);
ALTER TABLE sale_lines ADD COLUMN bundle_id TEXT;
ALTER TABLE sale_lines ADD COLUMN bundle_instance TEXT;
ALTER TABLE sale_lines ADD COLUMN bundle_name TEXT;
ALTER TABLE sale_lines ADD COLUMN open_price INTEGER NOT NULL DEFAULT 0;
ALTER TABLE parked_order_lines ADD COLUMN bundle_id TEXT;
ALTER TABLE parked_order_lines ADD COLUMN bundle_instance TEXT;
ALTER TABLE parked_order_lines ADD COLUMN bundle_name TEXT;

CREATE TABLE IF NOT EXISTS catalog_requests (
    request_id TEXT PRIMARY KEY, payload TEXT NOT NULL, result TEXT NOT NULL
);
CREATE TRIGGER IF NOT EXISTS catalog_requests_no_update BEFORE UPDATE ON catalog_requests
BEGIN SELECT RAISE(ABORT, 'Sortimentsanfragen sind unveränderlich.'); END;
CREATE TRIGGER IF NOT EXISTS catalog_requests_no_delete BEFORE DELETE ON catalog_requests
BEGIN SELECT RAISE(ABORT, 'Sortimentsanfragen sind unveränderlich.'); END;
