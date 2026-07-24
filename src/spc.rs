use crate::common::{
    extract_dot_value, extract_named_section, first_capture, normalize_whitespace,
    parse_lat_lon_polygon, parse_valid_range,
};
use crate::product::{NwwsProduct, OutlookDay};
use chrono::{DateTime, Datelike, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SpcMcd {
    pub id: String,
    pub number: u32,
    pub issued_at: DateTime<Utc>,
    pub valid_from: DateTime<Utc>,
    pub valid_until: Option<DateTime<Utc>>,
    pub areas_affected: String,
    pub concerning: String,
    pub summary: String,
    pub discussion: String,
    pub watch_probability: Option<u8>,
    pub watch_type: Option<String>,
    pub maximum_hail: Option<String>,
    pub maximum_wind: Option<String>,
    pub referenced_watch_number: Option<u32>,
    pub geometry: Value,
    pub source: String,
    pub raw_product: String,
}

impl SpcMcd {
    pub fn dedup_key(&self) -> String {
        format!(
            "spc-mcd:{}:{}:{}",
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
            "summary": self.summary,
            "discussion": self.discussion,
            "watchProbability": self.watch_probability,
            "watchType": self.watch_type,
            "maximumHail": self.maximum_hail,
            "maximumWind": self.maximum_wind,
            "referencedWatchNumber": self.referenced_watch_number,
            "geometry": self.geometry,
            "source": self.source,
            "rawProduct": self.raw_product,
            "dedupKey": self.dedup_key(),
        })
    }
}

