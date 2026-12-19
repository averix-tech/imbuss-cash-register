-- Ganzzahlige Promille, z.B. 49 für 4,9 %. Alte Verkaufs-Snapshots bleiben wertgleich.
ALTER TABLE sale_lines ADD COLUMN vat_permille INTEGER NOT NULL DEFAULT 0 CHECK(vat_permille BETWEEN 0 AND 1000);
UPDATE sale_lines SET vat_permille = 10 * vat_rate;
ALTER TABLE sale_lines DROP COLUMN vat_rate;
ALTER TABLE parked_order_lines ADD COLUMN vat_permille INTEGER NOT NULL DEFAULT 0 CHECK(vat_permille BETWEEN 0 AND 1000);
UPDATE parked_order_lines SET vat_permille = CASE
  WHEN product_id = 'ayran' THEN 100
  WHEN product_id = 'kornspitz' AND extras_json = '[]' THEN 49
  ELSE 10 * vat_rate END;
ALTER TABLE parked_order_lines DROP COLUMN vat_rate;
CREATE TABLE vat_new (
  sale_id INTEGER NOT NULL REFERENCES sales(id) ON DELETE CASCADE,
  vat_permille INTEGER NOT NULL CHECK(vat_permille BETWEEN 0 AND 1000),
  gross_cents INTEGER NOT NULL, net_cents INTEGER NOT NULL, vat_cents INTEGER NOT NULL,
  PRIMARY KEY(sale_id, vat_permille)
);
INSERT INTO vat_new SELECT sale_id, 10 * vat_rate, gross_cents, net_cents, vat_cents FROM sale_vat;
DROP TABLE sale_vat;
ALTER TABLE vat_new RENAME TO sale_vat;
