use crate::common::{normalize_whitespace, parse_any_datetime};
use chrono::{DateTime, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NwwsProduct {
    pub text: String,
    pub awips_id: String,
    pub ttaaii: String,
    pub cccc: String,
    pub issue: String,
    pub product_id: String,
    pub sender: String,
}

impl NwwsProduct {
    pub fn new(text: impl Into<String>, awips_id: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            awips_id: awips_id.into().trim().to_uppercase(),
            ..Self::default()
        }
    }

    pub fn normalize(mut self) -> Self {
        self.awips_id = self.awips_id.trim().to_uppercase();
        self.ttaaii = self.ttaaii.trim().to_uppercase();
        self.cccc = self.cccc.trim().to_uppercase();
        self.issue = self.issue.trim().to_string();
        self.product_id = self.product_id.trim().to_string();
        self.sender = self.sender.trim().to_string();
        self
    }

    pub fn issue_time(&self, reference: DateTime<Utc>) -> Option<DateTime<Utc>> {
        parse_any_datetime(&self.issue)
            .or_else(|| crate::common::parse_issue_from_wmo_header(&self.text, reference))
    }

    pub fn from_nwws_xml_fragment(xml: &str, fallback_sender: &str) -> Option<Self> {
        let element = Regex::new(r"(?is)<x\b([^>]*)>(.*?)</x>").ok()?;
        let captures = element.captures(xml)?;
        let attrs = captures.get(1)?.as_str();
        let raw_text = captures.get(2)?.as_str();
        let attr = |name: &str| -> String {
            let double_pattern = format!(r#"(?is)\b{}\s*=\s*"([^"]*)""#, regex::escape(name));
            let single_pattern = format!(r"(?is)\b{}\s*=\s*'([^']*)'", regex::escape(name));
            Regex::new(&double_pattern)
                .ok()
                .and_then(|re| re.captures(attrs))
                .and_then(|caps| caps.get(1))
                .or_else(|| {
                    Regex::new(&single_pattern)
                        .ok()
                        .and_then(|re| re.captures(attrs))
                        .and_then(|caps| caps.get(1))
                })
                .map(|value| xml_unescape(value.as_str()))
                .unwrap_or_default()
        };
        let text = raw_text
            .strip_prefix("<![CDATA[")
            .and_then(|value| value.strip_suffix("]]>"))
            .unwrap_or(raw_text);
        let text = xml_unescape(text).trim().to_string();
        if text.is_empty() {
            return None;
        }
        Some(
            Self {
                text,
                awips_id: attr("awipsid"),
                ttaaii: attr("ttaaii"),
                cccc: attr("cccc"),
                issue: attr("issue"),
                product_id: attr("id"),
                sender: {
                    let sender = attr("sender");
                    if sender.is_empty() {
                        fallback_sender.to_string()
                    } else {
                        sender
                    }
                },
            }
            .normalize(),
        )
    }

    pub fn revision_token(&self, reference: DateTime<Utc>) -> String {
        self.issue_time(reference)
            .map(|value| value.to_rfc3339())
            .or_else(|| (!self.issue.is_empty()).then(|| self.issue.clone()))
            .unwrap_or_else(|| normalize_whitespace(&self.product_id))
    }
}

fn xml_unescape(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OutlookDay {
    Day1,
    Day2,
    Day3,
    Day4_8,
}

impl OutlookDay {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Day1 => "DAY1",
            Self::Day2 => "DAY2",
            Self::Day3 => "DAY3",
            Self::Day4_8 => "DAY4_8",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum WatchProductType {
    Sel,
    Wou,
    Saw,
    Sev,
    Wwp,
    Wwa,
    Wcn,
}

impl WatchProductType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sel => "SEL",
            Self::Wou => "WOU",
            Self::Saw => "SAW",
            Self::Sev => "SEV",
            Self::Wwp => "WWP",
            Self::Wwa => "WWA",
            Self::Wcn => "WCN",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ProductKind {
    SpcMcd,
    SpcOutlook(OutlookDay),
    SpcOutlookPoints(OutlookDay),
    SpcWatch(WatchProductType),
    WpcMpd,
    Vtec,
    Other,
}

pub fn classify_nwws_product(product: &NwwsProduct) -> ProductKind {
    let id = product.awips_id.trim().to_uppercase();
    match id.as_str() {
        "SWOMCD" => return ProductKind::SpcMcd,
        "SWODY1" => return ProductKind::SpcOutlook(OutlookDay::Day1),
        "SWODY2" => return ProductKind::SpcOutlook(OutlookDay::Day2),
        "SWODY3" => return ProductKind::SpcOutlook(OutlookDay::Day3),
        "SWOD48" => return ProductKind::SpcOutlook(OutlookDay::Day4_8),
        "PTSDY1" => return ProductKind::SpcOutlookPoints(OutlookDay::Day1),
        "PTSDY2" => return ProductKind::SpcOutlookPoints(OutlookDay::Day2),
        "PTSDY3" => return ProductKind::SpcOutlookPoints(OutlookDay::Day3),
        "PTSD48" => return ProductKind::SpcOutlookPoints(OutlookDay::Day4_8),
        "WOU" => return ProductKind::SpcWatch(WatchProductType::Wou),
        "SAW" => return ProductKind::SpcWatch(WatchProductType::Saw),
        "SEV" => return ProductKind::SpcWatch(WatchProductType::Sev),
        "WWP" => return ProductKind::SpcWatch(WatchProductType::Wwp),
        "WWA" | "WWASPC" => return ProductKind::SpcWatch(WatchProductType::Wwa),
        "FFGMPD" => {
            let upper = product.text.to_uppercase();
            if upper.contains("AWUS01 KWNH") || upper.contains("MESOSCALE PRECIPITATION DISCUSSION")
            {
                return ProductKind::WpcMpd;
            }
        }
        _ => {}
    }
    if Regex::new(r"^SEL\d$").expect("SEL regex").is_match(&id) {
        return ProductKind::SpcWatch(WatchProductType::Sel);
    }
    if id == "WCN"
        || Regex::new(r"^WCN[A-Z0-9]{0,3}$")
            .expect("WCN regex")
            .is_match(&id)
    {
        return ProductKind::SpcWatch(WatchProductType::Wcn);
    }
    if Regex::new(r"(?i)/[OTEX]\.[A-Z]{3}\.[A-Z]{4}\.[A-Z]{2}\.[A-Z]\.\d{4}\.")
        .expect("VTEC classifier regex")
        .is_match(&product.text)
    {
        return ProductKind::Vtec;
    }
    ProductKind::Other
}
