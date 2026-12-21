//! Lokaler, änderbarer Artikelkatalog in `demo.sqlite3`.
//!
//! Der eingebettete Demokatalog (`app/domain/products.json`) dient nur der
//! einmaligen Erstbefüllung und als feste Steuersatzquelle für die Übernahme
//! alter Phase-1-Daten. Neue Positionen werden ausschließlich gegen den
//! gespeicherten, aktiven Katalog geprüft. Gebuchte Verkäufe und
//! Parkbestellungen behalten ihre eigenen Snapshots.

use crate::store::{is_visible_char, SaleLine};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

pub(crate) const DEFAULT_VAT_RATE: i64 = 200;

/// Zulässige österreichische Steuersätze in Promille (4,9 %, 10 %, 20 %).
const ALLOWED_VAT: [i64; 3] = [49, 100, 200];
pub const BUTTON_COLORS: [&str; 7] = [
    "auto", "orange", "blue", "green", "rose", "violet", "yellow",
];
/// Manuell wählbare Tastensymbole: `auto` (automatische Zuordnung) und
/// exakt die Illustrationsschlüssel aus `app/components/catalog/productArt.ts`
/// (`KNOWN`, gebildet aus `BUTTON_ART_KEYS` in `app/domain/catalog.ts`).
pub const BUTTON_ARTS: [&str; 17] = [
    "auto",
    "kaesekrainer",
    "bosna",
    "duerum",
    "falafel-duerum",
    "pommes",
    "leberkaes-semmel",
    "ayran",
    "mineralwasser",
    "almdudler",
    "cola",
    "apfelsaft-gespritzt",
    "radler",
    "kornspitz",
    "apfelstrudel",
    "erdaepfelsalat",
    "kaffee",
];
// Grenzen entsprechen den Positionsgrenzen der Verkaufsablage und der Oberfläche.
const MAX_CATEGORIES: usize = 100;
const MAX_PRODUCTS: usize = 2000;
const MAX_EXTRAS: usize = 50;
/// Höchstlänge von IDs, Namen und Beschriftungen in UTF-8-Byte.
const MAX_TEXT_BYTES: usize = 200;
/// Höchstpreis eines Artikels oder Extras: 1.000.000,00 €.
const MAX_PRICE_CENTS: i64 = 100_000_000;
const MAX_EXTRA_PRICE_CENTS: i64 = MAX_PRICE_CENTS;

const CONFLICT: &str =
    "Der Katalog wurde zwischenzeitlich geändert. Bitte neu laden und die Änderung erneut speichern.";

// JSON verwendet Prozent, SQLite und alle Berechnungen ganzzahlige Promille.
pub mod rate {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
        let n = serde_json::Number::deserialize(d)?;
        match n.to_string().as_str() {
            "4.9" => Ok(49),
            _ => n
                .as_i64()
                .filter(|v| (0..=100).contains(v))
                .map(|v| v * 10)
                .ok_or_else(|| serde::de::Error::custom("Ungültiger Steuersatz")),
        }
    }
    pub fn serialize<S: Serializer>(value: &i64, s: S) -> Result<S::Ok, S::Error> {
        if *value == 49 {
            s.serialize_f64(4.9)
        } else if *value % 10 == 0 {
            s.serialize_i64(value / 10)
        } else {
            Err(serde::ser::Error::custom("Ungültiger Steuersatz"))
        }
    }
}

fn missing_rate() -> i64 {
    -1
}

fn automatic_button_setting() -> String {
    "auto".into()
}

fn yes() -> bool {
    true
}

/// Extra eines Katalogartikels mit eigenem Preis in Cent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogExtra {
    pub id: String,
    pub name: String,
    pub price_cents: i64,
}

/// Warengruppe; die Reihenfolge im Katalog bestimmt die Position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogCategory {
    pub id: String,
    pub label: String,
}

