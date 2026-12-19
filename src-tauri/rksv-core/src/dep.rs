//! Datenerfassungsprotokoll (DEP-Export nach Detailspezifikation) und Prüfung.

use std::collections::{HashMap, HashSet};

use p256::ecdsa::VerifyingKey;
use serde::{Deserialize, Serialize};

use crate::crypto::{
    b64std_decode, chain_value_of, decrypt_turnover, start_chain_value, verifying_key_from_der,
    AesKey,
};
use crate::error::{Result, RksvError};
use crate::receipt::{ParsedReceipt, TurnoverField};

/// Ein Beleg für den Export mit dem zum Zeitpunkt der Signatur verwendeten
/// Zertifikat (Base64-DER, leer im geschlossenen System) und Zertifikatskette.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepEntry {
    pub jws: String,
    #[serde(default)]
    pub certificate: String,
    #[serde(default)]
    pub ca_certificates: Vec<String>,
}

/// Belegegruppe des DEP-Exports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DepGroup {
    #[serde(rename = "Signaturzertifikat")]
    pub signing_certificate: String,
    #[serde(rename = "Zertifizierungsstellen")]
    pub ca_certificates: Vec<String>,
    #[serde(rename = "Belege-kompakt")]
    pub receipts: Vec<String>,
}

/// Gesamtes DEP-Exportformat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DepExport {
    #[serde(rename = "Belege-Gruppe")]
    pub groups: Vec<DepGroup>,
}

/// Fasst aufeinanderfolgende Belege mit gleichem Zertifikat zu Gruppen zusammen,
/// in der Reihenfolge ihrer Erstellung.
pub fn build_dep(entries: &[DepEntry]) -> Result<DepExport> {
    let mut groups: Vec<DepGroup> = Vec::new();
    for entry in entries {
        ParsedReceipt::from_jws(&entry.jws)?;
        match groups.last_mut() {
            Some(group)
                if group.signing_certificate == entry.certificate
                    && group.ca_certificates == entry.ca_certificates =>
            {
                group.receipts.push(entry.jws.clone());
            }
            _ => groups.push(DepGroup {
                signing_certificate: entry.certificate.clone(),
                ca_certificates: entry.ca_certificates.clone(),
                receipts: vec![entry.jws.clone()],
            }),
        }
    }
    Ok(DepExport { groups })
}

/// DEP als formatiertes JSON.
pub fn export_dep_json(entries: &[DepEntry]) -> Result<String> {
    serde_json::to_string_pretty(&build_dep(entries)?)
        .map_err(|e| RksvError::Dep(format!("JSON konnte nicht erzeugt werden: {e}")))
}

/// Prüfparameter. Ohne AES-Schlüssel entfällt die Umsatzzählerprüfung; ohne
/// Schlüssel für eine Seriennummer (und ohne Gruppenzertifikat) wird ein
/// signierter Beleg als nicht prüfbar gemeldet.
#[derive(Debug, Clone, Default)]
pub struct DepCheckOptions {
    pub aes_key: Option<AesKey>,
    /// Öffentliche Schlüssel je Zertifikat-Seriennummer bzw. Schlüssel-ID.
    pub verifying_keys: HashMap<String, VerifyingKey>,
    /// `true`, wenn das DEP vollständig ab dem Startbeleg vorliegt.
    pub expect_start_receipt: bool,
}

/// Einzelner Befund der Prüfung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepIssue {
    /// Laufende Position im DEP (0-basiert), `None` für globale Befunde.
    pub position: Option<usize>,
    pub receipt_number: Option<String>,
    pub message: String,
}

/// Ergebnis der Strukturprüfung, Signatur- und Kettenprüfung.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepReport {
    pub receipt_count: usize,
    pub signed_count: usize,
    pub outage_count: usize,
    pub training_count: usize,
    pub storno_count: usize,
    /// Umsatzzähler nach dem letzten Beleg (aus den Beträgen berechnet).
    pub final_turnover_cents: Option<i64>,
    pub issues: Vec<DepIssue>,
}

