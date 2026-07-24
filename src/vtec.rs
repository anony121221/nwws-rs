use crate::common::{parse_lat_lon_polygon, parse_ugc_codes, parse_vtec_time};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ParsedProduct {
    pub id: String,
    pub action: String,
    pub office: String,
    pub event: String,
    pub issued: Option<chrono::DateTime<chrono::Utc>>,
    pub expires: Option<chrono::DateTime<chrono::Utc>>,
    pub geometry: Value,
    pub parameters: Map<String, Value>,
}

pub fn stable_id_from_vtec(vtec: &str) -> Option<String> {
    let regex =
        Regex::new(r"(?i)/?[OTEX]\.[A-Z]{3}\.([A-Z]{4})\.([A-Z]{2})\.([A-Z])\.(\d{4})").ok()?;
    let captures = regex.captures(vtec)?;
    Some(format!(
        "{}-{}-{}-{}",
        &captures[1], &captures[2], &captures[3], &captures[4]
    ))
}

pub fn parse_nwws_product(product: &str) -> Option<ParsedProduct> {
    let vtec_re = Regex::new(
        r"(?i)/([OTEX])\.([A-Z]{3})\.([A-Z]{4})\.([A-Z]{2})\.([A-Z])\.(\d{4})\.(\d{6}T\d{4})Z-(\d{6}T\d{4})Z/",
    )
    .ok()?;
    let captures = vtec_re.captures(product)?;
    let action = captures[2].to_uppercase();
    let office = captures[3].to_uppercase();
    let phenomenon = captures[4].to_uppercase();
    let significance = captures[5].to_uppercase();
    let etn = captures[6].to_string();
    let vtec = captures.get(0)?.as_str().to_uppercase();
    let id = format!("{office}-{phenomenon}-{significance}-{etn}");
    let event = event_from_codes(&phenomenon, &significance);
    let issued = parse_vtec_time(&captures[7]);
    let expires = parse_vtec_time(&captures[8]);
    let mut parameters = Map::new();
    parameters.insert("VTEC".into(), json!([vtec]));
    let ugcs = parse_ugc_codes(product);
    if !ugcs.is_empty() {
        parameters.insert("UGC".into(), json!(ugcs));
    }
    add_hazard_parameter(
        &mut parameters,
        product,
        "TORNADO DAMAGE THREAT",
        "tornadoDamageThreat",
    );
    add_hazard_parameter(
        &mut parameters,
        product,
        "THUNDERSTORM DAMAGE THREAT",
        "thunderstormDamageThreat",
    );
    add_hazard_parameter(
        &mut parameters,
        product,
        "FLASH FLOOD DAMAGE THREAT",
        "flashFloodDamageThreat",
    );
    add_hazard_parameter(&mut parameters, product, "TORNADO", "tornadoDetection");
    add_hazard_parameter(&mut parameters, product, "HAIL THREAT", "hailThreat");
    add_hazard_parameter(&mut parameters, product, "WIND THREAT", "windThreat");
    add_hazard_parameter(&mut parameters, product, "MAX HAIL SIZE", "maxHailSize");
    add_hazard_parameter(&mut parameters, product, "MAX WIND GUST", "maxWindGust");
    Some(ParsedProduct {
        id,
        action,
        office,
        event,
        issued,
        expires,
        geometry: parse_lat_lon_polygon(product).unwrap_or(Value::Null),
        parameters,
    })
}

pub fn event_from_codes(phenomenon: &str, significance: &str) -> String {
    let known = match (phenomenon, significance) {
        ("TO", "W") => "Tornado Warning",
        ("SV", "W") => "Severe Thunderstorm Warning",
        ("FF", "W") => "Flash Flood Warning",
        ("FL", "W") => "Flood Warning",
        ("MA", "W") => "Special Marine Warning",
        ("SQ", "W") => "Snow Squall Warning",
        ("EW", "W") => "Extreme Wind Warning",
        ("DS", "W") => "Dust Storm Warning",
        ("FA", "Y") | ("FL", "Y") => "Flood Advisory",
        ("TO", "A") => "Tornado Watch",
        ("SV", "A") => "Severe Thunderstorm Watch",
        ("FF", "A") => "Flash Flood Watch",
        ("FA", "A") => "Flood Watch",
        ("WS", "A") => "Winter Storm Watch",
        ("HU", "A") => "Hurricane Watch",
        ("TR", "A") => "Tropical Storm Watch",
        ("HU", "W") => "Hurricane Warning",
        ("TR", "W") => "Tropical Storm Warning",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_string();
    }
    let suffix = match significance {
        "W" => "Warning",
        "A" => "Watch",
        "Y" => "Advisory",
        "S" => "Statement",
        _ => "Alert",
    };
    format!("{phenomenon} {suffix}")
}

pub fn add_hazard_parameter(
    parameters: &mut Map<String, Value>,
    product: &str,
    label: &str,
    key: &str,
) {
    let pattern = format!(r"(?im)^\s*{}\.\.\.\s*([^\r\n]+)", regex::escape(label));
    let Ok(regex) = Regex::new(&pattern) else {
        return;
    };
    if let Some(value) = regex.captures(product).and_then(|captures| captures.get(1)) {
        parameters.insert(key.into(), Value::String(value.as_str().trim().to_string()));
    }
}

pub fn headline_from_product(product: &str, event: &str) -> String {
    product
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("...") && line.ends_with("...") && line.len() > 6)
        .map(|line| line.trim_matches('.').trim().to_string())
        .filter(|line| !line.is_empty())
        .unwrap_or_else(|| event.to_string())
}

pub fn event_class(event: &str) -> &'static str {
    let event = event.to_lowercase();
    if event.contains("tornado") {
        "tornado"
    } else if event.contains("severe thunderstorm") {
        "severe-thunderstorm"
    } else if event.contains("flash flood") {
        "flash-flood"
    } else if event.contains("warning") {
        "warning"
    } else if event.contains("watch") {
        "watch"
    } else if event.contains("advisory") {
        "advisory"
    } else if event.contains("statement") {
        "statement"
    } else {
        "alert"
    }
}

pub fn feature_from_product(parsed: &ParsedProduct, product: &str) -> Value {
    let issued = parsed.issued.map(|value| value.to_rfc3339());
    let expires = parsed.expires.map(|value| value.to_rfc3339());
    json!({
        "type": "Feature",
        "id": parsed.id,
        "geometry": parsed.geometry,
        "properties": {
            "id": parsed.id,
            "tracking": parsed.id,
            "_stableId": parsed.id,
            "eventId": parsed.id,
            "event": parsed.event,
            "eventRaw": parsed.event,
            "eventClass": event_class(&parsed.event),
            "areaDesc": "",
            "senderName": parsed.office,
            "sender_icao": parsed.office,
            "action": parsed.action,
            "messageType": parsed.action,
            "issued": issued,
            "sent": issued,
            "effective": issued,
            "onset": issued,
            "expires": expires,
            "ends": expires,
            "description": product,
            "instruction": "",
            "headline": headline_from_product(product, &parsed.event),
            "certainty": "",
            "severity": "",
            "urgency": "",
            "response": "",
            "parameters": parsed.parameters,
            "_nwwsAction": parsed.action,
            "_changeKind": match parsed.action.as_str() {
                "NEW" => "new",
                "CAN" | "EXP" => "cancelled",
                "CON" | "EXT" | "EXA" | "EXB" => "continued",
                _ => "updated",
            },
            "_source": "nwws"
        }
    })
}
