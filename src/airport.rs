//! Aéroports lus dans les fichiers apt.dat de X-Plane : pistes (ligne 100)
//! et fréquences radio (lignes 50-56 et 1050-1056). Résultat mis en cache JSON.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

const EARTH_R_M: f64 = 6_371_000.0;
pub const M_TO_NM: f64 = 1.0 / 1852.0;
const FREQ_TYPES: [&str; 7] = ["ATIS", "UNICOM", "DEL", "GND", "TWR", "APP", "DEP"];

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct RunwayEnd { pub name: String, pub lat: f64, pub lon: f64 }

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Runway { pub width_m: f64, pub ends: [RunwayEnd; 2] }

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Freq { pub mhz: f64, pub name: String }

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Airport {
    pub icao: String,
    pub name: String,
    pub elev_ft: f64,
    pub runways: Vec<Runway>,
    pub freqs: BTreeMap<String, Vec<Freq>>,
    pub lat: f64,
    pub lon: f64,
    /// réseau de roulage (taxiways, zones actives, postes de stationnement)
    #[serde(default)]
    pub taxi: crate::taxi::TaxiNet,
    /// version du format du cache (le cache est relu quand le format change)
    #[serde(default)]
    pub cache_version: u32,
}

/// Format actuel du cache des aéroports (2 : réseau de roulage ajouté).
const CACHE_VERSION: u32 = 3; // 3 : cap et catégories des postes (1300)

/// Seuil de piste avec son QFU vrai.
pub struct End<'a> { pub name: &'a str, pub brg: f64, pub length_m: f64, pub rwy: &'a Runway,
                     pub thr: &'a RunwayEnd, pub opp: &'a RunwayEnd }

// ------------------------------------------------------------------ géométrie
pub fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let (dp, dl) = (p2 - p1, (lon2 - lon1).to_radians());
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * EARTH_R_M * a.sqrt().asin()
}

pub fn bearing_deg(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2, dl) = (lat1.to_radians(), lat2.to_radians(), (lon2 - lon1).to_radians());
    let y = dl.sin() * p2.cos();
    let x = p1.cos() * p2.sin() - p1.sin() * p2.cos() * dl.cos();
    (y.atan2(x).to_degrees() + 360.0) % 360.0
}

pub fn angle_diff(a: f64, b: f64) -> f64 {
    ((a - b + 540.0) % 360.0 - 180.0).abs()
}

fn local_xy(lat0: f64, lon0: f64, lat: f64, lon: f64) -> (f64, f64) {
    ((lon - lon0).to_radians() * EARTH_R_M * lat0.to_radians().cos(), (lat - lat0).to_radians() * EARTH_R_M)
}

// ------------------------------------------------------------------ apt.dat
/// Version de X-Plane d'après son dossier : 12 si les aéroports mondiaux sont dans « Global Scenery »
/// (X-Plane 12 les a sortis de « Custom Scenery »), sinon 11.
pub fn xplane_version(xp: &Path) -> u8 {
    let g = xp.join("Global Scenery");
    if g.join("Global Airports").is_dir() || g.join("X-Plane 12 Global Scenery").is_dir() { 12 } else { 11 }
}

/// Installations de X-Plane 11 et 12 trouvées sur cet ordinateur (Steam, dossiers courants), pour le choix rapide
/// de la page : (dossier, version).
pub fn find_xplane_installs() -> Vec<(String, u8)> {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default();
    let h = Path::new(&home);
    let mut libs: Vec<PathBuf> = [".steam/steam", ".local/share/Steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam"]
        .iter().map(|d| h.join(d)).collect();
    // bibliothèques Steam supplémentaires (autre disque) : lignes « "path" "…" » de libraryfolders.vdf
    for l in libs.clone() {
        if let Ok(t) = std::fs::read_to_string(l.join("steamapps/libraryfolders.vdf")) {
            for line in t.lines() {
                let parts: Vec<&str> = line.split('"').collect();
                if parts.len() >= 4 && parts[1] == "path" { libs.push(PathBuf::from(parts[3].replace("\\\\", "\\"))); }
            }
        }
    }
    let mut dirs: Vec<PathBuf> = vec![];
    for l in &libs { for v in ["X-Plane 11", "X-Plane 12"] { dirs.push(l.join("steamapps/common").join(v)); } }
    for v in ["X-Plane 11", "X-Plane 12"] { dirs.push(h.join(v)); dirs.push(h.join("Jeux").join(v)); }
    let mut out: Vec<(String, u8)> = vec![];
    for d in dirs {
        if !d.join("Resources").is_dir() { continue; }
        let real = std::fs::canonicalize(&d).unwrap_or(d.clone());
        let p = real.to_string_lossy().into_owned();
        if !out.iter().any(|(x, _)| *x == p) { out.push((p, xplane_version(&real))); }
    }
    out
}

