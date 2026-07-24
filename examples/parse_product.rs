use nwws_oi::{feature_from_product, parse_nwws_product};

fn main() {
    let text = "WUUS54 KOUN 190100\nTOROUN\n/O.NEW.KOUN.TO.W.0123.260719T0100Z-260719T0200Z/\nOKC017-027-\nTORNADO...RADAR INDICATED\nLAT...LON 3519 9761 3510 9740 3530 9720\n";
    let parsed = parse_nwws_product(text).expect("recognized VTEC product");
    let geojson = feature_from_product(&parsed, text);
    println!("{}", serde_json::to_string_pretty(&geojson).unwrap());
}
