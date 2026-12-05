//! Plans de vol X-Plane (.fms), dans « Output/FMS plans ».
//!
//! Formats gérés : 3 (ancien) et 1100 (X-Plane 11, SimBrief).
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Serialize, Debug, Default, PartialEq)]
pub struct FmsPlan {
    pub origin: String,
    pub destination: String,
    pub route: String,
    pub cruise_ft: Option<i64>,
    pub waypoints: usize,
}

pub fn folder(xplane_path: &str) -> PathBuf {
    Path::new(xplane_path).join("Output").join("FMS plans")
}

/// Nom de fichier sûr : pas de dossier, pas de « .. », extension .fms.
pub fn valid_name(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".fms") && name.len() < 120
        && !name.contains(['/', '\\', ':']) && !name.contains("..") && !name.starts_with('.')
}

pub fn list(xplane_path: &str) -> Vec<String> {
    let mut v: Vec<(std::time::SystemTime, String)> = std::fs::read_dir(folder(xplane_path)).into_iter().flatten().flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            valid_name(&n).then(|| (e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), n))
        }).collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0)); // les plus récents d'abord
    v.into_iter().map(|(_, n)| n).take(200).collect()
}

pub fn load(xplane_path: &str, name: &str) -> Result<FmsPlan, String> {
    if !valid_name(name) { return Err("nom de fichier invalide".into()); }
    let txt = std::fs::read(folder(xplane_path).join(name)).map_err(|e| format!("lecture impossible : {e}"))?;
    parse(&String::from_utf8_lossy(&txt))
}

pub fn parse(txt: &str) -> Result<FmsPlan, String> {
    let mut p = FmsPlan::default();
    let mut points: Vec<(u32, String, String, f64)> = vec![]; // type, ident, via, altitude
    let mut v1100 = false;
    for line in txt.lines() {
        let t: Vec<&str> = line.split_whitespace().collect();
        match t.as_slice() {
            [v, ver, ..] if ver.eq_ignore_ascii_case("version") => v1100 = *v == "1100",
            ["ADEP", a, ..] => p.origin = a.to_uppercase(),
            ["ADES", a, ..] => p.destination = a.to_uppercase(),
            [ty, id, via, alt, _, _, ..] if v1100 && ty.parse::<u32>().is_ok() =>
                points.push((ty.parse().unwrap(), id.to_uppercase(), via.to_uppercase(), alt.parse().unwrap_or(0.0))),
            [ty, id, alt, _, _] if !v1100 && ty.parse::<u32>().is_ok() =>
                points.push((ty.parse().unwrap(), id.to_uppercase(), String::new(), alt.parse().unwrap_or(0.0))),
            _ => {}
        }
    }
    if points.is_empty() { return Err("aucun point de route dans ce fichier".into()); }
    if p.origin.is_empty() { p.origin = points.first().filter(|x| x.0 == 1).map(|x| x.1.clone()).unwrap_or_default(); }
    if p.destination.is_empty() { p.destination = points.last().filter(|x| x.0 == 1).map(|x| x.1.clone()).unwrap_or_default(); }
    // route lisible : points intermédiaires, avec les voies aériennes quand elles sont indiquées
    let mut parts: Vec<String> = vec![];
    let mut last_via = String::new();
    for (ty, id, via, _) in &points {
        if *ty == 1 && (*id == p.origin || *id == p.destination) { continue; }
        let airway = !via.is_empty() && !["DRCT", "ADEP", "ADES", "DCT"].contains(&via.as_str());
        if airway && *via == last_via {
            parts.pop(); // on garde seulement le dernier point d'une même voie aérienne
        } else if airway {
            parts.push(via.clone());
        }
        parts.push(id.clone());
        last_via = via.clone();
    }
    p.route = parts.join(" ");
    p.waypoints = points.len();
    let max = points.iter().map(|x| x.3).fold(0.0, f64::max);
    p.cruise_ft = (max >= 1000.0).then_some(((max / 1000.0).round() * 1000.0) as i64);
    if p.origin.is_empty() || p.destination.is_empty() { return Err("départ ou destination introuvable dans le fichier".into()); }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_1100() {
        let f = "I\n1100 Version\nCYCLE 2311\nADEP LFPG\nDEPRWY RW27L\nADES EGLL\nNUMENR 6\n\
1 LFPG ADEP 392.000000 49.009722 2.547778\n\
11 OPALE DRCT 12000.000000 50.0 1.9\n\
11 ABNUR UL612 35000.000000 50.5 1.5\n\
11 VESAN UL612 35000.000000 50.8 1.0\n\
11 BIG DRCT 8000.000000 51.3 0.03\n\
1 EGLL ADES 83.000000 51.4775 -0.461389\n";
        let p = parse(f).unwrap();
        assert_eq!(p.origin, "LFPG");
        assert_eq!(p.destination, "EGLL");
        assert_eq!(p.route, "OPALE UL612 VESAN BIG");
        assert_eq!(p.cruise_ft, Some(35000));
    }

    #[test]
    fn format_3_and_names() {
        let f = "I\n3 version\n1\n3\n1 KLAX 0.000000 33.942 -118.408\n11 SMO 10000.000000 34.0 -118.4\n1 KSFO 0.000000 37.6 -122.3\n";
        let p = parse(f).unwrap();
        assert_eq!((p.origin.as_str(), p.destination.as_str(), p.route.as_str()), ("KLAX", "KSFO", "SMO"));
        assert!(valid_name("LFPGEGLL01.fms"));
        assert!(!valid_name("../config.yaml"));
        assert!(!valid_name("..\\x.fms"));
        assert!(!valid_name("C:\\x.fms"));
        assert!(parse("rien").is_err());
    }
}
