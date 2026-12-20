-- Phase 11: Manuell gewähltes Artikelsymbol der Kassentaste.
-- Wird in derselben Migrationstransaktion wie das Anheben von user_version
-- und vor der einmaligen Katalog-Erstbefüllung ausgeführt. Bestehende
-- Artikel erhalten 'auto' und behalten damit ihre bisherige automatische
-- Symbolzuordnung. Verkäufe, Parkbestellungen und Fiskaldaten bleiben
-- unberührt; die Liste entspricht `BUTTON_ARTS` in catalog.rs.

ALTER TABLE catalog_products ADD COLUMN button_art TEXT NOT NULL DEFAULT 'auto'
    CHECK (button_art IN (
        'auto',
        'kaesekrainer', 'bosna', 'duerum', 'falafel-duerum', 'pommes', 'leberkaes-semmel',
        'ayran', 'mineralwasser', 'almdudler', 'cola', 'apfelsaft-gespritzt', 'radler',
        'kornspitz', 'apfelstrudel', 'erdaepfelsalat', 'kaffee'
    ));
