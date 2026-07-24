use std::time::Duration;

use futures_util::StreamExt;
use nwws_oi as nwws;
use nwws_oi::{
    product::ProductKind,
    vtec::{feature_from_product, parse_nwws_product},
};
use serde_json::json;
use tokio_xmpp::parsers::jid::Jid;
use tokio_xmpp::parsers::presence::Type as PresenceType;
use tokio_xmpp::parsers::stanza::Stanza;
use tokio_xmpp::{Client as XmppClient, Event as XmppEvent};

fn usage() -> ! {
    eprintln!("Usage: NWWS_USERNAME=<user> NWWS_PASSWORD=<pass> cargo run --bin nwws_standalone");
    eprintln!();
    eprintln!("Optional: NWWS_DURATION_MINS=<minutes>  (default: 60)");
    eprintln!("Optional: NWWS_LOG_FULL_TEXT=1          (dump full product text)");
    std::process::exit(1);
}

#[tokio::main]
async fn main() {
    let username = std::env::var("NWWS_USERNAME").unwrap_or_else(|_| usage());
    let password = std::env::var("NWWS_PASSWORD").unwrap_or_else(|_| usage());
    let duration_mins: u64 = std::env::var("NWWS_DURATION_MINS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(60);
    let duration = Duration::from_secs(duration_mins * 60);
    let full_text = std::env::var("NWWS_LOG_FULL_TEXT").is_ok_and(|v| v == "1");

    let nickname = nwws::make_nickname(&username);
    let domain = nwws::XMPP_DOMAIN;
    let room = nwws::XMPP_ROOM;

    let jid: Jid = (if username.contains('@') {
        username.clone()
    } else {
        format!("{username}@{domain}")
    })
    .parse()
    .expect("Invalid JID");

    let room_jid: Jid = format!("{room}/{nickname}")
        .parse()
        .expect("Invalid room JID");

    eprintln!("[nwws-standalone] Connecting to {domain} as {username}...");
    eprintln!("[nwws-standalone] Runtime: {duration_mins} min");
    eprintln!("[nwws-standalone] Press Ctrl+C to stop early");

    let start = std::time::Instant::now();
    let mut message_count: u64 = 0;
    let mut product_count: u64 = 0;
    let mut unrecognized: u64 = 0;
    let mut reconnect_count: u64 = 0;

    let mut by_kind: std::collections::HashMap<String, u64> = std::collections::HashMap::new();

    'outer: loop {
        if start.elapsed() >= duration {
            break;
        }

        let mut xmpp = XmppClient::new(jid.clone(), password.clone());
        let mut xmpp_online = false;
        let mut room_ready = false;

        loop {
            if start.elapsed() >= duration {
                break 'outer;
            }

            let event = tokio::select! {
                _ = tokio::signal::ctrl_c() => {
                    eprintln!("\n[nwws-standalone] Ctrl+C received, shutting down");
                    break 'outer;
                }
                event = xmpp.next() => event,
            };

            let Some(event) = event else {
                eprintln!("[nwws-standalone] XMPP stream ended, reconnecting...");
                break;
            };

            match event {
                XmppEvent::Online { .. } => {
                    if !xmpp_online {
                        xmpp_online = true;
                        eprintln!("[nwws-standalone] Authenticated, joining room...");
                        if let Err(e) = xmpp
                            .send_muc_join(room_jid.to_string(), password.clone())
                            .await
                        {
                            eprintln!("[nwws-standalone] Room join failed: {e}, reconnecting...");
                            break;
                        }
                    }
                }
                XmppEvent::Disconnected(err) => {
                    eprintln!("[nwws-standalone] Disconnected: {err}, reconnecting...");
                    break;
                }
                XmppEvent::Stanza(stanza) => {
                    let self_jid = format!("{room}/{nickname}");
                    if let Stanza::Presence(p) = &stanza {
                        if p.type_ == PresenceType::None
                            && p.from.as_ref().is_some_and(|f| f.to_string() == self_jid)
                            && !room_ready
                        {
                            room_ready = true;
                            eprintln!("[nwws-standalone] Room joined, awaiting live traffic");
                        }
                        if p.from.as_ref().is_some_and(|f| f.to_string() == self_jid)
                            && p.type_ == PresenceType::Error
                        {
                            eprintln!("[nwws-standalone] Room join error, reconnecting...");
                            break;
                        }
                    }

                    if matches!(&stanza, Stanza::Message(_)) {
                        message_count += 1;
                    }

                    if let Some(product) = nwws::product_from_stanza(&stanza) {
                        product_count += 1;
                        let kind = nwws::product::classify_nwws_product(&product);
                        let kind_str = format!("{kind:?}");
                        *by_kind.entry(kind_str.clone()).or_insert(0) += 1;

                        let elapsed = start.elapsed().as_secs();
                        let h = elapsed / 3600;
                        let m = (elapsed % 3600) / 60;
                        let s = elapsed % 60;
                        let ts = format!("{h:02}:{m:02}:{s:02}");

                        eprintln!(
                            "[nwws-standalone][{ts}][{kind_str}] awips={} ttaaii={} len={}",
                            product.awips_id,
                            product.ttaaii,
                            product.text.len(),
                        );

                        let parsed = parse_nwws_product(&product.text);
                        if let Some(parsed) = parsed {
                            let feature = feature_from_product(&parsed, &product.text);
                            let geojson = json!({
                                "type": "Feature",
                                "geometry": feature["geometry"],
                                "properties": feature["properties"],
                            });
                            println!("{}", serde_json::to_string(&geojson).unwrap());
                        } else if matches!(
                            kind,
                            ProductKind::SpcMcd
                                | ProductKind::SpcWatch(_)
                                | ProductKind::WpcMpd
                                | ProductKind::SpcOutlook(_)
                        ) {
                            println!(
                                "{}",
                                json!({"kind": kind_str, "awips_id": product.awips_id, "ttaaii": product.ttaaii, "text": product.text})
                            );
                        } else {
                            let preview = product
                                .text
                                .lines()
                                .find(|l| !l.trim().is_empty())
                                .map(|l| l.trim())
                                .unwrap_or("");
                            if full_text {
                                println!(
                                    "=== {ts} [{kind_str}] awips={} ttaaii={} ===\n{}\n",
                                    product.awips_id, product.ttaaii, product.text
                                );
                            } else {
                                println!(
                                    "{ts} [{kind_str}] awips={} ttaaii={} len={} {}",
                                    product.awips_id,
                                    product.ttaaii,
                                    product.text.len(),
                                    preview,
                                );
                            }
                        }
                    } else if matches!(&stanza, Stanza::Message(_)) {
                        unrecognized += 1;
                    }
                }
            }
        }

        reconnect_count += 1;
        eprintln!(
            "[nwws-standalone] Reconnect #{reconnect_count} (messages={message_count} products={product_count} unrecognized={unrecognized})"
        );

        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                eprintln!("\n[nwws-standalone] Ctrl+C received, shutting down");
                break 'outer;
            }
            _ = tokio::time::sleep(Duration::from_secs(5)) => {}
        }
    }

    let elapsed = start.elapsed();
    let secs = elapsed.as_secs();
    eprintln!();
    eprintln!("=== NWWS Standalone Summary ===");
    eprintln!(
        "Runtime:         {secs}s ({secs}/3600 = {:.1}h)",
        secs as f64 / 3600.0
    );
    eprintln!("Messages:        {message_count}");
    eprintln!("Products:        {product_count}");
    eprintln!("Unrecognized:    {unrecognized}");
    eprintln!("Reconnects:      {reconnect_count}");
    eprintln!("By kind:");
    let mut sorted: Vec<_> = by_kind.into_iter().collect();
    sorted.sort_by(|a, b| b.1.cmp(&a.1));
    for (kind, count) in &sorted {
        eprintln!("  {kind:30} {count}");
    }
    eprintln!("================================");
}
