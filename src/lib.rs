//! Standalone NOAA Weather Wire Service (NWWS-OI) parsing support.

#[cfg(feature = "live")]
pub mod client;

pub mod common;
pub mod product;
pub mod spc;
pub mod vtec;
pub mod watch;
pub mod wpc;

#[cfg(feature = "live")]
use tokio_xmpp::parsers::stanza::Stanza;

pub use product::*;
pub use spc::*;
pub use vtec::*;
pub use watch::*;
pub use wpc::*;

pub const XMPP_DOMAIN: &str = "nwws-oi.weather.gov";
pub const XMPP_ROOM: &str = "nwws@conference.nwws-oi.weather.gov";

#[cfg(feature = "live")]
pub fn product_from_stanza(stanza: &Stanza) -> Option<NwwsProduct> {
    let Stanza::Message(message) = stanza else {
        return None;
    };
    for payload in &message.payloads {
        let is_nwws = payload.name() == "x"
            && (payload.ns() == "nwws-oi" || payload.attr("awipsid").is_some());
        if !is_nwws {
            continue;
        }
        let raw_text = payload.text();
        let trimmed = raw_text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut product = NwwsProduct::new(trimmed, payload.attr("awipsid").unwrap_or(""));
        product.ttaaii = payload.attr("ttaaii").unwrap_or("").to_string();
        product.cccc = payload.attr("cccc").unwrap_or("").to_string();
        product.issue = payload.attr("issue").unwrap_or("").to_string();
        product.product_id = payload.attr("id").unwrap_or("").to_string();
        product.sender = payload.attr("sender").unwrap_or("").to_string();
        return Some(product.normalize());
    }
    None
}

pub fn make_nickname(username: &str) -> String {
    username.split('@').next().unwrap_or(username).to_string()
}