/// Katalogartikel inklusive Tastenanpassung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogProduct {
    #[serde(default)]
    pub open_price: bool,
    pub product_id: String,
    pub name: String,
    pub unit_price_cents: i64,
    pub category_id: String,
    #[serde(with = "rate")]
    pub vat_rate: i64,
    #[serde(default)]
    pub extras: Vec<CatalogExtra>,
    #[serde(default)]
    pub button_label: String,
    #[serde(default = "automatic_button_setting")]
    pub button_color: String,
    /// Manuell gewähltes Symbol oder `auto` für die automatische Zuordnung.
    #[serde(default = "automatic_button_setting")]
    pub button_art: String,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default)]
    pub archived: bool,
    /// Steuersatz, sobald mindestens ein Extra gewählt ist (z. B. Verzehr vor Ort).
    #[serde(with = "rate", default = "missing_rate")]
    pub vat_rate_with_extras: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bundle {
    pub id: String,
    pub name: String,
    pub category_id: String,
    pub button_label: String,
    pub button_color: String,
    pub button_art: String,
    pub visible: bool,
    pub archived: bool,
    pub price_cents: i64,
    pub items: Vec<BundleItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BundleItem {
    pub product_id: String,
    pub name: String,
    pub price_cents: i64,
    #[serde(with = "rate")]
    pub vat_rate: i64,
}

fn load_bundles(conn: &Connection) -> Result<Vec<Bundle>, String> {
    let mut bundles = conn.prepare("SELECT id,name,category_id,button_label,button_color,button_art,visible,archived,price_cents FROM catalog_bundles ORDER BY position").map_err(db_error)?;
    let mut items = conn.prepare("SELECT product_id,name,price_cents,vat_permille FROM catalog_bundle_items WHERE bundle_id=? ORDER BY position").map_err(db_error)?;
    let rows = bundles
        .query_map([], |r| {
            let id: String = r.get(0)?;
            let components = items
                .query_map([&id], |i| {
                    Ok(BundleItem {
                        product_id: i.get(0)?,
                        name: i.get(1)?,
                        price_cents: i.get(2)?,
                        vat_rate: i.get(3)?,
                    })
                })?
                .collect::<Result<_, _>>()?;
            Ok(Bundle {
                id,
                name: r.get(1)?,
                category_id: r.get(2)?,
                button_label: r.get(3)?,
                button_color: r.get(4)?,
                button_art: r.get(5)?,
                visible: r.get(6)?,
                archived: r.get(7)?,
                price_cents: r.get(8)?,
                items: components,
            })
        })
        .map_err(db_error)?;
    rows.collect::<Result<_, _>>().map_err(db_error)
}

fn validate_bundles(catalog: &mut Catalog) -> Result<(), String> {
    let mut ids = HashSet::new();
    if catalog.bundles.len() > MAX_PRODUCTS {
        return Err("Zu viele Aktionen.".into());
    }
    for b in &mut catalog.bundles {
        validate_id(&b.id, "Aktions-ID")?;
        clean_text(&mut b.name, MAX_TEXT_BYTES, "Aktionsname", true)?;
        clean_text(
            &mut b.button_label,
            MAX_TEXT_BYTES,
            "Tastenbeschriftung",
            false,
        )?;
        if !ids.insert(&b.id)
            || catalog.products.iter().any(|p| p.product_id == b.id)
            || !catalog.categories.iter().any(|c| c.id == b.category_id)
            || !BUTTON_COLORS.contains(&b.button_color.as_str())
            || !BUTTON_ARTS.contains(&b.button_art.as_str())
            || !(2..=50).contains(&b.items.len())
            || !(1..=MAX_PRICE_CENTS).contains(&b.price_cents)
        {
            return Err("Bitte die Aktion und ihre Komponenten prüfen.".into());
        }
        let mut sum = 0;
        for i in &b.items {
            if !(1..=MAX_PRICE_CENTS).contains(&i.price_cents)
                || !ALLOWED_VAT.contains(&i.vat_rate)
                || !catalog.products.iter().any(|p| {
                    p.product_id == i.product_id
                        && (b.archived
                            || (!p.archived
                                && !p.open_price
                                && p.vat_rate == i.vat_rate
                                && p.name == i.name))
                })
            {
                return Err(format!("Komponente in „{}“ prüfen.", b.name));
            }
            sum += i.price_cents;
        }
        if sum != b.price_cents {
            return Err("Die Aufteilung stimmt nicht mit dem Aktionspreis überein.".into());
        }
    }
    Ok(())
}

fn check_bundles(
    catalog: &Catalog,
    lines: &[SaleLine],
    snapshot: &[SaleLine],
) -> Result<(), String> {
    let mut instances: HashMap<&str, Vec<&SaleLine>> = HashMap::new();
    for line in lines {
        match (&line.bundle_id, &line.bundle_instance, &line.bundle_name) {
            (None, None, None) => {}
            (Some(_), Some(instance), Some(_)) if line.extras.is_empty() => {
                validate_id(instance, "Aktionsposition")?;
                instances.entry(instance).or_default().push(line);
            }
            _ => return Err("Unvollständige Aktionsposition.".into()),
        }
    }
    for (instance, group) in instances {
        let first = group[0];
        let same = group.iter().all(|l| {
            l.bundle_id == first.bundle_id
                && l.bundle_name == first.bundle_name
                && l.quantity == first.quantity
        });
        let current = catalog.bundles.iter().any(|b| {
            !b.archived
                && Some(&b.id) == first.bundle_id.as_ref()
                && Some(&b.name) == first.bundle_name.as_ref()
                && b.items.len() == group.len()
                && b.items.iter().zip(&group).all(|(i, l)| {
                    i.product_id == l.product_id
                        && i.price_cents == l.unit_price_cents
                        && i.name == l.name
                        && i.vat_rate == l.vat_rate
                })
        });
        let parked: Vec<_> = snapshot
            .iter()
            .filter(|l| l.bundle_instance.as_deref() == Some(instance))
            .collect();
        let historical = parked.len() == group.len()
            && parked.iter().zip(&group).all(|(p, l)| {
                p.line_id == l.line_id
                    && p.bundle_id == l.bundle_id
                    && p.bundle_name == l.bundle_name
                    && p.product_id == l.product_id
                    && p.name == l.name
                    && p.unit_price_cents == l.unit_price_cents
                    && p.vat_rate == l.vat_rate
                    && p.quantity >= l.quantity
            });
        if !same || !(current || historical) {
            return Err("Aktion ist unvollständig oder wurde geändert.".into());
        }
    }
    Ok(())
}

/// Vollständiger Katalog. Die Reihenfolge der Arrays bestimmt die Positionen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    #[serde(default)]
    pub bundles: Vec<Bundle>,
    pub revision: i64,
    pub categories: Vec<CatalogCategory>,
    pub products: Vec<CatalogProduct>,
}

