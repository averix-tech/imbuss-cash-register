use crate::store::SaleLine;
use serde::Deserialize;
use std::collections::HashSet;
use std::sync::LazyLock;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Product {
    product_id: String,
    name: String,
    unit_price_cents: i64,
}

// Die Oberfläche und das Tauri-Kommando verwenden denselben eingebetteten Demokatalog.
static PRODUCTS: LazyLock<Vec<Product>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../app/domain/products.json"))
        .expect("Ungültiger Demokatalog")
});

pub fn check_lines(lines: &[SaleLine]) -> Result<(), String> {
    let mut seen = HashSet::new();
    for line in lines {
        if !seen.insert(&line.product_id)
            || !PRODUCTS.iter().any(|product| {
                product.product_id == line.product_id
                    && product.name == line.name
                    && product.unit_price_cents == line.unit_price_cents
            })
        {
            return Err("Die Bestellung stimmt nicht mit dem Artikelsortiment überein.".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_changed_prices_names_and_duplicate_products() {
        let mut lines: Vec<_> = PRODUCTS
            .iter()
            .map(|p| SaleLine {
                product_id: p.product_id.clone(),
                name: p.name.clone(),
                unit_price_cents: p.unit_price_cents,
                quantity: 1,
            })
            .collect();
        check_lines(&lines).unwrap();
        lines.push(lines[0].clone());
        assert!(check_lines(&lines).is_err());
        lines.pop();
        lines[0].unit_price_cents += 1;
        assert!(check_lines(&lines).is_err());
        lines[0].unit_price_cents -= 1;
        lines[0].name.push('!');
        assert!(check_lines(&lines).is_err());
    }
}