pub fn find_apt_dat_files(xp: &Path) -> Vec<PathBuf> {
    let mut files = vec![];
    let custom = xp.join("Custom Scenery");
    if let Ok(rd) = std::fs::read_dir(&custom) {
        let mut dirs: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        dirs.sort();
        for d in dirs {
            let f = d.join("Earth nav data").join("apt.dat");
            if f.is_file() && d.file_name().is_some_and(|n| n != "Global Airports") {
                files.push(f);
            }
        }
        let g = custom.join("Global Airports").join("Earth nav data").join("apt.dat");
        if g.is_file() { files.push(g); }
    }
    // X-Plane 12 : les aéroports mondiaux sont dans « Global Scenery/Global Airports »
    let g12 = xp.join("Global Scenery").join("Global Airports").join("Earth nav data").join("apt.dat");
    if g12.is_file() { files.push(g12); }
    let d = xp.join("Resources").join("default scenery").join("default apt dat")
        .join("Earth nav data").join("apt.dat");
    if d.is_file() { files.push(d); }
    files
}

fn parse_airport_in_file(path: &Path, icao: &str) -> Option<Airport> {
    let mut rd = BufReader::with_capacity(1 << 20, File::open(path).ok()?);
    let mut buf = Vec::new();
    let mut apt: Option<Airport> = None;
    let mut taxi = crate::taxi::Builder::default();
    loop {
        buf.clear();
        if rd.read_until(b'\n', &mut buf).ok()? == 0 { break; }
        let lead = buf.iter().take_while(|b| **b == b' ' || **b == b'\t').count();
        if !matches!(buf.get(lead), Some(b'1' | b'5')) { continue; }
        let line = String::from_utf8_lossy(&buf);
        let t: Vec<&str> = line.split_whitespace().collect();
        if t.is_empty() { continue; }
        match t[0] {
            "1" | "16" | "17" => {
                if apt.is_some() { break; }
                if t.len() >= 5 && t[4].eq_ignore_ascii_case(icao) {
                    apt = Some(Airport { icao: icao.to_uppercase(), name: t[5..].join(" "),
                        elev_ft: t[1].parse().unwrap_or(0.0), runways: vec![], freqs: BTreeMap::new(),
                        lat: 0.0, lon: 0.0, taxi: Default::default(), cache_version: CACHE_VERSION });
                }
            }
            "100" if t.len() >= 20 => if let Some(a) = apt.as_mut() {
                let p = |s: &str| s.parse::<f64>().unwrap_or(0.0);
                a.runways.push(Runway { width_m: p(t[1]), ends: [
                    RunwayEnd { name: t[8].into(), lat: p(t[9]), lon: p(t[10]) },
                    RunwayEnd { name: t[17].into(), lat: p(t[18]), lon: p(t[19]) } ] });
            },
            "1201" | "1202" | "1204" | "1300" => if apt.is_some() { taxi.line(&t); },
            code => if let (Some(a), Ok(c)) = (apt.as_mut(), code.parse::<u32>()) {
                let (kind, mhz) = if (1050..=1056).contains(&c) {
                    (FREQ_TYPES[(c - 1050) as usize], t.get(1).and_then(|v| v.parse::<f64>().ok()).map(|v| v / 1000.0))
                } else if (50..=56).contains(&c) {
                    (FREQ_TYPES[(c - 50) as usize], t.get(1).and_then(|v| v.parse::<f64>().ok()).map(|v| v / 100.0))
                } else { continue };
                if let Some(mhz) = mhz {
                    a.freqs.entry(kind.into()).or_default()
                        .push(Freq { mhz: (mhz * 1000.0).round() / 1000.0, name: t.get(2..).unwrap_or(&[]).join(" ") });
                }
            },
        }
    }
    let mut a = apt?;
    if a.runways.is_empty() { return None; }
    a.taxi = taxi.net;
    let n = (a.runways.len() * 2) as f64;
    a.lat = a.runways.iter().flat_map(|r| r.ends.iter()).map(|e| e.lat).sum::<f64>() / n;
    a.lon = a.runways.iter().flat_map(|r| r.ends.iter()).map(|e| e.lon).sum::<f64>() / n;
    Some(a)
}

