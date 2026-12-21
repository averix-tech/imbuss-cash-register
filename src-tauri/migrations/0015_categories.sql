ALTER TABLE sale_lines ADD COLUMN category_id TEXT;
ALTER TABLE sale_lines ADD COLUMN category_label TEXT;
UPDATE sale_lines SET category_id = (SELECT category_id FROM catalog_products WHERE product_id=sale_lines.product_id);
UPDATE sale_lines SET category_label = COALESCE((SELECT label FROM catalog_categories WHERE id=sale_lines.category_id), 'Ohne Warengruppe');
