use crate::common::{
    extract_dot_value, extract_named_section, first_capture, normalize_whitespace,
    parse_lat_lon_polygon, parse_ugc_codes, parse_valid_range, parse_vtec_time, stable_ugc_hash,
    unique_upper_tokens,
};
use crate::product::{NwwsProduct, WatchProductType};
use chrono::{DateTime, Datelike, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

const STATE_CODES: &[&str] = &[
    "AL", "AK", "AZ", "AR", "CA", "CO", "CT", "DE", "FL", "GA", "HI", "ID", "IL", "IN", "IA", "KS",
    "KY", "LA", "ME", "MD", "MA", "MI", "MN", "MS", "MO", "MT", "NE", "NV", "NH", "NJ", "NM", "NY",
    "NC", "ND", "OH", "OK", "OR", "PA", "RI", "SC", "SD", "TN", "TX", "UT", "VT", "VA", "WA", "WV",
    "WI", "WY", "DC",
];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum WatchType {
    Tornado,
    SevereThunderstorm,
    Unknown,
}

impl WatchType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tornado => "tornado",
            Self::SevereThunderstorm => "severe-thunderstorm",
            Self::Unknown => "unknown",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Tornado => "Tornado Watch",
            Self::SevereThunderstorm => "Severe Thunderstorm Watch",
            Self::Unknown => "Watch",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SpcWatchProduct {
    pub product_type: WatchProductType,
    pub watch_number: u32,
    pub year: i32,
    pub watch_type: WatchType,
    pub issued_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
    pub states: Vec<String>,
    pub areas: String,
    pub primary_threats: Vec<String>,
    pub maximum_hail: Option<String>,
    pub maximum_wind: Option<String>,
    pub tornado_wording: Option<String>,
    pub pds: bool,
    pub replacement_for_numbers: Vec<u32>,
    pub cancelled: bool,
    pub status_text: Option<String>,
    pub referenced_mcd: Option<u32>,
    pub probabilities: Map<String, Value>,
    pub geometry: Value,
    pub summary: String,
    pub source_product_id: String,
    pub raw_product: String,
}

impl SpcWatchProduct {
    pub fn id(&self) -> String {
        stable_watch_id(self.year, self.watch_number)
    }

    pub fn dedup_key(&self) -> String {
        let action = if self.cancelled {
            "cancelled"
        } else {
            "upsert"
        };
        format!(
            "spc-watch:{}:{}:{}:{}:{}",
            self.year,
            self.watch_number,
            self.product_type.as_str(),
            self.issued_at.to_rfc3339(),
            action
        )
    }
}

pub fn stable_watch_id(year: i32, watch_number: u32) -> String {
    format!("SPC-WATCH-{year}-{watch_number:04}")
}

pub fn detect_watch_type(text: &str) -> WatchType {
    let upper = normalize_whitespace(text).to_uppercase();
    if upper.contains("TORNADO WATCH") {
        WatchType::Tornado
    } else if upper.contains("SEVERE THUNDERSTORM WATCH") || upper.contains("SEVERE TSTM WATCH") {
        WatchType::SevereThunderstorm
    } else {
        WatchType::Unknown
    }
}

pub fn is_pds_watch(text: &str) -> bool {
    let upper = normalize_whitespace(text).to_uppercase();
    [
        "THIS IS A PARTICULARLY DANGEROUS SITUATION",
        "PARTICULARLY DANGEROUS SITUATION",
        "PDS TORNADO WATCH",
        "PDS SEVERE THUNDERSTORM WATCH",
    ]
    .iter()
    .any(|phrase| upper.contains(phrase))
}

pub fn parse_watch_number(text: &str) -> Option<u32> {
    for pattern in [
        r"(?i)\b(?:TORNADO|SEVERE THUNDERSTORM|SEVERE TSTM)?\s*WATCH\s+(?:NUMBER\s+)?(\d{1,4})\b",
        r"(?i)\bWW\s+(\d{1,4})\b",
        r"(?i)\bWATCH\s+#(\d{1,4})\b",
    ] {
        if let Some(value) = first_capture(text, pattern).and_then(|value| value.parse().ok()) {
            return Some(value);
        }
    }
    None
}

fn parse_watch_probabilities(text: &str) -> Map<String, Value> {
    let mut values = Map::new();
    let fields = [
        (
            "twoOrMoreTornadoes",
            r"(?i)PROB(?:ABILITY)? OF 2 OR MORE TORNADOES\s*:?\s*(\d{1,3})\s*%",
        ),
        (
            "oneOrMoreStrongTornadoes",
            r"(?i)PROB(?:ABILITY)? OF 1 OR MORE STRONG(?:\s*/F2-F5/)? TORNADOES\s*:?\s*(\d{1,3})\s*%",
        ),
        (
            "tenOrMoreSevereWindEvents",
            r"(?i)PROB(?:ABILITY)? OF 10 OR MORE SEVERE WIND EVENTS\s*:?\s*(\d{1,3})\s*%",
        ),
        (
            "oneOrMoreSignificantWindEvents",
            r"(?i)PROB(?:ABILITY)? OF 1 OR MORE WIND EVENTS\s*>=?\s*65 KNOTS\s*:?\s*(\d{1,3})\s*%",
        ),
        (
            "tenOrMoreSevereHailEvents",
            r"(?i)PROB(?:ABILITY)? OF 10 OR MORE SEVERE HAIL EVENTS\s*:?\s*(\d{1,3})\s*%",
        ),
        (
            "oneOrMoreSignificantHailEvents",
            r"(?i)PROB(?:ABILITY)? OF 1 OR MORE HAIL EVENTS\s*>=?\s*2 INCHES\s*:?\s*(\d{1,3})\s*%",
        ),
    ];
    for (key, pattern) in fields {
        if let Some(value) = first_capture(text, pattern).and_then(|value| value.parse::<u8>().ok())
        {
            if value <= 100 {
                values.insert(key.to_string(), json!(value));
            }
        }
    }
    values
}

fn parse_primary_threats(text: &str) -> Vec<String> {
    let block = extract_named_section(
        text,
        "PRIMARY THREATS INCLUDE",
        &["SUMMARY", "DISCUSSION", "PRECAUTIONARY", "LAT...LON", "&&"],
    )
    .unwrap_or_default();
    let mut values = Vec::new();
    for line in block
        .split(['*', ';'])
        .map(normalize_whitespace)
        .filter(|line| !line.is_empty())
    {
        if !values.contains(&line) {
            values.push(line);
        }
    }
    if values.is_empty() {
        for phrase in [
            "Several tornadoes and a few intense tornadoes likely",
            "Several tornadoes likely",
            "Scattered damaging winds likely",
            "Widespread damaging winds likely",
            "Large hail likely",
            "Very large hail likely",
        ] {
            if text.to_lowercase().contains(&phrase.to_lowercase()) {
                values.push(phrase.to_string());
            }
        }
    }
    values
}

fn parse_replacement_numbers(text: &str) -> Vec<u32> {
    let regex = Regex::new(
        r"(?i)REPLACES(?: A PORTION OF)?(?: TORNADO| SEVERE THUNDERSTORM)? WATCH(?: NUMBER)?\s+(\d{1,4})",
    )
    .expect("replacement regex");
    let mut values = BTreeSet::new();
    for captures in regex.captures_iter(text) {
        if let Ok(value) = captures[1].parse::<u32>() {
            values.insert(value);
        }
    }
    values.into_iter().collect()
}

fn parse_watch_status(text: &str) -> Option<String> {
    let upper = normalize_whitespace(text).to_uppercase();
    for phrase in [
        "ENTIRE WATCH REMAINS VALID",
        "PARTS OF THE WATCH REMAIN VALID",
        "WATCH WILL BE ALLOWED TO EXPIRE",
        "THREAT CONTINUES",
        "WATCH REMAINS IN EFFECT",
    ] {
        if upper.contains(phrase) {
            return Some(phrase.to_lowercase().replace('_', " "));
        }
    }
    None
}

pub fn parse_spc_watch_product(
    product: &NwwsProduct,
    product_type: WatchProductType,
    reference: DateTime<Utc>,
) -> Option<SpcWatchProduct> {
    let text = &product.text;
    let issued_at = product.issue_time(reference)?;
    let watch_number = parse_watch_number(text)?;
    let (_, expires_at) = parse_valid_range(text, issued_at);
    let normalized = normalize_whitespace(text).to_uppercase();
    let cancelled = normalized.contains("WATCH HAS BEEN CANCELLED")
        || normalized.contains("WATCH IS CANCELLED")
        || Regex::new(
            r"(?i)(?:WATCH(?: NUMBER)?\s+\d{1,4}\s+(?:IS|HAS BEEN)\s+CANCEL(?:LED)?|CANCELS?\s+(?:(?:TORNADO|SEVERE THUNDERSTORM)\s+)?WATCH(?: NUMBER)?\s+\d{1,4})",
        )
        .expect("watch cancellation regex")
        .is_match(text);
    let areas = extract_dot_value(text, "AREAS AFFECTED")
        .or_else(|| {
            extract_named_section(
                text,
                "PORTIONS OF",
                &["PRIMARY THREATS", "SUMMARY", "LAT...LON"],
            )
        })
        .unwrap_or_default();
    let state_context = if areas.is_empty() {
        text.as_str()
    } else {
        areas.as_str()
    };
    let states = unique_upper_tokens(state_context, STATE_CODES);
    let source_product_id = if product.product_id.is_empty() {
        format!("{}:{}", product.awips_id, issued_at.to_rfc3339())
    } else {
        product.product_id.clone()
    };
    Some(SpcWatchProduct {
        product_type,
        watch_number,
        year: issued_at.year(),
        watch_type: detect_watch_type(text),
        issued_at,
        expires_at,
        states,
        areas,
        primary_threats: parse_primary_threats(text),
        maximum_hail: extract_dot_value(text, "MAX HAIL SIZE")
            .or_else(|| first_capture(text, r"(?i)HAIL TO\s+([^\r\n.;]+)")),
        maximum_wind: extract_dot_value(text, "MAX WIND GUST")
            .or_else(|| first_capture(text, r"(?i)WIND GUSTS TO\s+([^\r\n.;]+)")),
        tornado_wording: extract_dot_value(text, "TORNADOES")
            .or_else(|| first_capture(text, r"(?i)(SEVERAL TORNADOES[^\r\n.]*)")),
        pds: is_pds_watch(text),
        replacement_for_numbers: parse_replacement_numbers(text),
        cancelled,
        status_text: parse_watch_status(text),
        referenced_mcd: first_capture(text, r"(?i)MESOSCALE DISCUSSION(?: NUMBER)?\s+(\d{1,4})")
            .and_then(|value| value.parse::<u32>().ok()),
        probabilities: parse_watch_probabilities(text),
        geometry: parse_lat_lon_polygon(text).unwrap_or(Value::Null),
        summary: extract_named_section(text, "SUMMARY", &["DISCUSSION", "LAT...LON"])
            .unwrap_or_default(),
        source_product_id,
        raw_product: text.clone(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WcnSegment {
    pub office: String,
    pub action: String,
    pub watch_number: u32,
    pub year: i32,
    pub watch_type: WatchType,
    pub issued_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
    pub ugcs: Vec<String>,
    pub vtec: String,
}

impl WcnSegment {
    pub fn watch_id(&self) -> String {
        stable_watch_id(self.year, self.watch_number)
    }

    pub fn dedup_key(&self) -> String {
        format!(
            "wcn:{}:{}:{}:{}:{}",
            self.office,
            self.watch_number,
            self.action,
            stable_ugc_hash(&self.ugcs),
            self.issued_at.to_rfc3339()
        )
    }
}

pub fn parse_wcn_segments(product: &NwwsProduct, reference: DateTime<Utc>) -> Vec<WcnSegment> {
    let fallback_issue = product.issue_time(reference).unwrap_or(reference);
    let vtec_re = Regex::new(
        r"(?i)/([OTEX])\.([A-Z]{3})\.([A-Z]{4})\.(TO|SV)\.A\.(\d{4})\.(\d{6}T\d{4})Z-(\d{6}T\d{4})Z/",
    )
    .expect("WCN VTEC regex");
    let mut segments = Vec::new();
    for block in product.text.split("$$") {
        let ugcs = parse_ugc_codes(block);
        for captures in vtec_re.captures_iter(block) {
            let issued_at = parse_vtec_time(&captures[6]).unwrap_or(fallback_issue);
            let expires_at = parse_vtec_time(&captures[7]);
            let watch_type = match captures[4].to_uppercase().as_str() {
                "TO" => WatchType::Tornado,
                "SV" => WatchType::SevereThunderstorm,
                _ => WatchType::Unknown,
            };
            let watch_number = captures[5].parse::<u32>().unwrap_or_default();
            if watch_number == 0 {
                continue;
            }
            segments.push(WcnSegment {
                office: captures[3].to_uppercase(),
                action: captures[2].to_uppercase(),
                watch_number,
                year: issued_at.year(),
                watch_type,
                issued_at,
                expires_at,
                ugcs: ugcs.clone(),
                vtec: captures
                    .get(0)
                    .map(|value| value.as_str().to_uppercase())
                    .unwrap_or_default(),
            });
        }
    }
    segments
}

fn watch_product_rank(product_type: WatchProductType) -> u8 {
    match product_type {
        WatchProductType::Sel => 6,
        WatchProductType::Wou | WatchProductType::Sev => 5,
        WatchProductType::Wwp => 4,
        WatchProductType::Wcn => 3,
        WatchProductType::Wwa => 2,
        WatchProductType::Saw => 1,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WatchRecord {
    pub id: String,
    pub watch_number: u32,
    pub year: i32,
    pub watch_type: WatchType,
    pub pds: bool,
    pub priority: String,
    pub display_label: String,
    pub issued_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
    pub status: String,
    pub geometry: Value,
    pub counties: Vec<String>,
    pub zones: Vec<String>,
    pub states: Vec<String>,
    pub areas: String,
    pub primary_threats: Vec<String>,
    pub maximum_hail: Option<String>,
    pub maximum_wind: Option<String>,
    pub tornado_wording: Option<String>,
    pub status_text: Option<String>,
    pub referenced_mcd: Option<u32>,
    pub probabilities: Map<String, Value>,
    pub replacement_for: Vec<String>,
    pub replaced_by: Option<String>,
    pub source_products: BTreeMap<String, String>,
    pub summary: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub office_ugcs: BTreeMap<String, BTreeSet<String>>,
    #[serde(default, skip_serializing)]
    pub metadata_rank: u8,
}

impl WatchRecord {
    fn skeleton(
        year: i32,
        watch_number: u32,
        watch_type: WatchType,
        issued_at: DateTime<Utc>,
    ) -> Self {
        Self {
            id: stable_watch_id(year, watch_number),
            watch_number,
            year,
            watch_type,
            pds: false,
            priority: "normal".to_string(),
            display_label: watch_type.label().to_string(),
            issued_at,
            expires_at: None,
            status: "active".to_string(),
            geometry: Value::Null,
            counties: Vec::new(),
            zones: Vec::new(),
            states: Vec::new(),
            areas: String::new(),
            primary_threats: Vec::new(),
            maximum_hail: None,
            maximum_wind: None,
            tornado_wording: None,
            status_text: None,
            referenced_mcd: None,
            probabilities: Map::new(),
            replacement_for: Vec::new(),
            replaced_by: None,
            source_products: BTreeMap::new(),
            summary: String::new(),
            office_ugcs: BTreeMap::new(),
            metadata_rank: 0,
        }
    }

    fn refresh_labels(&mut self) {
        self.priority = if self.pds { "pds" } else { "normal" }.to_string();
        self.display_label = if self.pds {
            format!("PDS {}", self.watch_type.label())
        } else {
            self.watch_type.label().to_string()
        };
    }

    fn rebuild_ugcs(&mut self) {
        let all: BTreeSet<String> = self
            .office_ugcs
            .values()
            .flat_map(|values| values.iter().cloned())
            .collect();
        self.counties = all
            .iter()
            .filter(|value| value.as_bytes().get(2) == Some(&b'C'))
            .cloned()
            .collect();
        self.zones = all
            .iter()
            .filter(|value| value.as_bytes().get(2) == Some(&b'Z'))
            .cloned()
            .collect();
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum WatchTransitionKind {
    Issued,
    Updated,
    PdsUpgraded,
    Status,
    AreasRemoved,
    Extended,
    Cancelled,
    Expired,
    Replaced,
    NoChange,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WatchTransition {
    pub kind: WatchTransitionKind,
    pub watch: WatchRecord,
    pub removed_ugcs: Vec<String>,
    pub old_watch_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WatchStore {
    records: HashMap<String, WatchRecord>,
}

impl WatchStore {
    pub fn records(&self) -> &HashMap<String, WatchRecord> {
        &self.records
    }

    pub fn get(&self, id: &str) -> Option<&WatchRecord> {
        self.records.get(id)
    }

    pub fn apply_watch_product(&mut self, parsed: SpcWatchProduct) -> WatchTransition {
        let id = parsed.id();
        let existed = self.records.contains_key(&id);
        let previous_pds = self
            .records
            .get(&id)
            .map(|watch| watch.pds)
            .unwrap_or(false);
        let previous_expiration = self.records.get(&id).and_then(|watch| watch.expires_at);
        let product_type = parsed.product_type;
        let product_rank = watch_product_rank(product_type);
        let cancelled = parsed.cancelled;
        let replacement_numbers = parsed.replacement_for_numbers.clone();

        {
            let record = self.records.entry(id.clone()).or_insert_with(|| {
                WatchRecord::skeleton(
                    parsed.year,
                    parsed.watch_number,
                    parsed.watch_type,
                    parsed.issued_at,
                )
            });
            let can_replace_metadata = product_rank >= record.metadata_rank;
            if parsed.watch_type != WatchType::Unknown
                && (record.watch_type == WatchType::Unknown || can_replace_metadata)
            {
                record.watch_type = parsed.watch_type;
            }
            if parsed.issued_at < record.issued_at {
                record.issued_at = parsed.issued_at;
            }
            if let Some(expires_at) = parsed.expires_at {
                if record
                    .expires_at
                    .map_or(true, |current| expires_at > current)
                {
                    record.expires_at = Some(expires_at);
                }
            }
            record.pds |= parsed.pds;
            if !parsed.geometry.is_null() && (record.geometry.is_null() || can_replace_metadata) {
                record.geometry = parsed.geometry.clone();
            }
            merge_unique(&mut record.states, parsed.states.clone());
            if record.primary_threats.is_empty() || can_replace_metadata {
                merge_unique(&mut record.primary_threats, parsed.primary_threats.clone());
            }
            if !parsed.areas.is_empty() && (record.areas.is_empty() || can_replace_metadata) {
                record.areas = parsed.areas.clone();
            }
            if !parsed.summary.is_empty() && (record.summary.is_empty() || can_replace_metadata) {
                record.summary = parsed.summary.clone();
            }
            if parsed.maximum_hail.is_some()
                && (record.maximum_hail.is_none() || can_replace_metadata)
            {
                record.maximum_hail = parsed.maximum_hail.clone();
            }
            if parsed.maximum_wind.is_some()
                && (record.maximum_wind.is_none() || can_replace_metadata)
            {
                record.maximum_wind = parsed.maximum_wind.clone();
            }
            if parsed.tornado_wording.is_some()
                && (record.tornado_wording.is_none() || can_replace_metadata)
            {
                record.tornado_wording = parsed.tornado_wording.clone();
            }
            if parsed.status_text.is_some() {
                record.status_text = parsed.status_text.clone();
            }
            if parsed.referenced_mcd.is_some() {
                record.referenced_mcd = parsed.referenced_mcd;
            }
            for (key, value) in parsed.probabilities.clone() {
                record.probabilities.insert(key, value);
            }
            record.metadata_rank = record.metadata_rank.max(product_rank);
            record.source_products.insert(
                product_type.as_str().to_string(),
                parsed.source_product_id.clone(),
            );
            if cancelled {
                record.status = "cancelled".to_string();
            } else if record.status == "cancelled" || record.status == "expired" {
                record.status = "active".to_string();
            }
            record.refresh_labels();
        }

        let mut old_watch_ids = Vec::new();
        for old_number in replacement_numbers {
            let old_id = stable_watch_id(parsed.year, old_number);
            if let Some(old) = self.records.get_mut(&old_id) {
                old.status = "replaced".to_string();
                old.replaced_by = Some(id.clone());
            }
            old_watch_ids.push(old_id);
        }
        if !old_watch_ids.is_empty() {
            if let Some(record) = self.records.get_mut(&id) {
                for old_id in &old_watch_ids {
                    if !record.replacement_for.contains(old_id) {
                        record.replacement_for.push(old_id.clone());
                    }
                }
            }
        }

        let record = self.records.get(&id).expect("watch record exists").clone();
        let kind = if cancelled {
            WatchTransitionKind::Cancelled
        } else if !old_watch_ids.is_empty() {
            WatchTransitionKind::Replaced
        } else if !existed {
            WatchTransitionKind::Issued
        } else if !previous_pds && record.pds {
            WatchTransitionKind::PdsUpgraded
        } else if previous_expiration != record.expires_at && record.expires_at.is_some() {
            WatchTransitionKind::Extended
        } else if product_type == WatchProductType::Wwa {
            WatchTransitionKind::Status
        } else {
            WatchTransitionKind::Updated
        };
        WatchTransition {
            kind,
            watch: record,
            removed_ugcs: Vec::new(),
            old_watch_ids,
        }
    }

    pub fn apply_wcn_segments(&mut self, segments: &[WcnSegment]) -> Vec<WatchTransition> {
        let mut transitions = Vec::new();
        let mut cancelled = Vec::new();
        let mut added = Vec::new();
        for segment in segments {
            let id = segment.watch_id();
            let existed = self.records.contains_key(&id);
            let record = self.records.entry(id.clone()).or_insert_with(|| {
                WatchRecord::skeleton(
                    segment.year,
                    segment.watch_number,
                    segment.watch_type,
                    segment.issued_at,
                )
            });
            if record.watch_type == WatchType::Unknown {
                record.watch_type = segment.watch_type;
            }
            let before_expiration = record.expires_at;
            let before: BTreeSet<String> = record
                .office_ugcs
                .values()
                .flat_map(|values| values.iter().cloned())
                .collect();
            let had_membership = !before.is_empty();
            let office_set = record
                .office_ugcs
                .entry(segment.office.clone())
                .or_default();
            match segment.action.as_str() {
                "NEW" | "CON" | "EXA" | "EXB" => {
                    office_set.extend(segment.ugcs.iter().cloned());
                    if matches!(segment.action.as_str(), "NEW" | "EXA" | "EXB") {
                        added.push(id.clone());
                    }
                }
                "CAN" | "EXP" => {
                    for ugc in &segment.ugcs {
                        office_set.remove(ugc);
                    }
                    cancelled.push(id.clone());
                }
                "EXT" => {
                    if let Some(expires_at) = segment.expires_at {
                        if record
                            .expires_at
                            .map_or(true, |current| expires_at > current)
                        {
                            record.expires_at = Some(expires_at);
                        }
                    }
                }
                _ => {}
            }
            if let Some(expires_at) = segment.expires_at {
                if record
                    .expires_at
                    .map_or(true, |current| expires_at > current)
                {
                    record.expires_at = Some(expires_at);
                }
            }
            record
                .source_products
                .insert("WCN".to_string(), segment.dedup_key());
            record.rebuild_ugcs();
            record.refresh_labels();
            let after: BTreeSet<String> = record
                .office_ugcs
                .values()
                .flat_map(|values| values.iter().cloned())
                .collect();
            let removed_ugcs: Vec<String> = before.difference(&after).cloned().collect();
            let all_empty = !record.office_ugcs.is_empty()
                && record.office_ugcs.values().all(BTreeSet::is_empty);
            if had_membership && all_empty && matches!(segment.action.as_str(), "CAN" | "EXP") {
                record.status = if segment.action == "EXP" {
                    "expired".to_string()
                } else {
                    "cancelled".to_string()
                };
            }
            let kind = if !removed_ugcs.is_empty() {
                WatchTransitionKind::AreasRemoved
            } else if before_expiration != record.expires_at && segment.action == "EXT" {
                WatchTransitionKind::Extended
            } else if !existed && matches!(segment.action.as_str(), "NEW" | "CON" | "EXA" | "EXB") {
                WatchTransitionKind::Issued
            } else {
                WatchTransitionKind::Updated
            };
            transitions.push(WatchTransition {
                kind,
                watch: record.clone(),
                removed_ugcs,
                old_watch_ids: Vec::new(),
            });
        }

        let cancelled_ids: BTreeSet<String> = cancelled.into_iter().collect();
        let added_ids: BTreeSet<String> = added.into_iter().collect();
        for old_id in cancelled_ids {
            for new_id in &added_ids {
                if old_id == *new_id {
                    continue;
                }
                let Some(old_watch_number) =
                    self.records.get(&old_id).map(|record| record.watch_number)
                else {
                    continue;
                };
                let Some(new_year) = self.records.get(new_id).map(|record| record.year) else {
                    continue;
                };
                let old_ref = stable_watch_id(new_year, old_watch_number);
                if let Some(old) = self.records.get_mut(&old_id) {
                    old.status = "replaced".to_string();
                    old.replaced_by = Some(new_id.clone());
                }
                let Some(new_record) = self.records.get_mut(new_id) else {
                    continue;
                };
                if !new_record.replacement_for.contains(&old_ref) {
                    new_record.replacement_for.push(old_ref);
                }
                let new_snapshot = new_record.clone();
                transitions.push(WatchTransition {
                    kind: WatchTransitionKind::Replaced,
                    watch: new_snapshot,
                    removed_ugcs: Vec::new(),
                    old_watch_ids: vec![old_id.clone()],
                });
            }
        }
        transitions
    }

    pub fn expire_due(&mut self, now: DateTime<Utc>) -> Vec<WatchTransition> {
        let mut transitions = Vec::new();
        for record in self.records.values_mut() {
            if record.status == "active" && record.expires_at.is_some_and(|expires| expires <= now)
            {
                record.status = "expired".to_string();
                transitions.push(WatchTransition {
                    kind: WatchTransitionKind::Expired,
                    watch: record.clone(),
                    removed_ugcs: Vec::new(),
                    old_watch_ids: Vec::new(),
                });
            }
        }
        transitions
    }
}

fn merge_unique(target: &mut Vec<String>, incoming: Vec<String>) {
    let mut seen: BTreeSet<String> = target.iter().cloned().collect();
    for value in incoming {
        if seen.insert(value.clone()) {
            target.push(value);
        }
    }
}
