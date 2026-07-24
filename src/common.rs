use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, TimeZone, Utc};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub fn normalize_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn parse_any_datetime(value: &str) -> Option<DateTime<Utc>> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value) {
        return Some(parsed.with_timezone(&Utc));
    }
    for format in [
        "%Y%m%d%H%M%S",
        "%Y%m%d%H%M",
        "%y%m%dT%H%MZ",
        "%y%m%dT%H%M",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ] {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(value, format) {
            return Some(Utc.from_utc_datetime(&parsed));
        }
    }
    None
}

pub fn parse_vtec_time(value: &str) -> Option<DateTime<Utc>> {
    let value = value.trim_end_matches('Z');
    let naive = NaiveDateTime::parse_from_str(value, "%y%m%dT%H%M").ok()?;
    Some(Utc.from_utc_datetime(&naive))
}

fn month_candidate(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
) -> Option<DateTime<Utc>> {
    let date = NaiveDate::from_ymd_opt(year, month, day)?;
    let dt = date.and_hms_opt(hour, minute, 0)?;
    Some(Utc.from_utc_datetime(&dt))
}

pub fn resolve_ddhhmm(value: &str, reference: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    if digits.len() != 6 {
        return None;
    }
    let day = digits[0..2].parse::<u32>().ok()?;
    let hour = digits[2..4].parse::<u32>().ok()?;
    let minute = digits[4..6].parse::<u32>().ok()?;
    let mut candidates = Vec::new();
    for month_delta in -1..=1 {
        let mut year = reference.year();
        let mut month = reference.month() as i32 + month_delta;
        if month < 1 {
            month += 12;
            year -= 1;
        } else if month > 12 {
            month -= 12;
            year += 1;
        }
        if let Some(candidate) = month_candidate(year, month as u32, day, hour, minute) {
            candidates.push(candidate);
        }
    }
    candidates
        .into_iter()
        .min_by_key(|candidate| (*candidate - reference).num_seconds().abs())
}

pub fn parse_valid_range(
    text: &str,
    issue: DateTime<Utc>,
) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>) {
    let six = Regex::new(r"(?i)\bVALID\s+(\d{6})Z?\s*[-–]\s*(\d{6})Z?").expect("valid range regex");
    if let Some(captures) = six.captures(text) {
        let start = resolve_ddhhmm(&captures[1], issue);
        let mut end = resolve_ddhhmm(&captures[2], start.unwrap_or(issue));
        if let (Some(start), Some(candidate)) = (start, end) {
            if candidate < start {
                end = Some(candidate + Duration::days(31));
            }
        }
        return (start, end);
    }

    let four =
        Regex::new(r"(?i)\bVALID\s+(\d{4})Z?\s*[-–]\s*(\d{4})Z?").expect("short valid range regex");
    if let Some(captures) = four.captures(text) {
        let build = |raw: &str, base: DateTime<Utc>| {
            let hour = raw[0..2].parse::<u32>().ok()?;
            let minute = raw[2..4].parse::<u32>().ok()?;
            base.date_naive()
                .and_hms_opt(hour, minute, 0)
                .map(|value| Utc.from_utc_datetime(&value))
        };
        let start = build(&captures[1], issue);
        let mut end = build(&captures[2], issue);
        if let (Some(start), Some(candidate)) = (start, end) {
            if candidate < start {
                end = Some(candidate + Duration::days(1));
            }
        }
        return (start, end);
    }

    (Some(issue), None)
}

pub fn parse_issue_from_wmo_header(text: &str, reference: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let regex = Regex::new(r"(?m)^[A-Z]{4}\d{2}\s+[A-Z]{4}\s+(\d{6})(?:\s+[A-Z]{3})?\s*$").ok()?;
    let value = regex.captures(text)?.get(1)?.as_str();
    resolve_ddhhmm(value, reference)
}