impl CatalogProduct {
    /// Steuersatz einer Position mit oder ohne Extras.
    fn line_vat_rate(&self, has_extras: bool) -> i64 {
        if has_extras {
            self.vat_rate_with_extras
        } else {
            self.vat_rate
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeedProduct {
    product_id: String,
    name: String,
    unit_price_cents: i64,
    category_id: String,
    #[serde(with = "rate")]
    vat_rate: i64,
    #[serde(default)]
    extras: Vec<CatalogExtra>,
}

const SEED_CATEGORIES: [(&str, &str); 3] = [
    ("speisen", "Speisen"),
    ("getraenke", "Getränke"),
    ("snacks", "Snacks & Süßes"),
];

/// Eingebetteter Demokatalog, ausschließlich für Erstbefüllung und Altdaten.
static SEED: LazyLock<Catalog> = LazyLock::new(|| {
    let products: Vec<SeedProduct> =
        serde_json::from_str(include_str!("../../app/domain/products.json"))
            .expect("Ungültiger Demokatalog");
    Catalog {
        bundles: vec![],
        revision: 1,
        categories: SEED_CATEGORIES
            .iter()
            .map(|(id, label)| CatalogCategory {
                id: (*id).into(),
                label: (*label).into(),
            })
            .collect(),
        products: products
            .into_iter()
            .map(|p| CatalogProduct {
                open_price: false,
                // Gebäck zum Mitnehmen 4,9 %, mit Service/Extras vor Ort 10 %.
                vat_rate_with_extras: if p.product_id == "kornspitz" {
                    100
                } else {
                    p.vat_rate
                },
                product_id: p.product_id,
                name: p.name,
                unit_price_cents: p.unit_price_cents,
                category_id: p.category_id,
                vat_rate: p.vat_rate,
                extras: p.extras,
                button_label: String::new(),
                button_color: automatic_button_setting(),
                button_art: automatic_button_setting(),
                visible: true,
                archived: false,
            })
            .collect(),
    }
});

/// Fester Steuersatz des ursprünglichen Demokatalogs für Phase-1-Altdaten.
/// Bewusst unabhängig vom aktuellen, änderbaren Katalog.
pub(crate) fn legacy_vat_rate(product_id: &str) -> i64 {
    SEED.products
        .iter()
        .find(|entry| entry.product_id == product_id)
        .map_or(DEFAULT_VAT_RATE, |entry| entry.vat_rate)
}

#[cfg(test)]
pub(crate) fn product(product_id: &str) -> Option<crate::store::SaleLine> {
    SEED.products
        .iter()
        .find(|entry| entry.product_id == product_id)
        .map(|entry| SaleLine {
            bundle_id: None,
            bundle_instance: None,
            bundle_name: None,
            product_id: entry.product_id.clone(),
            name: entry.name.clone(),
            unit_price_cents: entry.unit_price_cents,
            quantity: 1,
            line_id: String::new(),
            extras: entry
                .extras
                .iter()
                .map(|extra| crate::store::LineExtra {
                    id: extra.id.clone(),
                    name: extra.name.clone(),
                    price_cents: extra.price_cents,
                })
                .collect(),
            note: String::new(),
            vat_rate: entry.vat_rate,
        })
}

#[cfg(test)]
pub(crate) fn seed() -> Catalog {
    SEED.clone()
}

fn db_error(e: rusqlite::Error) -> String {
    format!("Artikelkatalog konnte nicht gelesen werden: {e}")
}

fn write_error(e: rusqlite::Error) -> String {
    format!("Artikelkatalog konnte nicht gespeichert werden: {e}")
}

/// Befüllt einen noch leeren Katalog einmalig. Ein vorhandener Katalog wird
/// niemals überschrieben. Muss innerhalb der Migrationstransaktion laufen.
pub(crate) fn seed_once(conn: &Connection) -> Result<(), String> {
    let present: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM catalog_meta WHERE slot = 1)",
            [],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    if present {
        return Ok(());
    }
    let mut seed = SEED.clone();
    validate(&mut seed, &[])?;
    write(conn, &seed)?;
    conn.execute(
        "INSERT INTO catalog_meta (slot, revision) VALUES (1, 1)",
        [],
    )
    .map_err(write_error)?;
    Ok(())
}

fn revision(conn: &Connection) -> Result<i64, String> {
    conn.query_row(
        "SELECT revision FROM catalog_meta WHERE slot = 1",
        [],
        |row| row.get(0),
    )
    .optional()
    .map_err(db_error)?
    .ok_or_else(|| "Artikelkatalog fehlt in der Datenbank.".to_string())
}

/// Lädt den gespeicherten Katalog in seiner Reihenfolge.
pub(crate) fn load(conn: &Connection) -> Result<Catalog, String> {
    let revision = revision(conn)?;
    let categories = {
        let mut stmt = conn
            .prepare("SELECT id, label FROM catalog_categories ORDER BY position ASC")
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(CatalogCategory {
                    id: row.get(0)?,
                    label: row.get(1)?,
                })
            })
            .map_err(db_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_error)?;
        rows
    };
    let mut extras: HashMap<String, Vec<CatalogExtra>> = HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT product_id, id, name, price_cents FROM catalog_extras \
                 ORDER BY product_id ASC, position ASC",
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    CatalogExtra {
                        id: row.get(1)?,
                        name: row.get(2)?,
                        price_cents: row.get(3)?,
                    },
                ))
            })
            .map_err(db_error)?;
        for row in rows {
            let (product_id, extra) = row.map_err(db_error)?;
            extras.entry(product_id).or_default().push(extra);
        }
    }
    let products = {
        let mut stmt = conn
            .prepare(
                "SELECT product_id, name, unit_price_cents, category_id, vat_permille, \
                 vat_permille_with_extras, button_label, button_color, visible, archived, \
                 button_art,open_price FROM catalog_products ORDER BY position ASC",
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(CatalogProduct {
                    open_price: row.get(11)?,
                    product_id: row.get(0)?,
                    name: row.get(1)?,
                    unit_price_cents: row.get(2)?,
                    category_id: row.get(3)?,
                    vat_rate: row.get(4)?,
                    vat_rate_with_extras: row.get(5)?,
                    button_label: row.get(6)?,
                    button_color: row.get(7)?,
                    visible: row.get::<_, i64>(8)? != 0,
                    archived: row.get::<_, i64>(9)? != 0,
                    button_art: row.get(10)?,
                    extras: Vec::new(),
                })
            })
            .map_err(db_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_error)?;
        rows
    };
    let products = products
        .into_iter()
        .map(|mut product| {
            product.extras = extras.remove(&product.product_id).unwrap_or_default();
            product
        })
        .collect();
    Ok(Catalog {
        bundles: load_bundles(conn)?,
        revision,
        categories,
        products,
    })
}

