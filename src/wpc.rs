use crate::common::{
    extract_dot_value, extract_named_section, first_capture, normalize_whitespace,
    parse_lat_lon_polygon, parse_valid_range,
};
use crate::product::NwwsProduct;
use chrono::{DateTime, Datelike, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FlashFloodRisk {
    Unlikely,
    Possible,
    Likely,
    Unknown,
}

impl FlashFloodRisk {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unlikely => "unlikely",
            Self::Possible => "possible",
            Self::Likely => "likely",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WpcMpd {
    pub id: String,
    pub number: u32,
    pub issued_at: DateTime<Utc>,
    pub valid_from: DateTime<Utc>,
    pub valid_until: Option<DateTime<Utc>>,
    pub areas_affected: String,
    pub concerning: String,
    pub flash_flood_risk: FlashFloodRisk,
    pub summary: String,
    pub discussion: String,
    pub forecaster: String,
    pub wfos: Vec<String>,
    pub rfcs: Vec<String>,
    pub geometry: Value,
    pub source: String,
    pub raw_product: String,
}

impl WpcMpd {
    pub fn dedup_key(&self) -> String {
        format!(
            "wpc-mpd:{}:{}:{}",
            self.issued_at.year(),
            self.number,
            self.issued_at.to_rfc3339()
        )
    }

    pub fn event_payload(&self) -> Value {
        json!({
            "action": "upsert",
            "id": self.id,
            "number": self.number,
            "issuedAt": self.issued_at,
            "validFrom": self.valid_from,
            "validUntil": self.valid_until,
            "areasAffected": self.areas_affected,
            "concerning": self.concerning,
            "flashFloodRisk": self.flash_flood_risk.as_str(),
            "summary": self.summary,
            "discussion": self.discussion,
            "forecaster": self.forecaster,
            "wfos": self.wfos,
            "rfcs": self.rfcs,
            "geometry": self.geometry,
            "source": self.source,
            "rawProduct": self.raw_product,
            "dedupKey": self.dedup_key(),
        })
    }
}

pub fn parse_flash_flood_risk(text: &str) -> FlashFloodRisk {
    let upper = normalize_whitespace(text).to_uppercase();
    if upper.contains("FLASH FLOODING LIKELY") {
        FlashFloodRisk::Likely
    } else if upper.contains("FLASH FLOODING POSSIBLE") {
        FlashFloodRisk::Possible
    } else if upper.contains("FLASH FLOODING UNLIKELY") {
        FlashFloodRisk::Unlikely
    } else {
        FlashFloodRisk::Unknown
    }
}

fn parse_code_list(text: &str, label: &str) -> Vec<String> {
    let label_pattern = regex::escape(label);
    let line_pattern = format!(r"(?im)^\s*{}\.\.\.\s*([^\r\n]+)", label_pattern);
    let raw = first_capture(text, &line_pattern)
        .or_else(|| {
            extract_named_section(
                text,
                label,
                &["LAT...LON", "SUMMARY", "DISCUSSION", "FORECASTER"],
            )
        })
        .unwrap_or_default();
    raw.replace("...", " ")
        .split([',', ' ', ';', '-'])
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_uppercase)
        .filter(|value| value.len() >= 3 && value.len() <= 5)
        .filter(|value| value.chars().all(|c| c.is_ascii_alphanumeric()))
        .collect()
}

pub fn parse_wpc_mpd(product: &NwwsProduct, reference: DateTime<Utc>) -> Option<WpcMpd> {
    let upper = product.text.to_uppercase();
    if product.awips_id != "FFGMPD"
        || (!upper.contains("AWUS01 KWNH") && !upper.contains("MESOSCALE PRECIPITATION DISCUSSION"))
    {
        return None;
    }
    let issued_at = product.issue_time(reference)?;
    let number = first_capture(
        &product.text,
        r"(?i)MESOSCALE PRECIPITATION DISCUSSION\s+(\d{1,4})",
    )?
    .parse::<u32>()
    .ok()?;
    let (valid_from, valid_until) = parse_valid_range(&product.text, issued_at);
    let summary = extract_named_section(
        &product.text,
        "SUMMARY...",
        &["DISCUSSION...", "LAT...LON", "ATTN...WFO"],
    )
    .or_else(|| {
        extract_named_section(
            &product.text,
            "SUMMARY.",
            &["DISCUSSION", "LAT...LON", "ATTN...WFO"],
        )
    })
    .unwrap_or_default();
    let discussion = extract_named_section(
        &product.text,
        "DISCUSSION...",
        &["LAT...LON", "ATTN...WFO", "ATTN...RFC", "FORECASTER"],
    )
    .or_else(|| {
        extract_named_section(
            &product.text,
            "DISCUSSION.",
            &["LAT...LON", "ATTN...WFO", "ATTN...RFC", "FORECASTER"],
        )
    })
    .unwrap_or_default();
    let forecaster = first_capture(
        &product.text,
        r"(?im)^\s*(?:FORECASTER\.\.\.|FORECASTER:)\s*([A-Z][A-Z '-]+)\s*$",
    )
    .or_else(|| first_capture(&product.text, r"(?im)^\s*\.\.\.([A-Z][A-Z '-]+)\.\.\.\s*$"))
    .unwrap_or_default();
    Some(WpcMpd {
        id: format!("WPC-MPD-{}-{number:04}", issued_at.year()),
        number,
        issued_at,
        valid_from: valid_from.unwrap_or(issued_at),
        valid_until,
        areas_affected: extract_dot_value(&product.text, "AREAS AFFECTED").unwrap_or_default(),
        concerning: extract_dot_value(&product.text, "CONCERNING").unwrap_or_default(),
        flash_flood_risk: parse_flash_flood_risk(&product.text),
        summary,
        discussion,
        forecaster,
        wfos: parse_code_list(&product.text, "ATTN...WFO"),
        rfcs: parse_code_list(&product.text, "ATTN...RFC"),
        geometry: parse_lat_lon_polygon(&product.text).unwrap_or(Value::Null),
        source: "nwws".to_string(),
        raw_product: product.text.clone(),
    })
}
