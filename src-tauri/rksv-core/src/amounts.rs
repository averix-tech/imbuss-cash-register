//! Betragsfelder des maschinenlesbaren Codes (Bruttobeträge in Cent).

use serde::{Deserialize, Serialize};

use crate::error::{Result, RksvError};

/// Bruttobetrag eines Steuersatzes, analog zu `VatBreakdown` der Kasse
/// (Steuersatz in Promille, z. B. 200 = 20 %, 49 = 4,9 %).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RateGross {
    pub vat_permille: i64,
    pub gross_cents: i64,
}

/// Die fünf RKSV-Betragsfelder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaxBucket {
    /// Betrag-Satz-Normal (20 %)
    Normal,
    /// Betrag-Satz-Ermaessigt-1 (10 %)
    Reduced1,
    /// Betrag-Satz-Ermaessigt-2 (13 %)
    Reduced2,
    /// Betrag-Satz-Null (0 %)
    Zero,
    /// Betrag-Satz-Besonders (19 % sowie seit 1. 7. 2026 4,9 %)
    Special,
}

/// Ordnet einen Steuersatz in Promille dem RKSV-Betragsfeld zu.
pub fn bucket_for_permille(vat_permille: i64) -> Result<TaxBucket> {
    match vat_permille {
        200 => Ok(TaxBucket::Normal),
        100 => Ok(TaxBucket::Reduced1),
        130 => Ok(TaxBucket::Reduced2),
        0 => Ok(TaxBucket::Zero),
        190 | 49 => Ok(TaxBucket::Special),
        other => Err(RksvError::UnsupportedVatRate(other)),
    }
}

/// Bruttosummen je Betragsfeld in Cent; negative Werte (Retouren, Storno) sind erlaubt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaxSums {
    pub normal_cents: i64,
    pub reduced1_cents: i64,
    pub reduced2_cents: i64,
    pub zero_cents: i64,
    pub special_cents: i64,
}

impl TaxSums {
    pub const ZERO: TaxSums = TaxSums {
        normal_cents: 0,
        reduced1_cents: 0,
        reduced2_cents: 0,
        zero_cents: 0,
        special_cents: 0,
    };

    /// Summiert Bruttobeträge je Steuersatz in die RKSV-Felder.
    pub fn from_rates<'a, I>(rates: I) -> Result<TaxSums>
    where
        I: IntoIterator<Item = &'a RateGross>,
    {
        let mut sums = TaxSums::ZERO;
        for rate in rates {
            let slot = match bucket_for_permille(rate.vat_permille)? {
                TaxBucket::Normal => &mut sums.normal_cents,
                TaxBucket::Reduced1 => &mut sums.reduced1_cents,
                TaxBucket::Reduced2 => &mut sums.reduced2_cents,
                TaxBucket::Zero => &mut sums.zero_cents,
                TaxBucket::Special => &mut sums.special_cents,
            };
            *slot = slot
                .checked_add(rate.gross_cents)
                .ok_or_else(|| RksvError::InvalidAmount("Summe zu groß".into()))?;
        }
        Ok(sums)
    }

    /// Felder in der Reihenfolge des maschinenlesbaren Codes.
    pub fn as_array(&self) -> [i64; 5] {
        [
            self.normal_cents,
            self.reduced1_cents,
            self.reduced2_cents,
            self.zero_cents,
            self.special_cents,
        ]
    }

    pub fn from_array(values: [i64; 5]) -> TaxSums {
        TaxSums {
            normal_cents: values[0],
            reduced1_cents: values[1],
            reduced2_cents: values[2],
            zero_cents: values[3],
            special_cents: values[4],
        }
    }

    pub fn is_zero(&self) -> bool {
        self.as_array().iter().all(|v| *v == 0)
    }

    /// Gesamtsumme für den Umsatzzähler.
    pub fn total(&self) -> Result<i64> {
        self.as_array()
            .iter()
            .try_fold(0i64, |acc, v| acc.checked_add(*v))
            .ok_or_else(|| RksvError::InvalidAmount("Summe zu groß".into()))
    }

    /// Gegenbuchung (z. B. für Storno eines Verkaufs).
    pub fn negated(&self) -> Result<TaxSums> {
        let mut out = [0i64; 5];
        for (slot, value) in out.iter_mut().zip(self.as_array()) {
            *slot = value
                .checked_neg()
                .ok_or_else(|| RksvError::InvalidAmount("Betrag nicht umkehrbar".into()))?;
        }
        Ok(TaxSums::from_array(out))
    }
}

/// Formatiert Cent als RKSV-Betrag („1234,56“, „-0,05“).
pub fn format_amount(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.unsigned_abs();
    format!("{sign}{},{:02}", abs / 100, abs % 100)
}

/// Liest einen RKSV-Betrag („-12,30“) streng mit genau zwei Nachkommastellen.
pub fn parse_amount(text: &str) -> Result<i64> {
    let bad = || RksvError::InvalidAmount(format!("„{text}“"));
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (euros, cents) = body.split_once(',').ok_or_else(bad)?;
    if euros.is_empty()
        || cents.len() != 2
        || !euros.bytes().all(|b| b.is_ascii_digit())
        || !cents.bytes().all(|b| b.is_ascii_digit())
        || (euros.len() > 1 && euros.starts_with('0'))
    {
        return Err(bad());
    }
    let euros: i64 = euros.parse().map_err(|_| bad())?;
    let cents: i64 = cents.parse().map_err(|_| bad())?;
    let value = euros
        .checked_mul(100)
        .and_then(|v| v.checked_add(cents))
        .ok_or_else(bad)?;
    Ok(if negative { -value } else { value })
}