/// Ersetzt den Katalog atomar, sofern die übergebene Revision aktuell ist.
/// Muss innerhalb einer Schreibtransaktion aufgerufen werden.
pub(crate) fn replace(conn: &Connection, mut catalog: Catalog) -> Result<Catalog, String> {
    let current = revision(conn)?;
    if catalog.revision != current {
        return Err(CONFLICT.into());
    }
    let existing: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT product_id FROM catalog_products ORDER BY position ASC")
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| row.get(0))
            .map_err(db_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_error)?;
        rows
    };
    validate(&mut catalog, &existing)?;
    let next = current
        .checked_add(1)
        .ok_or_else(|| "Katalogrevision läuft über.".to_string())?;
    conn.execute_batch(
        "DELETE FROM catalog_bundle_items; DELETE FROM catalog_bundles; DELETE FROM catalog_extras; DELETE FROM catalog_products; DELETE FROM catalog_categories;",
    )
    .map_err(write_error)?;
    write(conn, &catalog)?;
    let updated = conn
        .execute(
            "UPDATE catalog_meta SET revision = ?1 WHERE slot = 1 AND revision = ?2",
            params![next, current],
        )
        .map_err(write_error)?;
    if updated != 1 {
        return Err(CONFLICT.into());
    }
    catalog.revision = next;
    Ok(catalog)
}