/// Un code OACI valide : 3 à 7 lettres ou chiffres (sert aussi de nom de fichier de cache).
pub fn valid_icao(icao: &str) -> bool {
    (3..=7).contains(&icao.len()) && icao.chars().all(|c| c.is_ascii_alphanumeric())
}

pub fn load_airport(icao: &str, xplane_path: &str, cache_dir: &str) -> Option<Airport> {
    if !valid_icao(icao) { return None; }
    let _ = std::fs::create_dir_all(cache_dir);
    // un cache par version : les aéroports (portes, taxiways) ne sont pas les mêmes dans X-Plane 11 et 12
    let tag = if xplane_version(Path::new(xplane_path)) == 12 { ".xp12" } else { "" };
    let cache = Path::new(cache_dir).join(format!("{}{tag}.json", icao.to_uppercase()));
    if let Ok(txt) = std::fs::read_to_string(&cache) {
        if let Ok(a) = serde_json::from_str::<Airport>(&txt) {
            if a.cache_version >= CACHE_VERSION { return Some(a); }
        }
    }
    for f in find_apt_dat_files(Path::new(xplane_path)) {
        if let Some(a) = parse_airport_in_file(&f, icao) {
            let _ = std::fs::write(&cache, serde_json::to_string_pretty(&a).unwrap_or_default());
            return Some(a);
        }
    }
    None
}

