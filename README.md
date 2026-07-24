# nwws-oi

Reusable Rust parsing and live-feed support for NOAA's Weather Wire Service
(NWWS-OI). The crate has no Tauri, browser, or application UI dependency.

## What it provides

- VTEC alert parsing with stable event identities, UGC codes, hazards, and polygons
- SPC watch, WCN, MCD, and outlook parsing
- WPC mesoscale precipitation discussion parsing
- Product classification and normalized serializable Rust types
- Optional async NWWS-OI XMPP live client
- A standalone CLI that emits parsed JSON/GeoJSON

## Add it to an app

Until the crate is published, use a Git or path dependency:

```toml
[dependencies]
nwws-oi = { path = "../nwws-oi" }
```

Parser-only users can avoid the XMPP dependency:

```toml
[dependencies]
nwws-oi = { path = "../nwws-oi", default-features = false }
```

## Parse a product

```rust
use nwws_oi::{feature_from_product, parse_nwws_product};

let raw = std::fs::read_to_string("product.txt")?;
let parsed = parse_nwws_product(&raw).expect("recognized VTEC product");
let geojson = feature_from_product(&parsed, &raw);
println!("{}", serde_json::to_string_pretty(&geojson)?);
# Ok::<(), Box<dyn std::error::Error>>(())
```

Run the included example with `cargo run --example parse_product`.

## Consume the live feed

Enable the default `live` feature and create a `client::LiveClient`. Call
`next_event()` repeatedly and handle `LiveEvent::Product`. Applications should
recreate the client with backoff after a disconnect.

Credentials are passed by the caller and are never embedded in this crate.

## Standalone CLI

Set `NWWS_USERNAME` and `NWWS_PASSWORD`, then run:

```powershell
cargo run --features cli --bin nwws-oi
```

Optional environment variables:

- `NWWS_DURATION_MINS` - run duration, default 60 minutes
- `NWWS_LOG_FULL_TEXT=1` - print full unparsed product text

Parsed products go to stdout. Connection diagnostics and counters go to stderr.

## Feature flags

- `live` (default): XMPP stanza extraction and `LiveClient`
- `cli`: standalone command-line client; includes `live`
- no default features: parser and product types only

## Project status

This project is not affiliated with or endorsed by NOAA or the National Weather
Service. NWWS-OI access requires credentials issued through the official NWWS-OI
registration process.

Licensed under the MIT License.