fn write(conn: &Connection, catalog: &Catalog) -> Result<(), String> {
    let mut category = conn
        .prepare("INSERT INTO catalog_categories (id, label, position) VALUES (?1, ?2, ?3)")
        .map_err(write_error)?;
    for (index, entry) in catalog.categories.iter().enumerate() {
        category
            .execute(params![entry.id, entry.label, index as i64])
            .map_err(write_error)?;
    }
    let mut product = conn
        .prepare(
            "INSERT INTO catalog_products \
             (product_id, name, unit_price_cents, category_id, vat_permille, \
              vat_permille_with_extras, button_label, button_color, visible, archived, position, \
              button_art,open_price) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12,?13)",
        )
        .map_err(write_error)?;
    let mut extra = conn
        .prepare(
            "INSERT INTO catalog_extras (product_id, position, id, name, price_cents) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .map_err(write_error)?;
    for (index, entry) in catalog.products.iter().enumerate() {
        product
            .execute(params![
                entry.product_id,
                entry.name,
                entry.unit_price_cents,
                entry.category_id,
                entry.vat_rate,
                entry.vat_rate_with_extras,
                entry.button_label,
                entry.button_color,
                entry.visible,
                entry.archived,
                index as i64,
                entry.button_art,
                entry.open_price,
            ])
            .map_err(write_error)?;
        for (position, item) in entry.extras.iter().enumerate() {
            extra
                .execute(params![
                    entry.product_id,
                    position as i64,
                    item.id,
                    item.name,
                    item.price_cents
                ])
                .map_err(write_error)?;
        }
    }
    for (position, b) in catalog.bundles.iter().enumerate() {
        conn.execute("INSERT INTO catalog_bundles(id,name,category_id,button_label,button_color,button_art,visible,archived,position,price_cents) VALUES(?,?,?,?,?,?,?,?,?,?)",
           params![b.id,b.name,b.category_id,b.button_label,b.button_color,b.button_art,b.visible,b.archived,position as i64,b.price_cents]).map_err(write_error)?;
        for (index, i) in b.items.iter().enumerate() {
            conn.execute("INSERT INTO catalog_bundle_items(bundle_id,position,product_id,name,price_cents,vat_permille) VALUES(?,?,?,?,?,?)",
              params![b.id,index as i64,i.product_id,i.name,i.price_cents,i.vat_rate]).map_err(write_error)?;
        }
    }
    Ok(())
}

fn forbidden_control(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn validate_id(value: &str, what: &str) -> Result<(), String> {
    if value.is_empty() || !value.chars().any(is_visible_char) {
        return Err(format!("{what} fehlt."));
    }
    if value.trim() != value || value.chars().any(forbidden_control) || value.len() > MAX_TEXT_BYTES
    {
        return Err(format!(
            "{what} ist ungültig (keine äußeren Leerzeichen oder Steuerzeichen, höchstens {MAX_TEXT_BYTES} Byte)."
        ));
    }
    Ok(())
}

/// Entfernt äußere Leerzeichen und prüft Länge, Steuerzeichen und Sichtbarkeit.
fn clean_text(
    value: &mut String,
    max_bytes: usize,
    label: &str,
    required: bool,
) -> Result<(), String> {
    let trimmed = value.trim();
    if trimmed.len() != value.len() {
        *value = trimmed.to_string();
    }
    if value.is_empty() && !required {
        return Ok(());
    }
    if value.chars().any(forbidden_control) {
        return Err(format!("{label} enthält ungültige Steuerzeichen."));
    }
    if !value.chars().any(is_visible_char) {
        return Err(format!("{label} muss sichtbaren Text enthalten."));
    }
    if value.len() > max_bytes {
        return Err(format!("{label} ist zu lang (höchstens {max_bytes} Byte)."));
    }
    Ok(())
}

fn euro(cents: i64) -> String {
    let euros = cents / 100;
    let mut grouped = String::new();
    let digits = euros.to_string();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(digit);
    }
    format!("{grouped},{:02} €", cents % 100)
}

fn vat_label(permille: i64) -> &'static str {
    match permille {
        49 => "4,9 %",
        100 => "10 %",
        200 => "20 %",
        _ => "?",
    }
}