impl DepReport {
    pub fn is_valid(&self) -> bool {
        self.issues.is_empty()
    }
}

/// Prüft ein DEP (JSON-Text) auf Struktur, Formate, Verkettung, Belegnummern,
/// zeitliche Reihenfolge, Umsatzzähler, Ausfallabfolge und Signaturen.
pub fn validate_dep(json: &str, options: &DepCheckOptions) -> DepReport {
    let mut report = DepReport::default();
    let export: DepExport = match serde_json::from_str(json) {
        Ok(export) => export,
        Err(e) => {
            report.issues.push(DepIssue {
                position: None,
                receipt_number: None,
                message: format!("DEP-Struktur ungültig: {e}"),
            });
            return report;
        }
    };
    validate_export(&export, options, &mut report);
    report
}

struct Checker<'a> {
    options: &'a DepCheckOptions,
    report: &'a mut DepReport,
    cash_register_id: Option<String>,
    previous_jws: Option<String>,
    previous_time: Option<i64>,
    numbers: HashSet<String>,
    turnover: Option<i64>,
    in_outage: bool,
}

impl Checker<'_> {
    fn issue(&mut self, position: Option<usize>, number: Option<&str>, message: String) {
        self.report.issues.push(DepIssue {
            position,
            receipt_number: number.map(str::to_string),
            message,
        });
    }
}

fn validate_export(export: &DepExport, options: &DepCheckOptions, report: &mut DepReport) {
    let mut checker = Checker {
        options,
        report,
        cash_register_id: None,
        previous_jws: None,
        previous_time: None,
        numbers: HashSet::new(),
        turnover: if options.expect_start_receipt {
            Some(0)
        } else {
            None
        },
        in_outage: false,
    };
    if export.groups.iter().all(|g| g.receipts.is_empty()) {
        checker.issue(None, None, "DEP enthält keine Belege".into());
        return;
    }
    let mut position = 0usize;
    for group in &export.groups {
        let group_key = if group.signing_certificate.is_empty() {
            None
        } else {
            match b64std_decode(&group.signing_certificate)
                .ok_or(RksvError::InvalidPublicKey)
                .and_then(|der| verifying_key_from_der(&der))
            {
                Ok(key) => Some(key),
                Err(_) => {
                    checker.issue(
                        None,
                        None,
                        "Signaturzertifikat einer Belegegruppe ist nicht lesbar".into(),
                    );
                    None
                }
            }
        };
        for ca in &group.ca_certificates {
            if b64std_decode(ca).is_none() {
                checker.issue(
                    None,
                    None,
                    "Zertifizierungsstelle nicht Base64-kodiert".into(),
                );
            }
        }
        if group.receipts.is_empty() {
            checker.issue(None, None, "Leere Belegegruppe".into());
        }
        for jws in &group.receipts {
            check_receipt(&mut checker, position, jws, group_key.as_ref());
            position += 1;
        }
    }
    checker.report.receipt_count = position;
    checker.report.final_turnover_cents = checker.turnover;
}

