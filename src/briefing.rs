//! Données externes : METAR réel (aviationweather.gov) et plan de vol SimBrief.
use crate::config::FlightPlan;
use regex::Regex;
use std::time::Duration;

fn client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder().timeout(Duration::from_secs(8))
        .user_agent("atc-ia/0.1").build().expect("client HTTP")
}

pub fn fetch_metar(icao: &str) -> Option<String> {
    let r = client().get("https://aviationweather.gov/api/data/metar")
        .query(&[("ids", icao), ("format", "raw")]).send().ok()?;
    if !r.status().is_success() { return None; }
    r.text().ok()?.lines().next().map(|l| l.trim().to_string()).filter(|l| !l.is_empty())
}

/// (direction vraie ou None si variable, vitesse kt)
pub fn parse_wind(metar: &str) -> Option<(Option<f64>, f64)> {
    let re = Regex::new(r"\b(\d{3}|VRB)(\d{2,3})(?:G\d{2,3})?(KT|MPS)\b").unwrap();
    let c = re.captures(metar)?;
    let mut spd: f64 = c[2].parse().ok()?;
    if &c[3] == "MPS" { spd = (spd * 1.944).round(); }
    let dir = if &c[1] == "VRB" { None } else { c[1].parse().ok() };
    Some((dir, spd))
}

pub fn parse_qnh(metar: &str) -> Option<String> {
    if let Some(c) = Regex::new(r"\bQ(\d{4})\b").unwrap().captures(metar) {
        return Some(format!("QNH {}", c[1].parse::<u32>().ok()?));
    }
    Regex::new(r"\bA(\d{2})(\d{2})\b").unwrap().captures(metar)
        .map(|c| format!("altimètre {}.{} inHg", &c[1], &c[2]))
}

/// Ajoute à la route SimBrief la SID et la STAR choisies (le champ « route » ne les contient pas) : sans STAR,
/// l'Approche faisait descendre directement vers l'approche, sans les contraintes de LUKI9W (19/12 22:06:36).
/// Elles sont lues dans le journal de navigation : points « is_sid_star », étape montée (SID) ou descente (STAR).
pub fn with_procedures(route: &str, ofp: &serde_json::Value) -> String {
    let fixes = ofp.pointer("/navlog/fix").and_then(|f| f.as_array()).cloned().unwrap_or_default();
    let proc_of = |stage: &str| fixes.iter()
        .filter(|f| f["is_sid_star"].as_str() == Some("1") && f["stage"].as_str() == Some(stage))
        .filter_map(|f| f["via_airway"].as_str().map(str::trim).filter(|x| !x.is_empty() && *x != "DCT").map(String::from))
        .next();
    let (sid, star) = (proc_of("CLB"), proc_of("DSC"));
    let words: Vec<&str> = route.split_whitespace().collect();
    let mut out = String::new();
    if let Some(sd) = sid.filter(|x| !words.contains(&x.as_str())) { out.push_str(&sd); out.push(' '); }
    out.push_str(route.trim());
    if let Some(st) = star.filter(|x| !words.contains(&x.as_str())) { out.push(' '); out.push_str(&st); }
    out
}

/// Complète le plan de vol avec le dernier OFP SimBrief de l'utilisateur.
pub fn apply_simbrief(fp: &mut FlightPlan, username: &str) -> Result<(), String> {
    let v: serde_json::Value = client().get("https://www.simbrief.com/api/xml.fetcher.php")
        .query(&[("username", username), ("json", "1")]).send().map_err(|e| e.to_string())?
        .json().map_err(|e| e.to_string())?;
    let s = |p: &str| v.pointer(p).and_then(|x| x.as_str()).map(String::from).filter(|x| !x.is_empty());
    if let Some(o) = s("/origin/icao_code") { fp.origin = o; } else { return Err("OFP vide".into()); }
    if let Some(d) = s("/destination/icao_code") { fp.destination = d; }
    if let (Some(a), Some(n)) = (s("/general/icao_airline"), s("/general/flight_number")) {
        fp.callsign_icao = Some(format!("{a}{n}"));
    }
    fp.route = s("/general/route").map(|r| with_procedures(&r, &v)).or(fp.route.take());
    fp.origin_rwy = s("/origin/plan_rwy").or(fp.origin_rwy.take());
    fp.destination_rwy = s("/destination/plan_rwy").or(fp.destination_rwy.take());
    fp.alternate = s("/alternate/icao_code").or(fp.alternate.take());
    fp.aircraft = s("/aircraft/icaocode").or(fp.aircraft.take());
    if let Some(alt) = s("/general/initial_altitude").and_then(|a| a.parse().ok()) { fp.cruise_ft = Some(alt); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn route_avec_sid_et_star() {
        let ofp = serde_json::json!({ "navlog": { "fix": [
            { "ident": "RB001", "via_airway": "SOME6W", "is_sid_star": "1", "stage": "CLB" },
            { "ident": "SOMEN", "via_airway": "SOME6W", "is_sid_star": "1", "stage": "CLB" },
            { "ident": "UPALO", "via_airway": "DCT", "is_sid_star": "0", "stage": "CRZ" },
            { "ident": "KOLIV", "via_airway": "LUKI9W", "is_sid_star": "1", "stage": "DSC" } ] } });
        assert_eq!(with_procedures("SOMEN UPALO LUKIP", &ofp), "SOME6W SOMEN UPALO LUKIP LUKI9W");
        assert_eq!(with_procedures("SOMEN UPALO", &serde_json::json!({})), "SOMEN UPALO");
    }

    #[test]
    fn wind_and_qnh() {
        let m = "LFPG 141830Z 26012G22KT 9999 FEW030 08/04 Q1017 NOSIG";
        assert_eq!(parse_wind(m), Some((Some(260.0), 12.0)));
        assert_eq!(parse_qnh(m).as_deref(), Some("QNH 1017"));
        assert_eq!(parse_wind("KLAX 1 VRB03KT A2992"), Some((None, 3.0)));
        assert_eq!(parse_qnh("KLAX 1 VRB03KT A2992").as_deref(), Some("altimètre 29.92 inHg"));
    }
}