// ------------------------------------------------------------------ logique piste
impl Airport {
    pub fn runway_ends(&self) -> Vec<End<'_>> {
        let mut out = vec![];
        for r in &self.runways {
            let (a, b) = (&r.ends[0], &r.ends[1]);
            let len = haversine_m(a.lat, a.lon, b.lat, b.lon);
            out.push(End { name: &a.name, brg: bearing_deg(a.lat, a.lon, b.lat, b.lon), length_m: len, rwy: r, thr: a, opp: b });
            out.push(End { name: &b.name, brg: bearing_deg(b.lat, b.lon, a.lat, a.lon), length_m: len, rwy: r, thr: b, opp: a });
        }
        out
    }

    /// Nom du seuil si l'avion est sur une piste (et aligné dessus si un cap est donné).
    pub fn runway_at(&self, lat: f64, lon: f64, hdg_true: Option<f64>) -> Option<String> {
        for e in self.runway_ends() {
            let (x2, y2) = local_xy(e.thr.lat, e.thr.lon, e.opp.lat, e.opp.lon);
            let (px, py) = local_xy(e.thr.lat, e.thr.lon, lat, lon);
            let l = x2.hypot(y2);
            if l < 1.0 { continue; }
            let along = (px * x2 + py * y2) / l;
            let cross = (px * y2 - py * x2).abs() / l;
            if (-60.0..=l + 60.0).contains(&along) && cross <= e.rwy.width_m / 2.0 + 10.0
                && hdg_true.is_none_or(|h| angle_diff(h, e.brg) < 35.0) {
                // sans cap : on nomme la piste entière (ex. « 09/27 »)
                return Some(match hdg_true {
                    Some(_) => e.name.to_string(),
                    None => format!("{}/{}", e.rwy.ends[0].name, e.rwy.ends[1].name),
                });
            }
        }
        None
    }

    /// Piste la plus face au vent ; par vent calme, la piste prévue ou la plus longue.
    pub fn preferred_runway(&self, wind: Option<(Option<f64>, f64)>, planned: Option<&str>) -> Option<String> {
        let ends = self.runway_ends();
        if ends.is_empty() { return planned.map(String::from); }
        match wind {
            Some((Some(dir), kt)) if kt >= 4.0 => ends.iter().max_by(|a, b| {
                let ha = ((dir - a.brg).to_radians().cos() * 100.0).round();
                let hb = ((dir - b.brg).to_radians().cos() * 100.0).round();
                ha.partial_cmp(&hb).unwrap().then(a.length_m.partial_cmp(&b.length_m).unwrap())
            }).map(|e| e.name.to_string()),
            _ => {
                if let Some(p) = planned.filter(|p| ends.iter().any(|e| e.name == *p)) {
                    return Some(p.to_string());
                }
                ends.iter().max_by(|a, b| a.length_m.partial_cmp(&b.length_m).unwrap()).map(|e| e.name.to_string())
            }
        }
    }

    /// Position par rapport à une piste : (distance au seuil en m, positive avant le seuil ;
    /// écart latéral en m, positif = à droite de l'axe en regardant vers la piste).
    pub fn position_vs_runway(&self, rwy: &str, lat: f64, lon: f64) -> Option<(f64, f64)> {
        let e = self.runway_ends().into_iter().find(|e| e.name == rwy)?;
        let (x2, y2) = local_xy(e.thr.lat, e.thr.lon, e.opp.lat, e.opp.lon);
        let (px, py) = local_xy(e.thr.lat, e.thr.lon, lat, lon);
        let l = x2.hypot(y2);
        let along = (px * x2 + py * y2) / l;
        let right = (px * y2 - py * x2) / l;
        Some((-along, right))
    }

    /// Piste vers laquelle l'avion est en finale (moins de 20 NM, cap à moins de 30°).
    pub fn final_runway(&self, lat: f64, lon: f64, hdg_true: f64) -> Option<String> {
        self.runway_ends().into_iter()
            .filter(|e| angle_diff(hdg_true, e.brg) < 30.0)
            .filter_map(|e| {
                let (dist, right) = self.position_vs_runway(e.name, lat, lon)?;
                (dist > -500.0 && dist < 37_000.0 && right.abs() < dist.max(500.0) * 0.25 + 300.0)
                    .then(|| (right.abs(), e.name.to_string()))
            })
            .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap())
            .map(|(_, n)| n)
    }

    pub fn freq_of(&self, kinds: &[&str]) -> Option<f64> {
        kinds.iter().find_map(|k| self.freqs.get(*k).and_then(|v| v.first()).map(|f| f.mhz))
    }
}

/// Position ATC correspondant à une fréquence COM1.
#[derive(Clone, Debug, PartialEq)]
pub struct Station { pub kind: String, pub icao: String, pub mhz: f64 }

/// Positions sans fréquence dans les données (Brest : ni Prévol ni Sol) : comme en vrai, un autre poste
/// de l'aéroport les assure (la Tour en général). On ne prend jamais la fréquence d'un autre aéroport et
/// on n'en invente jamais (« Sol 121.610 » de Paris donné à Brest, « Sol 121.900 » inventé, 19/12).
/// Renvoie les positions ajoutées, pour le journal (« GND→TWR »).
pub fn fill_missing_roles(a: &mut Airport) -> Vec<String> {
    let mut added = vec![];
    let rules: [(&str, &[&str]); 4] = [
        ("TWR", &["GND", "DEL", "APP"]),
        ("GND", &["TWR", "DEL", "APP"]),
        ("DEL", &["GND", "TWR", "APP"]),
        ("DEP", &["APP", "TWR"]),
    ];
    for (kind, from) in rules {
        if a.freqs.get(kind).is_some_and(|v| !v.is_empty()) { continue; }
        if let Some((src, v)) = from.iter().find_map(|k| a.freqs.get(*k).filter(|v| !v.is_empty()).map(|v| (*k, v.clone()))) {
            a.freqs.insert(kind.to_string(), v);
            added.push(format!("{kind}→{src}"));
        }
    }
    added
}