pub fn extract_dot_value(text: &str, label: &str) -> Option<String> {
    let label_upper = label.trim().to_uppercase();
    let label_re = Regex::new(r"^[A-Z][A-Z /'&-]{2,}\s*\.\.\.").ok()?;
    let mut collecting = false;
    let mut parts = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        let upper = line.to_uppercase();
        if !collecting {
            let Some(marker) = upper.find("...") else {
                continue;
            };
            if upper[..marker].trim() != label_upper {
                continue;
            }
            collecting = true;
            let rest = line[marker + 3..].trim();
            if !rest.is_empty() {
                parts.push(rest.to_string());
            }
            continue;
        }
        if line.is_empty() {
            if !parts.is_empty() {
                break;
            }
            continue;
        }
        if upper.starts_with("LAT...LON")
            || upper.starts_with("SUMMARY")
            || upper.starts_with("DISCUSSION")
            || label_re.is_match(&upper)
        {
            break;
        }
        parts.push(line.to_string());
    }
    let value = normalize_whitespace(&parts.join(" "));
    (!value.is_empty()).then_some(value)
}

pub fn extract_named_section(text: &str, start: &str, end_markers: &[&str]) -> Option<String> {
    let upper = text.to_uppercase();
    let start_upper = start.to_uppercase();
    let start_pos = upper.find(&start_upper)? + start_upper.len();
    let tail = &text[start_pos..];
    let tail_upper = &upper[start_pos..];
    let end = end_markers
        .iter()
        .filter_map(|marker| tail_upper.find(&marker.to_uppercase()))
        .min()
        .unwrap_or(tail.len());
    let value = tail[..end].trim_matches(|c: char| c == '.' || c == ':' || c.is_whitespace());
    let value = normalize_whitespace(value);
    (!value.is_empty()).then_some(value)
}

pub fn parse_lat_lon_polygon(product: &str) -> Option<Value> {
    let upper = product.to_uppercase();
    let marker = upper.find("LAT...LON")?;
    let tail = &product[marker + "LAT...LON".len()..];

    // First try to parse as SPC MCD packed format (8-digit groups)
    let mut packed_coords = Vec::new();
    let tokens: Vec<&str> = tail.split_whitespace().collect();
    let mut is_packed = false;
    if !tokens.is_empty()
        && tokens
            .iter()
            .all(|t| t.len() == 8 && t.chars().all(|c| c.is_ascii_digit()))
    {
        is_packed = true;
        for token in tokens {
            if token.len() != 8 {
                is_packed = false;
                break;
            }
            let lat_raw = token[0..4].parse::<f64>().ok()?;
            let lon_raw = token[4..8].parse::<f64>().ok()?;
            let lat = lat_raw / 100.0;
            let lon = if lon_raw <= 2500.0 {
                -(100.0 + lon_raw / 100.0)
            } else {
                -(lon_raw / 100.0)
            };
            if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
                is_packed = false;
                break;
            }
            packed_coords.push((lon, lat));
        }
    }

    if is_packed && packed_coords.len() >= 3 {
        let mut ring: Vec<Value> = packed_coords
            .into_iter()
            .map(|(lon, lat)| json!([lon, lat]))
            .collect();
        if ring.first() != ring.last() {
            ring.push(ring.first()?.clone());
        }
        return Some(json!({ "type": "Polygon", "coordinates": [ring] }));
    }

    // Fallback to legacy VTEC format (pairs of numbers)
    let mut pair_tokens = Vec::new();
    for line in tail.lines() {
        let line = line.trim();
        if line.is_empty() {
            if !pair_tokens.is_empty() {
                break;
            }
            continue;
        }
        let line_tokens: Vec<&str> = line.split_whitespace().collect();
        if line_tokens.is_empty()
            || !line_tokens
                .iter()
                .all(|token| token.chars().all(|c| c.is_ascii_digit()))
        {
            if !pair_tokens.is_empty() {
                break;
            }
            continue;
        }
        pair_tokens.extend(line_tokens.into_iter().map(str::to_string));
    }
    if pair_tokens.len() < 6 || pair_tokens.len() % 2 != 0 {
        return None;
    }
    let mut ring = Vec::new();
    for pair in pair_tokens.chunks(2) {
        let lat_raw = pair[0].parse::<f64>().ok()?;
        let lon_raw = pair[1].parse::<f64>().ok()?;
        let lat = lat_raw / 100.0;
        let lon = -(lon_raw / 100.0);
        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
            return None;
        }
        ring.push(json!([lon, lat]));
    }
    if ring.first() != ring.last() {
        ring.push(ring.first()?.clone());
    }
    Some(json!({ "type": "Polygon", "coordinates": [ring] }))
}

