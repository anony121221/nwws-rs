use chrono::Utc;
use nwws_oi::{
    classify_nwws_product, feature_from_product, make_nickname, parse_nwws_product,
    stable_id_from_vtec, NwwsProduct, ProductKind,
};

const TORNADO_WARNING: &str = "WUUS54 KOUN 190100\nTOROUN\n/O.NEW.KOUN.TO.W.0123.260719T0100Z-260719T0200Z/\nOKC017-027-\nTORNADO...RADAR INDICATED\nTORNADO DAMAGE THREAT...CONSIDERABLE\nLAT...LON 3519 9761 3510 9740 3530 9720\n";

#[test]
fn stable_vtec_identity_ignores_action_and_dates() {
    let new = "/O.NEW.KOUN.TO.W.0123.260719T0100Z-260719T0200Z/";
    let con = "/O.CON.KOUN.TO.W.0123.260719T0115Z-260719T0230Z/";
    assert_eq!(stable_id_from_vtec(new), Some("KOUN-TO-W-0123".into()));
    assert_eq!(stable_id_from_vtec(new), stable_id_from_vtec(con));
}

#[test]
fn parses_warning_hazards_and_polygon() {
    let parsed = parse_nwws_product(TORNADO_WARNING).expect("parsed warning");
    assert_eq!(parsed.event, "Tornado Warning");
    assert_eq!(parsed.id, "KOUN-TO-W-0123");
    assert_eq!(parsed.parameters["tornadoDetection"], "RADAR INDICATED");
    assert_eq!(parsed.parameters["tornadoDamageThreat"], "CONSIDERABLE");
    assert_eq!(parsed.geometry["type"], "Polygon");

    let feature = feature_from_product(&parsed, TORNADO_WARNING);
    assert_eq!(feature["type"], "Feature");
    assert_eq!(feature["properties"]["event"], "Tornado Warning");
}

#[test]
fn classifies_standard_warning_product() {
    let product = NwwsProduct::new(TORNADO_WARNING, "TOROUN").normalize();
    assert_eq!(classify_nwws_product(&product), ProductKind::Vtec);
    assert!(product.issue_time(Utc::now()).is_some());
}

#[test]
fn nickname_accepts_account_or_jid() {
    assert_eq!(make_nickname("weather-user"), "weather-user");
    assert_eq!(
        make_nickname("weather-user@nwws-oi.weather.gov"),
        "weather-user"
    );
}