/// Toutes les positions d'un aéroport sur une fréquence (Brest : Tour, Départ, Sol et Prévol sur 120.100).
pub fn kinds_for_freq(mhz: f64, a: &Airport) -> Vec<String> {
    a.freqs.iter().filter(|(_, l)| l.iter().any(|f| (f.mhz - mhz).abs() < 0.004)).map(|(k, _)| k.clone()).collect()
}

pub fn station_for_freq(mhz: f64, airports: &[Option<&Airport>]) -> Option<Station> {
    for a in airports.iter().flatten() {
        for (kind, list) in &a.freqs {
            if list.iter().any(|f| (f.mhz - mhz).abs() < 0.004) {
                return Some(Station { kind: kind.clone(), icao: a.icao.clone(), mhz });
            }
        }
    }
    None
}

// ------------------------------------------------------------------ ILS (earth_nav.dat)
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Ils {
    pub runway: String,
    pub ident: String,
    pub mhz: f64,
    pub course_true: f64,
    pub gs_angle: Option<f64>,
    pub kind: String,
}

/// ILS de l'aéroport : Navigraph (« Custom Data ») en priorité, sinon données X-Plane.
pub fn load_ils(icao: &str, xplane_path: &str, cache_dir: &str) -> Vec<Ils> {
    if !valid_icao(icao) { return vec![]; }
    let cache = Path::new(cache_dir).join(format!("{}_ils.json", icao.to_uppercase()));
    if let Ok(txt) = std::fs::read_to_string(&cache) {
        if let Ok(v) = serde_json::from_str(&txt) { return v; }
    }
    let xp = Path::new(xplane_path);
    for f in [xp.join("Custom Data").join("earth_nav.dat"),
              xp.join("Resources").join("default data").join("earth_nav.dat")] {
        if !f.exists() { continue; }
        // diagnostic affiché dans la console : quel fichier, combien de lignes, quelle erreur
        let v = match parse_ils_in_file(&f, icao) {
            Ok((v, lines, matched)) => {
                crate::log("ILS", &format!("{icao} : {} — {lines} lignes lues, {matched} ligne(s) ILS/LOC/GS pour {icao}, {} ILS retenu(s)",
                                           f.display(), v.len()));
                v
            }
            Err(e) => { crate::log("ILS", &format!("{icao} : impossible de lire {} : {e}", f.display())); vec![] }
        };
        if !v.is_empty() {
            let _ = std::fs::create_dir_all(cache_dir);
            let _ = std::fs::write(&cache, serde_json::to_string_pretty(&v).unwrap_or_default());
            return v;
        }
    }
    crate::log("ILS", &format!("{icao} : aucun ILS trouvé dans les données de navigation de {}", xp.display()));
    vec![]
}