/// Prüft und normalisiert einen vollständigen Katalog. `existing` enthält die
/// bisher gespeicherten Produkt-IDs, die nicht gelöscht werden dürfen.
fn validate(catalog: &mut Catalog, existing: &[String]) -> Result<(), String> {
    if catalog.categories.is_empty() {
        return Err("Mindestens eine Kategorie ist erforderlich.".into());
    }
    if catalog.categories.len() > MAX_CATEGORIES {
        return Err(format!(
            "Höchstens {MAX_CATEGORIES} Kategorien sind erlaubt."
        ));
    }
    if catalog.products.len() > MAX_PRODUCTS {
        return Err(format!("Höchstens {MAX_PRODUCTS} Artikel sind erlaubt."));
    }
    let mut category_ids = HashSet::new();
    let mut labels = HashSet::new();
    for (index, category) in catalog.categories.iter_mut().enumerate() {
        let position = index + 1;
        validate_id(&category.id, &format!("Kategorie {position}: Die ID"))?;
        if !category_ids.insert(category.id.clone()) {
            return Err(format!(
                "Die Kategorie-ID „{}“ ist mehrfach vergeben.",
                category.id
            ));
        }
        clean_text(
            &mut category.label,
            MAX_TEXT_BYTES,
            &format!("Kategorie {position}: Die Bezeichnung"),
            true,
        )?;
        if !labels.insert(category.label.to_lowercase()) {
            return Err(format!("Warengruppe „{}“ gibt es bereits.", category.label));
        }
    }

    let mut product_ids = HashSet::new();
    for (index, product) in catalog.products.iter_mut().enumerate() {
        let position = index + 1;
        validate_id(
            &product.product_id,
            &format!("Artikel {position}: Die Artikel-ID"),
        )?;
        if !product_ids.insert(product.product_id.clone()) {
            return Err(format!(
                "Die Artikel-ID „{}“ ist mehrfach vergeben.",
                product.product_id
            ));
        }
        clean_text(
            &mut product.name,
            MAX_TEXT_BYTES,
            &format!("Artikel {position}: Der Name"),
            true,
        )?;
        let name = product.name.clone();
        if product.unit_price_cents < 1 || product.unit_price_cents > MAX_PRICE_CENTS {
            return Err(format!(
                "„{name}“: Der Preis muss zwischen 0,01 € und {} liegen.",
                euro(MAX_PRICE_CENTS)
            ));
        }
        if !category_ids.contains(&product.category_id) {
            return Err(format!(
                "„{name}“: Die Kategorie „{}“ existiert nicht.",
                product.category_id
            ));
        }
        if product.vat_rate_with_extras == missing_rate() {
            product.vat_rate_with_extras = product.vat_rate;
        }
        for rate in [product.vat_rate, product.vat_rate_with_extras] {
            if !ALLOWED_VAT.contains(&rate) {
                return Err(format!(
                    "„{name}“: Der Steuersatz muss 4,9 %, 10 % oder 20 % betragen."
                ));
            }
        }
        if !BUTTON_COLORS.contains(&product.button_color.as_str()) {
            return Err(format!(
                "„{name}“: Die Tastenfarbe „{}“ ist nicht verfügbar.",
                product.button_color
            ));
        }
        if !BUTTON_ARTS.contains(&product.button_art.as_str()) {
            return Err(format!(
                "„{name}“: Das Tastensymbol „{}“ ist nicht verfügbar.",
                product.button_art
            ));
        }
        clean_text(
            &mut product.button_label,
            MAX_TEXT_BYTES,
            &format!("„{name}“: Die Tastenbeschriftung"),
            false,
        )?;
        if product.open_price && !product.extras.is_empty() {
            return Err("Freie Artikel erlauben keine Extras.".into());
        }
        if product.extras.len() > MAX_EXTRAS {
            return Err(format!(
                "„{name}“: Höchstens {MAX_EXTRAS} Extras sind erlaubt."
            ));
        }
        let mut extra_ids = HashSet::new();
        let mut names = HashSet::new();
        for (extra_index, extra) in product.extras.iter_mut().enumerate() {
            let extra_position = extra_index + 1;
            validate_id(
                &extra.id,
                &format!("„{name}“, Extra {extra_position}: Die ID"),
            )?;
            if !extra_ids.insert(extra.id.clone()) {
                return Err(format!(
                    "„{name}“: Die Extra-ID „{}“ ist mehrfach vergeben.",
                    extra.id
                ));
            }
            clean_text(
                &mut extra.name,
                MAX_TEXT_BYTES,
                &format!("„{name}“, Extra {extra_position}: Der Name"),
                true,
            )?;
            if !names.insert(extra.name.to_lowercase()) {
                return Err(format!("„{name}“: Extra „{}“ gibt es bereits.", extra.name));
            }
            if extra.price_cents < 0 || extra.price_cents > MAX_EXTRA_PRICE_CENTS {
                return Err(format!(
                    "„{name}“, Extra „{}“: Der Preis muss zwischen 0,00 € und {} liegen.",
                    extra.name,
                    euro(MAX_EXTRA_PRICE_CENTS)
                ));
            }
        }
    }

    if let Some(missing) = existing.iter().find(|id| !product_ids.contains(*id)) {
        return Err(format!(
            "Der Artikel „{missing}“ fehlt. Bestehende Artikel können nur archiviert, nicht gelöscht werden."
        ));
    }
    validate_bundles(catalog)
}

/// Prüft neue Positionen gegen den aktiven, gespeicherten Katalog.
///
/// `snapshot` enthält die tatsächlich gespeicherten Positionen der
/// betroffenen Parkbestellung. Eine Position, die dem aktuellen Katalog nicht
/// mehr entspricht (Preis-, Namens-, Steuer- oder Extrasänderung oder
/// Archivierung), wird nur unverändert über ihre gespeicherte `lineId`
/// übernommen. Die Menge darf dabei höchstens gleich bleiben, damit kein
/// zusätzlicher Verkauf zum historischen Preis entsteht.
pub(crate) fn check_lines(
    conn: &Connection,
    lines: &[SaleLine],
    snapshot: &[SaleLine],
) -> Result<(), String> {
    let catalog = load(conn)?;
    check_bundles(&catalog, lines, snapshot)?;
    let active: HashMap<&str, &CatalogProduct> = catalog
        .products
        .iter()
        .filter(|product| !product.archived)
        .map(|product| (product.product_id.as_str(), product))
        .collect();
    for (index, line) in lines.iter().enumerate() {
        let position = index + 1;
        if line.bundle_id.is_some() {
            continue;
        }
        let current = active.get(line.product_id.as_str());
        let matches_catalog = current.is_some_and(|product| matches_product(product, line));
        if matches_catalog {
            continue;
        }
        let from_snapshot = snapshot.iter().any(|stored| {
            stored.bundle_id.is_none()
                && stored.line_id == line.line_id
                && stored.product_id == line.product_id
                && stored.name == line.name
                && stored.unit_price_cents == line.unit_price_cents
                && stored.extras == line.extras
                && stored.vat_rate == line.vat_rate
                && line.quantity <= stored.quantity
        });
        if from_snapshot {
            continue;
        }
        return Err(match current {
            None => format!(
                "Position {position}: „{}“ ist nicht mehr im aktiven Sortiment. Bitte die Position entfernen.",
                line.name
            ),
            Some(product) => {
                if let Some(extra) = line.extras.iter().find(|extra| {
                    !product.extras.iter().any(|allowed| {
                        allowed.id == extra.id
                            && allowed.name == extra.name
                            && allowed.price_cents == extra.price_cents
                    })
                }) {
                    format!(
                        "Position {position}: Das Extra „{}“ ist für „{}“ nicht zulässig.",
                        extra.name, product.name
                    )
                } else if snapshot.iter().any(|stored| stored.line_id == line.line_id) {
                    format!(
                        "Position {position}: „{}“ wurde zu früheren Konditionen geparkt und kann nur unverändert oder mit geringerer Menge übernommen werden.",
                        line.name
                    )
                } else {
                    format!(
                        "Position {position}: „{}“ entspricht nicht dem aktuellen Sortiment ({}, {}). Bitte den Artikel neu hinzufügen.",
                        line.name,
                        euro(product.unit_price_cents),
                        vat_label(product.line_vat_rate(!line.extras.is_empty()))
                    )
                }
            }
        });
    }
    Ok(())
}