pub fn parse_ugc_codes(product: &str) -> Vec<String> {
    let full = Regex::new(r"^([A-Z]{2}[CZ])(\d{3})$").expect("full UGC regex");
    let full_range = Regex::new(r"^([A-Z]{2}[CZ])(\d{3})>(\d{3})$").expect("full UGC range regex");
    let short = Regex::new(r"^(\d{3})$").expect("short UGC regex");
    let short_range = Regex::new(r"^(\d{3})>(\d{3})$").expect("short UGC range regex");
    let direct = Regex::new(r"\b([A-Z]{2}[CZ]\d{3})\b").expect("direct UGC regex");
    let mut values = BTreeSet::new();

    for captures in direct.captures_iter(product) {
        values.insert(captures[1].to_string());
    }

    for line in product.lines() {
        let upper = line.trim().to_uppercase();
        if !upper.contains('-') || (!upper.contains('C') && !upper.contains('Z')) {
            continue;
        }
        let mut prefix: Option<String> = None;
        for token in upper
            .split('-')
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if token.len() == 6 && token.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            if let Some(captures) = full_range.captures(token) {
                let current_prefix = captures[1].to_string();
                prefix = Some(current_prefix.clone());
                insert_ugc_range(
                    &mut values,
                    &current_prefix,
                    captures[2].parse().ok(),
                    captures[3].parse().ok(),
                );
            } else if let Some(captures) = full.captures(token) {
                let current_prefix = captures[1].to_string();
                prefix = Some(current_prefix.clone());
                values.insert(format!("{}{}", current_prefix, &captures[2]));
            } else if let (Some(current_prefix), Some(captures)) =
                (prefix.as_ref(), short_range.captures(token))
            {
                insert_ugc_range(
                    &mut values,
                    current_prefix,
                    captures[1].parse().ok(),
                    captures[2].parse().ok(),
                );
            } else if let (Some(current_prefix), Some(captures)) =
                (prefix.as_ref(), short.captures(token))
            {
                values.insert(format!("{}{}", current_prefix, &captures[1]));
            }
        }
    }
    values.into_iter().collect()
}

fn insert_ugc_range(
    values: &mut BTreeSet<String>,
    prefix: &str,
    start: Option<u16>,
    end: Option<u16>,
) {
    let (Some(start), Some(end)) = (start, end) else {
        return;
    };
    if start > end || end - start > 500 {
        return;
    }
    for number in start..=end {
        values.insert(format!("{prefix}{number:03}"));
    }
}

pub fn stable_ugc_hash(values: &[String]) -> String {
    let mut sorted = values.to_vec();
    sorted.sort();
    let joined = sorted.join(",");
    let mut hash = 0xcbf29ce484222325u64;
    for byte in joined.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub fn first_capture(text: &str, pattern: &str) -> Option<String> {
    let regex = Regex::new(pattern).ok()?;
    regex
        .captures(text)
        .and_then(|captures| captures.get(1))
        .map(|value| normalize_whitespace(value.as_str()))
        .filter(|value| !value.is_empty())
}

pub fn unique_upper_tokens(text: &str, allowed: &[&str]) -> Vec<String> {
    let upper = text.to_uppercase();
    allowed
        .iter()
        .filter(|value| {
            Regex::new(&format!(r"\b{}\b", regex::escape(value)))
                .map(|re| re.is_match(&upper))
                .unwrap_or(false)
        })
        .map(|value| (*value).to_string())
        .collect()
}