fn parse_ils_in_file(path: &Path, icao: &str) -> Result<(Vec<Ils>, usize, usize), String> {
    let f = File::open(path).map_err(|e| e.to_string())?;
    let (mut lines, mut matched) = (0usize, 0usize);
    let mut rd = BufReader::with_capacity(1 << 20, f);
    let mut buf = Vec::new();
    let mut out: Vec<Ils> = vec![];
    let mut gs: Vec<(String, f64)> = vec![];
    loop {
        match rd.read_until(b'\n', &mut buf) {
            Ok(0) => break,
            Ok(_) => lines += 1,
            Err(e) => return Err(format!("erreur de lecture ligne {lines} : {e}")),
        }
        // X-Plane aligne les codes à droite : « 4 » peut s'écrire « 4 » ou « ␣4 »
        let lead = buf.iter().take_while(|b| **b == b' ' || **b == b'\t').count();
        if matches!(buf.get(lead), Some(b'4' | b'5' | b'6')) && matches!(buf.get(lead + 1), Some(b' ' | b'\t')) {
            let line = String::from_utf8_lossy(&buf);
            let t: Vec<&str> = line.split_whitespace().collect();
            // code lat lon elev freq range bearing ident aéroport région piste nom...
            if t.len() >= 11 && t[8].eq_ignore_ascii_case(icao) {
                matched += 1;
                let freq: f64 = t[4].parse().unwrap_or(0.0);
                let brg: f64 = t[6].parse().unwrap_or(0.0);
                match t[0] {
                    "4" | "5" => out.push(Ils {
                        runway: t[10].into(), ident: t[7].into(), mhz: freq / 100.0,
                        course_true: brg.rem_euclid(360.0), gs_angle: None,
                        kind: if t[0] == "4" { "ILS".into() } else { "LOC".into() },
                    }),
                    _ => gs.push((t[10].to_string(), (brg / 1000.0).floor() / 100.0)),
                }
            }
        }
        buf.clear();
    }
    for (rwy, angle) in gs {
        if let Some(i) = out.iter_mut().find(|i| i.runway == rwy) { i.gs_angle = Some(angle); }
    }
    Ok((out, lines, matched))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aeroports_x_plane_12() {
        let base = std::env::temp_dir().join(format!("atcia-xp12-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let ead = base.join("Global Scenery/Global Airports/Earth nav data");
        std::fs::create_dir_all(&ead).unwrap();
        std::fs::write(ead.join("apt.dat"), "I\n1200 Version\n").unwrap();
        assert_eq!(xplane_version(&base), 12);
        assert!(find_apt_dat_files(&base).iter().any(|f| f.starts_with(base.join("Global Scenery"))));
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(xplane_version(Path::new("/nulle/part")), 11);
    }

    #[test]
    fn ils_parsing() {
        let dir = std::env::temp_dir().join("atc_ils_test");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("earth_nav.dat");
        std::fs::write(&f, "I\n1100 Version\n\
4  49.02 2.55 392 11055 18 266.900 IPNW LFPG LF 27L ILS-cat-III\n\
6  49.02 2.53 392 11055 10 300266.900 IPNW LFPG LF 27L GS\n\
4  33.94 -118.4 100 10930 18 249.0 ILAX KLAX K2 24R ILS-cat-III\n99\n").unwrap();
        let v = parse_ils_in_file(&f, "LFPG").unwrap().0;
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].runway, "27L");
        assert!((v[0].mhz - 110.55).abs() < 1e-9);
        assert_eq!(v[0].gs_angle, Some(3.0));
        assert!((v[0].course_true - 266.9).abs() < 1e-9);
    }
}
#[cfg(test)]
mod tests_xp11 {
    #[test]
    fn klax_1150() {
        let dir = std::env::temp_dir().join("atc_klax_test");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("earth_nav.dat");
        // lignes exactes du fichier X-Plane 11 de l'utilisateur (format 1150, fins de ligne Windows)
        std::fs::write(&f, "I\r\n1150 Version\r\n\
\x204  33.935347222 -118.424061111      98    11110    18  90622.980 ICFN KLAX K2 25R ILS-cat-II\r\n\
\x206  33.938297222 -118.386172222      98    11110    18 300262.980 ICFN KLAX K2 25R GS\r\n\
12  33.934688889 -118.423563889     105    11110    25      0.000 ICFN KLAX K2 LOS ANGELES INTL DME-ILS\r\n\
\x204  33.950669444 -118.397033333     108    11170    18  25642.969 IGPE KLAX K2 06R ILS-cat-I\r\n\
\x206  33.948141667 -118.429822222     108    11170    18 300082.969 IGPE KLAX K2 06R GS\r\n99\r\n").unwrap();
        let (v, lines, matched) = super::parse_ils_in_file(&f, "KLAX").unwrap();
        assert_eq!((v.len(), lines, matched), (2, 8, 4));
        assert!((v[0].course_true - 262.98).abs() < 0.01, "25R vers l'ouest : {}", v[0].course_true);
        assert!((v[1].course_true - 82.97).abs() < 0.01, "06R vers l'est : {}", v[1].course_true);
        assert!(super::parse_ils_in_file(&dir.join("absent.dat"), "KLAX").is_err());
    }
}