fn matches_product(product: &CatalogProduct, line: &SaleLine) -> bool {
    if product.open_price {
        return line.extras.is_empty()
            && line.vat_rate == product.vat_rate
            && (1..=MAX_PRICE_CENTS).contains(&line.unit_price_cents)
            && line.name.chars().any(is_visible_char)
            && !line.name.chars().any(forbidden_control);
    }
    product.name == line.name
        && product.unit_price_cents == line.unit_price_cents
        && product.line_vat_rate(!line.extras.is_empty()) == line.vat_rate
        && line.extras.iter().all(|extra| {
            product.extras.iter().any(|allowed| {
                allowed.id == extra.id
                    && allowed.name == extra.name
                    && allowed.price_cents == extra.price_cents
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_direction_controls_in_visible_catalog_text() {
        for c in ['\u{061c}', '\u{200f}', '\u{202e}', '\u{2066}', '\u{2069}'] {
            let bad = format!("Extra{c} Käse");
            let mut catalog = seed();
            catalog.products[0].extras[0].name = bad.clone();
            assert!(validate(&mut catalog, &[])
                .unwrap_err()
                .contains("Steuerzeichen"));
            let mut catalog = seed();
            catalog.categories[0].label = bad.clone();
            assert!(validate(&mut catalog, &[]).is_err());
            let mut catalog = seed();
            catalog.products[0].button_label = bad.clone();
            assert!(validate(&mut catalog, &[]).is_err());
            let mut catalog = seed();
            catalog.products[0].name = bad;
            assert!(validate(&mut catalog, &[]).is_err());
        }
    }

    /// `BUTTON_ARTS` muss exakt `auto` plus den Illustrationsschlüsseln der
    /// Oberfläche (`BUTTON_ART_KEYS`) und der CHECK-Liste der Migration entsprechen.
    #[test]
    fn button_arts_match_frontend_illustrations_and_migration() {
        fn quoted(text: &str) -> Vec<String> {
            text.split('\'')
                .skip(1)
                .step_by(2)
                .map(str::to_owned)
                .collect()
        }
        // `KNOWN` in productArt.ts wird aus dieser Liste gebildet.
        let source = include_str!("../../app/domain/catalog.ts");
        let start = source
            .find("export const BUTTON_ART_KEYS = [")
            .expect("BUTTON_ART_KEYS fehlt");
        let block = &source[start..];
        let block = &block[..block.find("] as const").expect("Listenende fehlt")];
        let mut expected = vec!["auto".to_string()];
        expected.extend(quoted(block));
        assert_eq!(expected.len(), 17);
        assert_eq!(BUTTON_ARTS.to_vec(), expected);

        let migration = include_str!("../migrations/0010_button_art.sql");
        let check = &migration[migration.find("IN (").unwrap()..];
        assert_eq!(quoted(check), expected);
        for art in BUTTON_ARTS {
            let mut catalog = seed();
            catalog.products[0].button_art = art.into();
            validate(&mut catalog, &[]).unwrap();
        }
    }

    #[test]
    fn seed_matches_embedded_catalog_with_defaults() {
        let mut seed = seed();
        validate(&mut seed, &[]).unwrap();
        assert_eq!(seed.categories.len(), 3);
        let bread = seed
            .products
            .iter()
            .find(|p| p.product_id == "kornspitz")
            .unwrap();
        assert_eq!((bread.vat_rate, bread.vat_rate_with_extras), (49, 100));
        for product in seed.products.iter().filter(|p| p.product_id != "kornspitz") {
            assert_eq!(product.vat_rate, product.vat_rate_with_extras);
            assert!(product.visible && !product.archived);
            assert_eq!(
                (
                    product.button_label.as_str(),
                    product.button_color.as_str(),
                    product.button_art.as_str()
                ),
                ("", "auto", "auto")
            );
        }
        assert_eq!(legacy_vat_rate("ayran"), 100);
        assert_eq!(legacy_vat_rate("unbekannt"), DEFAULT_VAT_RATE);
    }

    #[test]
    fn camel_case_json_and_defaults() {
        let json = serde_json::json!({
            "revision": 3,
            "categories": [{ "id": "speisen", "label": "  Speisen " }],
            "products": [{
                "productId": "neu", "name": "Neu", "unitPriceCents": 300,
                "categoryId": "speisen", "vatRate": 4.9
            }]
        });
        let mut catalog: Catalog = serde_json::from_value(json).unwrap();
        validate(&mut catalog, &[]).unwrap();
        assert_eq!(catalog.categories[0].label, "Speisen");
        let out = serde_json::to_value(&catalog).unwrap();
        let product = &out["products"][0];
        assert_eq!(product["vatRate"], serde_json::json!(4.9));
        assert_eq!(product["vatRateWithExtras"], serde_json::json!(4.9));
        assert_eq!(product["buttonColor"], "auto");
        assert_eq!(product["buttonArt"], "auto");
        assert_eq!(product["buttonLabel"], "");
        assert_eq!(product["visible"], true);
        assert_eq!(product["archived"], false);
        assert_eq!(product["extras"], serde_json::json!([]));
    }

    #[test]
    fn rejects_invalid_configurations_with_german_messages() {
        let base = seed();
        let existing: Vec<String> = base.products.iter().map(|p| p.product_id.clone()).collect();
        type Mutation = Box<dyn Fn(&mut Catalog)>;
        let cases: Vec<(Mutation, &str)> = vec![
            (
                Box::new(|c| c.categories.clear()),
                "Mindestens eine Kategorie",
            ),
            (
                Box::new(|c| c.categories[1].id = "speisen".into()),
                "mehrfach vergeben",
            ),
            (
                Box::new(|c| c.categories[0].label = "\u{200b} ".into()),
                "sichtbaren Text",
            ),
            (
                Box::new(|c| c.categories[0].id = " lead".into()),
                "Die ID ist ungültig",
            ),
            (
                Box::new(|c| c.products[1].product_id = c.products[0].product_id.clone()),
                "mehrfach vergeben",
            ),
            (
                Box::new(|c| c.products[0].name = "\u{2800}".into()),
                "sichtbaren Text",
            ),
            (
                Box::new(|c| c.products[0].name = "A\nB".into()),
                "Steuerzeichen",
            ),
            (
                Box::new(|c| c.products[0].name = "ä".repeat(101)),
                "höchstens 200 Byte",
            ),
            (
                Box::new(|c| c.products[0].unit_price_cents = 0),
                "Preis muss zwischen",
            ),
            (
                Box::new(|c| c.products[0].unit_price_cents = 100_000_001),
                "1.000.000,00 €",
            ),
            (
                Box::new(|c| c.products[0].category_id = "fehlt".into()),
                "existiert nicht",
            ),
            (
                Box::new(|c| c.products[0].vat_rate = 130),
                "4,9 %, 10 % oder 20 %",
            ),
            (
                Box::new(|c| c.products[0].vat_rate_with_extras = 0),
                "4,9 %, 10 % oder 20 %",
            ),
            (
                Box::new(|c| c.products[0].button_color = "red".into()),
                "Tastenfarbe",
            ),
            (
                Box::new(|c| c.products[0].button_art = "pizza".into()),
                "Tastensymbol „pizza“",
            ),
            (
                Box::new(|c| c.products[0].button_art = "monogram".into()),
                "Tastensymbol",
            ),
            (
                Box::new(|c| c.products[0].button_art = "Cola".into()),
                "Tastensymbol",
            ),
            (
                Box::new(|c| c.products[0].button_art = String::new()),
                "Tastensymbol",
            ),
            (
                Box::new(|c| c.products[0].button_label = "\u{feff}".into()),
                "Tastenbeschriftung muss sichtbaren",
            ),
            (
                Box::new(|c| c.products[0].extras[1].id = c.products[0].extras[0].id.clone()),
                "Extra-ID",
            ),
            (
                Box::new(|c| c.products[0].extras[0].price_cents = -1),
                "Extra",
            ),
            (
                Box::new(|c| c.products[0].extras[0].name = " ".into()),
                "sichtbaren Text",
            ),
            (
                Box::new(|c| {
                    c.products.remove(0);
                }),
                "nur archiviert",
            ),
        ];
        for (mutate, expected) in cases {
            let mut catalog = base.clone();
            mutate(&mut catalog);
            let error = validate(&mut catalog, &existing).unwrap_err();
            assert!(error.contains(expected), "{error} / {expected}");
        }
        let mut archived = base.clone();
        archived.products[0].archived = true;
        validate(&mut archived, &existing).unwrap();
        assert_eq!(euro(12_345_678), "123.456,78 €");
    }
}