fn check_receipt(c: &mut Checker<'_>, pos: usize, jws: &str, group_key: Option<&VerifyingKey>) {
    let receipt = match ParsedReceipt::from_jws(jws) {
        Ok(r) => r,
        Err(e) => {
            c.issue(Some(pos), None, e.to_string());
            c.previous_jws = Some(jws.to_string());
            return;
        }
    };
    let nr = receipt.receipt_number.clone();
    let nr = Some(nr.as_str());

    // Kassen-ID und Belegnummer
    match &c.cash_register_id {
        None => c.cash_register_id = Some(receipt.cash_register_id.clone()),
        Some(id) if *id != receipt.cash_register_id => {
            c.issue(Some(pos), nr, "Kassen-ID weicht vom ersten Beleg ab".into())
        }
        _ => {}
    }
    if !c.numbers.insert(receipt.receipt_number.clone()) {
        c.issue(Some(pos), nr, "Belegnummer mehrfach verwendet".into());
    }

    // Die doppelte Wiener Herbststunde hat zwei mögliche UTC-Zeitpunkte.
    // Wähle jeweils den frühesten noch chronologisch möglichen Zeitpunkt.
    let at = crate::vienna_unix_millis(&receipt.local_time)
        .ok()
        .and_then(|first| {
            [first, first + 3_600_000].into_iter().find(|&ms| {
                c.previous_time.is_none_or(|prev| ms >= prev)
                    && crate::vienna_local_time(ms).is_ok_and(|v| v == receipt.local_time)
            })
        });
    if let Some(ms) = at {
        c.previous_time = Some(ms);
    } else {
        c.issue(
            Some(pos),
            nr,
            "Belegzeit ungültig oder vor dem vorigen Beleg".into(),
        );
    }

    // Verkettung
    let is_start = pos == 0 && c.options.expect_start_receipt;
    let expected_chain = if is_start {
        Some(start_chain_value(&receipt.cash_register_id))
    } else {
        c.previous_jws.as_deref().map(chain_value_of)
    };
    if let Some(expected) = expected_chain {
        if expected != receipt.chain_value {
            c.issue(
                Some(pos),
                nr,
                "Verkettungswert passt nicht zum vorigen Beleg".into(),
            );
        }
    }
    if is_start {
        if !receipt.amounts.is_zero() || !matches!(receipt.turnover, TurnoverField::Encrypted(_)) {
            c.issue(Some(pos), nr, "Startbeleg muss ein Nullbeleg sein".into());
        }
        if receipt.is_outage() {
            c.issue(Some(pos), nr, "Startbeleg muss signiert sein".into());
        }
    }
    c.previous_jws = Some(jws.to_string());

    // Umsatzzähler
    let total = receipt.amounts.total().ok();
    match &receipt.turnover {
        TurnoverField::Training => c.report.training_count += 1,
        TurnoverField::Storno => {
            c.report.storno_count += 1;
            c.turnover = c.turnover.zip(total).and_then(|(t, s)| t.checked_add(s));
        }
        TurnoverField::Encrypted(enc) => {
            c.turnover = c.turnover.zip(total).and_then(|(t, s)| t.checked_add(s));
            if let Some(key) = &c.options.aes_key {
                match decrypt_turnover(key, &receipt.cash_register_id, &receipt.receipt_number, enc)
                {
                    Ok(value) => match c.turnover {
                        Some(expected) if expected != value => c.issue(
                            Some(pos),
                            nr,
                            format!(
                                "Umsatzzähler {value} Cent entspricht nicht der Summe {expected} Cent"
                            ),
                        ),
                        Some(_) => {}
                        // DEP-Ausschnitt: Zählerstand aus dem ersten Beleg übernehmen.
                        None => c.turnover = Some(value),
                    },
                    Err(e) => c.issue(Some(pos), nr, e.to_string()),
                }
            }
        }
    }

    // Signatur und Ausfallabfolge
    if receipt.is_outage() {
        c.report.outage_count += 1;
        c.in_outage = true;
        if receipt.amounts.is_zero() && matches!(receipt.turnover, TurnoverField::Encrypted(_)) {
            c.issue(
                Some(pos),
                nr,
                "Nullbeleg ohne Signatur (Sicherheitseinrichtung ausgefallen)".into(),
            );
        }
        return;
    }
    if c.in_outage {
        let is_null =
            receipt.amounts.is_zero() && matches!(receipt.turnover, TurnoverField::Encrypted(_));
        if !is_null {
            c.issue(
                Some(pos),
                nr,
                "Nach einem Ausfall fehlt der signierte Sammelbeleg".into(),
            );
        }
        c.in_outage = false;
    }
    let key = group_key.or_else(|| c.options.verifying_keys.get(&receipt.certificate_serial));
    match key {
        Some(key) if receipt.verify(key) => c.report.signed_count += 1,
        Some(_) => c.issue(Some(pos), nr, "Signatur ungültig".into()),
        None => c.issue(
            Some(pos),
            nr,
            format!(
                "Kein Schlüssel für „{}“ – Signatur nicht prüfbar",
                receipt.certificate_serial
            ),
        ),
    }
}