pub fn parse_spc_mcd(product: &NwwsProduct, reference: DateTime<Utc>) -> Option<SpcMcd> {
    let text = &product.text;
    let issued_at = product.issue_time(reference)?;
    let number = first_capture(text, r"(?i)\b(?:MESOSCALE DISCUSSION|MCD)\s+(\d{1,4})\b")?
        .parse::<u32>()
        .ok()?;
    let (valid_from, valid_until) = parse_valid_range(text, issued_at);
    let watch_probability = first_capture(
        text,
        r"(?i)(?:PROBABILITY OF WATCH ISSUANCE|WATCH PROBABILITY)\s*\.\.\.?\s*(\d{1,3})\s*(?:PERCENT|%)",
    )
    .and_then(|value| value.parse::<u8>().ok())
    .filter(|value| *value <= 100);
    let upper = normalize_whitespace(text).to_uppercase();
    let watch_type = if upper.contains("TORNADO WATCH") {
        Some("tornado".to_string())
    } else if upper.contains("SEVERE THUNDERSTORM WATCH") {
        Some("severe-thunderstorm".to_string())
    } else {
        None
    };
    let referenced_watch_number =
        first_capture(text, r"(?i)\b(?:WATCH|WW)\s+(?:NUMBER\s+)?(\d{1,4})\b")
            .and_then(|value| value.parse::<u32>().ok());
    let summary = extract_named_section(text, "SUMMARY...", &["DISCUSSION...", "LAT...LON"])
        .or_else(|| extract_named_section(text, "SUMMARY.", &["DISCUSSION", "LAT...LON"]))
        .unwrap_or_default();
    let discussion = extract_named_section(text, "DISCUSSION...", &["LAT...LON"])
        .or_else(|| extract_named_section(text, "DISCUSSION.", &["LAT...LON"]))
        .unwrap_or_default();
    Some(SpcMcd {
        id: format!("SPC-MCD-{}-{number:04}", issued_at.year()),
        number,
        issued_at,
        valid_from: valid_from.unwrap_or(issued_at),
        valid_until,
        areas_affected: extract_dot_value(text, "AREAS AFFECTED").unwrap_or_default(),
        concerning: extract_dot_value(text, "CONCERNING").unwrap_or_default(),
        summary,
        discussion,
        watch_probability,
        watch_type,
        maximum_hail: extract_dot_value(text, "MAXIMUM HAIL SIZE")
            .or_else(|| extract_dot_value(text, "MAX HAIL SIZE")),
        maximum_wind: extract_dot_value(text, "MAXIMUM WIND GUST")
            .or_else(|| extract_dot_value(text, "MAX WIND GUST")),
        referenced_watch_number,
        geometry: parse_lat_lon_polygon(text).unwrap_or(Value::Null),
        source: "nwws".to_string(),
        raw_product: text.clone(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SpcOutlookRefresh {
    pub id: String,
    pub day: OutlookDay,
    pub awips_id: String,
    pub issued_at: DateTime<Utc>,
    pub product_id: String,
    pub force_refresh: bool,
    pub retry_delays_seconds: Vec<u64>,
}

impl SpcOutlookRefresh {
    pub fn dedup_key(&self) -> String {
        format!(
            "spc-outlook:{}:{}:{}",
            self.day.as_str(),
            self.issued_at.to_rfc3339(),
            self.product_id
        )
    }

    pub fn event_payload(&self) -> Value {
        json!({
            "action": "refresh",
            "id": self.id,
            "day": self.day.as_str(),
            "awipsId": self.awips_id,
            "issuedAt": self.issued_at,
            "productId": self.product_id,
            "forceRefresh": self.force_refresh,
            "retryDelaysSeconds": self.retry_delays_seconds,
            "source": "nwws",
            "dedupKey": self.dedup_key(),
        })
    }
}

pub fn parse_spc_outlook_refresh(
    product: &NwwsProduct,
    day: OutlookDay,
    reference: DateTime<Utc>,
) -> Option<SpcOutlookRefresh> {
    let issued_at = product.issue_time(reference)?;
    let product_id = if product.product_id.is_empty() {
        format!("{}:{}", product.awips_id, issued_at.to_rfc3339())
    } else {
        product.product_id.clone()
    };
    Some(SpcOutlookRefresh {
        id: format!("SPC-OUTLOOK-{}-{}", day.as_str(), issued_at.timestamp()),
        day,
        awips_id: product.awips_id.clone(),
        issued_at,
        product_id,
        force_refresh: true,
        retry_delays_seconds: vec![0, 3, 10, 30],
    })
}

pub fn parse_percent(text: &str, pattern: &str) -> Option<u8> {
    Regex::new(pattern)
        .ok()?
        .captures(text)?
        .get(1)?
        .as_str()
        .parse::<u8>()
        .ok()
        .filter(|value| *value <= 100)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SpcOutlookPoints {
    pub id: String,
    pub day: OutlookDay,
    pub awips_id: String,
    pub ttaaii: String,
    pub issued_at: DateTime<Utc>,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_until: Option<DateTime<Utc>>,
    pub features: Vec<OutlookPointsFeature>,
    pub source: String,
    pub raw_product: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OutlookPointsFeature {
    pub geometry: Value,
    pub properties: OutlookPointsProperties,
}

impl OutlookPointsFeature {
    pub fn event_payload(&self) -> Value {
        json!({
            "geometry": self.geometry,
            "properties": self.properties,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OutlookPointsProperties {
    pub product_family: String,
    pub forecast_day: String,
    pub section: String,
    pub contour: String,
    pub awips_id: String,
    pub ttaaii: String,
    pub issued: Option<DateTime<Utc>>,
    pub valid_start: Option<DateTime<Utc>>,
    pub valid_end: Option<DateTime<Utc>>,
    pub ring_index: usize,
    pub source: String,
}

impl SpcOutlookPoints {
    pub fn dedup_key(&self) -> String {
        format!(
            "spc-outlook-points:{}:{}:{}",
            self.day.as_str(),
            self.issued_at.to_rfc3339(),
            self.awips_id
        )
    }

    pub fn event_payload(&self) -> Value {
        json!({
            "action": "upsert",
            "id": self.id,
            "day": self.day.as_str(),
            "awipsId": self.awips_id,
            "ttaaii": self.ttaaii,
            "issuedAt": self.issued_at,
            "validFrom": self.valid_from,
            "validUntil": self.valid_until,
            "features": self.features,
            "source": self.source,
            "rawProduct": self.raw_product,
            "dedupKey": self.dedup_key(),
        })
    }
}

fn parse_packed_coord(token: &str) -> Option<(f64, f64)> {
    if token.len() != 8 || !token.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let lat_raw = token[0..4].parse::<f64>().ok()?;
    let lon_raw = token[4..8].parse::<f64>().ok()?;
    let lat = lat_raw / 100.0;
    let lon_hundredths = if lon_raw < 3000.0 {
        lon_raw + 10000.0
    } else {
        lon_raw
    };
    let lon = -(lon_hundredths / 100.0);
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    Some((lon, lat))
}

fn parse_points_section(
    text: &str,
    section_name: &str,
    _awips_id: &str,
    _ttaaii: &str,
    _issued_at: DateTime<Utc>,
    _valid_from: Option<DateTime<Utc>>,
    _valid_until: Option<DateTime<Utc>>,
) -> Vec<OutlookPointsFeature> {
    let mut features = Vec::new();
    let upper = text.to_uppercase();
    let section_marker = format!("{}...", section_name.to_uppercase());
    let start_pos = upper.find(&section_marker);
    if start_pos.is_none() {
        return features;
    }
    let section_start = start_pos.unwrap() + section_marker.len();
    let section_text = &text[section_start..];
    let lines: Vec<&str> = section_text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim();
        if line.is_empty() {
            i += 1;
            continue;
        }
        if line == "&&" {
            break;
        }
        let upper_line = line.to_uppercase();
        if upper_line.starts_with("...") {
            i += 1;
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.is_empty() {
            i += 1;
            continue;
        }
        let contour_label = parts[0].to_string();
        let mut contour_line_idx = i;
        let mut ring_coords: Vec<(f64, f64)> = Vec::new();
        let mut rings: Vec<Vec<(f64, f64)>> = Vec::new();
        loop {
            if contour_line_idx >= lines.len() {
                break;
            }
            let current_line = lines[contour_line_idx].trim();
            if current_line.is_empty() {
                contour_line_idx += 1;
                continue;
            }
            if current_line == "&&" {
                break;
            }
            let upper_current = current_line.to_uppercase();
            if upper_current.starts_with("...") {
                contour_line_idx += 1;
                continue;
            }
            let tokens: Vec<&str> = current_line.split_whitespace().collect();
            if tokens.is_empty() {
                contour_line_idx += 1;
                continue;
            }
            let first_token = tokens[0];
            if first_token == contour_label {
                let coord_tokens = &tokens[1..];
                for token in coord_tokens {
                    if *token == "99999999" {
                        if ring_coords.len() >= 3 {
                            rings.push(ring_coords.clone());
                        }
                        ring_coords.clear();
                        continue;
                    }
                    if let Some((lon, lat)) = parse_packed_coord(token) {
                        ring_coords.push((lon, lat));
                    }
                }
            } else if current_line.starts_with(' ') || current_line.starts_with('\t') {
                let coord_tokens = tokens;
                for token in coord_tokens {
                    if token == "99999999" {
                        if ring_coords.len() >= 3 {
                            rings.push(ring_coords.clone());
                        }
                        ring_coords.clear();
                        continue;
                    }
                    if let Some((lon, lat)) = parse_packed_coord(token) {
                        ring_coords.push((lon, lat));
                    }
                }
            } else {
                break;
            }
            contour_line_idx += 1;
        }
        if ring_coords.len() >= 3 {
            rings.push(ring_coords);
        }
        for (ring_idx, ring) in rings.into_iter().enumerate() {
            let mut unique_coords = Vec::new();
            for coord in ring {
                if unique_coords.is_empty() || unique_coords.last() != Some(&coord) {
                    unique_coords.push(coord);
                }
            }
            if unique_coords.len() < 3 {
                continue;
            }
            let mut geo_ring: Vec<Value> = unique_coords
                .iter()
                .map(|(lon, lat)| json!([lon, lat]))
                .collect();
            if geo_ring.first() != geo_ring.last() {
                geo_ring.push(geo_ring.first().unwrap().clone());
            }
            if geo_ring.len() < 4 {
                continue;
            }
            let geometry = json!({
                "type": "Polygon",
                "coordinates": [geo_ring]
            });
            let properties = OutlookPointsProperties {
                product_family: "spc-convective-outlook".to_string(),
                forecast_day: "".to_string(),
                section: "".to_string(),
                contour: contour_label.clone(),
                awips_id: "".to_string(),
                ttaaii: "".to_string(),
                issued: None,
                valid_start: None,
                valid_end: None,
                ring_index: ring_idx,
                source: "nwws".to_string(),
            };
            features.push(OutlookPointsFeature {
                geometry,
                properties,
            });
        }
        i = contour_line_idx;
    }
    features
}

fn parse_points_day_section(
    text: &str,
    day_label: &str,
    awips_id: &str,
    ttaaii: &str,
    issued_at: DateTime<Utc>,
    valid_from: Option<DateTime<Utc>>,
    valid_until: Option<DateTime<Utc>>,
) -> Vec<OutlookPointsFeature> {
    let mut all_features = Vec::new();
    let upper = text.to_uppercase();
    let day_marker = format!("OUTLOOK POINTS DAY {}", day_label);
    let day_pos = upper.find(&day_marker);
    if day_pos.is_none() {
        return all_features;
    }
    let day_start = day_pos.unwrap() + day_marker.len();
    let day_text = &text[day_start..];
    let end_markers = ["OUTLOOK POINTS DAY", "SEVERE WEATHER OUTLOOK POINTS", "&&"];
    let mut day_end = day_text.len();
    for marker in end_markers {
        if let Some(pos) = day_text.to_uppercase().find(marker) {
            if pos > 0 {
                day_end = day_text.len().min(pos);
                break;
            }
        }
    }
    let day_section = &day_text[..day_end];
    let _prob_section = format!("... PROBABILISTIC OUTLOOK POINTS DAY {}", day_label);
    let _cat_section = format!("... CATEGORICAL OUTLOOK POINTS DAY {}", day_label);
    let mut features = parse_points_section(
        day_section,
        &format!("PROBABILISTIC OUTLOOK POINTS DAY {}", day_label),
        awips_id,
        ttaaii,
        issued_at,
        valid_from,
        valid_until,
    );
    for f in &mut features {
        f.properties.forecast_day = day_label.to_string();
        f.properties.section = "probabilistic".to_string();
        f.properties.awips_id = awips_id.to_string();
        f.properties.ttaaii = ttaaii.to_string();
        f.properties.issued = Some(issued_at);
        f.properties.valid_start = valid_from;
        f.properties.valid_end = valid_until;
    }
    all_features.extend(features);
    let _features = parse_points_section(
        day_section,
        &format!("CATEGORICAL OUTLOOK POINTS DAY {}", day_label),
        awips_id,
        ttaaii,
        issued_at,
        valid_from,
        valid_until,
    );
    for f in &mut all_features {
        f.properties.forecast_day = day_label.to_string();
        f.properties.section = "categorical".to_string();
    }
    all_features
}

pub fn parse_spc_outlook_points(
    product: &NwwsProduct,
    reference: DateTime<Utc>,
) -> Option<SpcOutlookPoints> {
    let text = &product.text;
    let issued_at = product.issue_time(reference)?;
    let (valid_from, valid_until) = crate::common::parse_valid_range(text, issued_at);
    let awips_id = product.awips_id.trim().to_uppercase();
    let ttaaii = product.ttaaii.trim().to_uppercase();
    let day = match awips_id.as_str() {
        "PTSDY1" => OutlookDay::Day1,
        "PTSDY2" => OutlookDay::Day2,
        "PTSDY3" => OutlookDay::Day3,
        "PTSD48" => OutlookDay::Day4_8,
        _ => return None,
    };
    let mut features = Vec::new();
    if day == OutlookDay::Day4_8 {
        let day_labels = ["4", "5", "6", "7", "8"];
        for day_label in day_labels {
            let mut day_features = parse_points_day_section(
                text,
                day_label,
                &awips_id,
                &ttaaii,
                issued_at,
                valid_from,
                valid_until,
            );
            for f in &mut day_features {
                f.properties.forecast_day = format!("DAY{}", day_label);
            }
            features.extend(day_features);
        }
    } else {
        let day_label = match day {
            OutlookDay::Day1 => "1",
            OutlookDay::Day2 => "2",
            OutlookDay::Day3 => "3",
            _ => return None,
        };
        features = parse_points_day_section(
            text,
            day_label,
            &awips_id,
            &ttaaii,
            issued_at,
            valid_from,
            valid_until,
        );
    }
    for (idx, f) in features.iter_mut().enumerate() {
        f.properties.ring_index = idx;
    }
    Some(SpcOutlookPoints {
        id: format!(
            "SPC-OUTLOOK-POINTS-{}-{}-{}",
            day.as_str(),
            issued_at.timestamp(),
            awips_id
        ),
        day,
        awips_id,
        ttaaii,
        issued_at,
        valid_from,
        valid_until,
        features,
        source: "nwws".to_string(),
        raw_product: text.clone(),
    })
}
