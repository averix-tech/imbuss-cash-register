#[cfg(test)]
use crate::store::LineExtra;
use crate::store::SaleLine;
use serde::Deserialize;
use std::sync::LazyLock;

pub(crate) const DEFAULT_VAT_RATE: i64 = 200;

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

fn default_vat_rate() -> i64 {
    DEFAULT_VAT_RATE
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProductExtra {
    id: String,
    name: String,
    price_cents: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Product {
    product_id: String,
    name: String,
    unit_price_cents: i64,
    #[serde(default = "default_vat_rate", with = "rate")]
    vat_rate: i64,
    #[serde(default)]
    extras: Vec<ProductExtra>,
}

#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct CatalogProduct {
    pub product_id: String,
    pub name: String,
    pub unit_price_cents: i64,
    pub vat_rate: i64,
    pub extras: Vec<LineExtra>,
}

// Die Oberfläche und das Tauri-Kommando verwenden denselben eingebetteten Demokatalog.
static PRODUCTS: LazyLock<Vec<Product>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../app/domain/products.json"))
        .expect("Ungültiger Demokatalog")
});

#[cfg(test)]
pub(crate) fn product(product_id: &str) -> Option<CatalogProduct> {
    PRODUCTS
        .iter()
        .find(|entry| entry.product_id == product_id)
        .map(|entry| CatalogProduct {
            product_id: entry.product_id.clone(),
            name: entry.name.clone(),
            unit_price_cents: entry.unit_price_cents,
            vat_rate: entry.vat_rate,
            extras: entry
                .extras
                .iter()
                .map(|extra| LineExtra {
                    id: extra.id.clone(),
                    name: extra.name.clone(),
                    price_cents: extra.price_cents,
                })
                .collect(),
        })
}

pub(crate) fn product_vat_rate(product_id: &str) -> Option<i64> {
    PRODUCTS
        .iter()
        .find(|entry| entry.product_id == product_id)
        .map(|entry| entry.vat_rate)
}

pub fn check_lines(lines: &[SaleLine]) -> Result<(), String> {
    for line in lines {
        let Some(entry) = PRODUCTS
            .iter()
            .find(|entry| entry.product_id == line.product_id)
        else {
            return Err("Die Bestellung stimmt nicht mit dem Artikelsortiment überein.".into());
        };
        if entry.name != line.name
            || entry.unit_price_cents != line.unit_price_cents
            || (if entry.vat_rate == 49 && !line.extras.is_empty() {
                100
            } else {
                entry.vat_rate
            }) != line.vat_rate
        {
            return Err("Die Bestellung stimmt nicht mit dem Artikelsortiment überein.".into());
        }
        for extra in &line.extras {
            let allowed = entry.extras.iter().any(|entry_extra| {
                entry_extra.id == extra.id
                    && entry_extra.name == extra.name
                    && entry_extra.price_cents == extra.price_cents
            });
            if !allowed {
                return Err("Die Bestellung enthält ein nicht zulässiges Extra.".into());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line_from_product(entry: &Product) -> SaleLine {
        SaleLine {
            line_id: format!("line-{}", entry.product_id),
            product_id: entry.product_id.clone(),
            name: entry.name.clone(),
            unit_price_cents: entry.unit_price_cents,
            quantity: 1,
            extras: Vec::new(),
            note: String::new(),
            vat_rate: entry.vat_rate,
        }
    }

    #[test]
    fn rejects_changed_prices_names_vat_and_unknown_extras() {
        let mut lines: Vec<_> = PRODUCTS.iter().map(line_from_product).collect();
        check_lines(&lines).unwrap();

        lines[0].unit_price_cents += 1;
        assert!(check_lines(&lines).is_err());
        lines[0].unit_price_cents -= 1;

        lines[0].name.push('!');
        assert!(check_lines(&lines).is_err());
        lines[0].name.pop();

        lines[0].vat_rate += 1;
        assert!(check_lines(&lines).is_err());
        lines[0].vat_rate -= 1;

        lines[0].extras.push(LineExtra {
            id: "unbekannt".into(),
            name: "Unbekannt".into(),
            price_cents: 100,
        });
        assert!(check_lines(&lines).is_err());
        lines[0].extras.clear();

        // Mehrere Positionen desselben Produkts sind mit eigener lineId erlaubt.
        let mut second = lines[0].clone();
        second.line_id = "second".into();
        lines.push(second);
        check_lines(&lines).unwrap();
    }

    #[test]
    fn accepts_configured_extras() {
        let entry = PRODUCTS
            .iter()
            .find(|entry| !entry.extras.is_empty())
            .or_else(|| PRODUCTS.first())
            .unwrap();
        if entry.extras.is_empty() {
            return;
        }
        let mut line = line_from_product(entry);
        let extra = &entry.extras[0];
        line.extras.push(LineExtra {
            id: extra.id.clone(),
            name: extra.name.clone(),
            price_cents: extra.price_cents,
        });
        check_lines(&[line]).unwrap();
    }
}
