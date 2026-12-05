//! Procédures de départ (SID) et d'arrivée (STAR) d'un aéroport, lues dans les fichiers CIFP d'X-Plane
//! (`Custom Data/CIFP/KLAX.dat` en priorité, sinon `Resources/default data/CIFP/KLAX.dat`).
//!
//! Lignes utiles : `SID:010,1,ORCKA4,RW25R,…` et `STAR:…` — type de route, nom, transition, point.
//! Les transitions « RW25R » ou « RW25B » (toutes les 25) indiquent les pistes.
use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Procedure {
    pub name: String,
    /// pistes desservies (« 25R », ou « 25B » pour toutes les 25)
    pub runways: Vec<String>,
    /// transitions côté route (« DAG », « SXC »)
    pub transitions: Vec<String>,
    /// tous les points de la procédure
    pub fixes: Vec<String>,
    /// contraintes publiées (altitude, vitesse) par point
    pub constraints: Vec<Constraint>,
}

/// Contrainte publiée sur un point : « WAKER : 6000 ft, 210 kt max ».
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Constraint {
    pub fix: String,
    /// "au-dessus" (+), "au-dessous" (-), "entre" (B) ou "à" (vide, @)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alt_type: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alt_ft: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alt2_ft: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed_kt: Option<i64>,
    /// coordonnées, si le point est trouvé dans les données de navigation
    #[serde(skip)]
    pub pos: Option<(f64, f64)>,
    /// branche de la procédure : transition d'entrée (« ZUUMA »), tronc commun (vide) ou piste (« RW06B »)
    #[serde(skip)]
    pub branch: String,
    /// ordre de vol des branches : 0 = première volée (transition d'une STAR, piste d'une SID), 1 = tronc commun, 2 = dernière
    #[serde(skip)]
    pub stage: u8,
}

impl Constraint {
    /// Texte court : « WAKER : 6000 ft ou plus, 210 kt max »
    pub fn text(&self) -> String {
        let mut parts = vec![];
        if let Some(a) = self.alt_ft {
            parts.push(match (self.alt_type, self.alt2_ft) {
                (Some("au-dessus"), _) => format!("{a} ft ou plus"),
                (Some("au-dessous"), _) => format!("{a} ft ou moins"),
                (Some("entre"), Some(b)) => format!("entre {} et {} ft", a.min(b), a.max(b)),
                _ => format!("{a} ft"),
            });
        }
        if let Some(v) = self.speed_kt { parts.push(format!("{v} kt max")); }
        format!("{} : {}", self.fix, parts.join(", "))
    }
}

/// Altitude CIFP : « 06000 », « FL120 » → pieds.
fn cifp_alt(f: &str) -> Option<i64> {
    let f = f.trim();
    let n = if let Some(fl) = f.strip_prefix("FL") { fl.parse::<i64>().ok()? * 100 } else { f.parse::<i64>().ok()? };
    (500..=45000).contains(&n).then_some(n)
}

/// Contrainte d'une ligne CIFP (champs 22 à 27 : type d'altitude, altitude 1 et 2, altitude de transition,
/// type de vitesse, vitesse limite). Lecture prudente : un champ illisible est ignoré.
fn constraint_of(f: &[&str]) -> Option<Constraint> {
    let fix = f.get(4)?.trim();
    if fix.is_empty() || fix.starts_with("RW") { return None; }
    let desc = f.get(22).map(|d| d.trim()).unwrap_or("");
    let alt = f.get(23).and_then(|a| cifp_alt(a));
    let alt2 = f.get(24).and_then(|a| cifp_alt(a));
    let speed = f.get(27).and_then(|v| v.trim().parse::<i64>().ok()).filter(|v| (100..=350).contains(v));
    let alt_type = alt.map(|_| match desc { "+" => "au-dessus", "-" => "au-dessous", "B" => "entre", _ => "à" });
    if alt.is_none() && speed.is_none() { return None; }
    let branch = f.get(3).map(|t| t.trim()).filter(|t| *t != "ALL").unwrap_or("").to_string();
    // type de route ARINC 424 : 1/4 = première branche volée, 2/5 = tronc commun, 3/6 = dernière
    let stage = match f.get(1).map(|t| t.trim()) { Some("1" | "4" | "7" | "F") => 0, Some("3" | "6" | "9" | "S") => 2, _ => 1 };
    Some(Constraint { fix: fix.to_string(), alt_type, alt_ft: alt, alt2_ft: if desc == "B" { alt2 } else { None },
                      speed_kt: speed, pos: None, branch, stage })
}

#[derive(Default, Debug)]
pub struct Procedures {
    pub sids: Vec<Procedure>,
    pub stars: Vec<Procedure>,
    /// approches aux instruments (ILS, RNAV, LOC...) : nom CIFP (« I06R ») et leurs contraintes
    pub approaches: Vec<Procedure>,
}

/// « I06R » → (« ILS », « 06R ») ; « R25LZ » → (« RNAV », « 25L »).
pub fn approach_kind(name: &str) -> (&'static str, Option<String>) {
    let kind = match name.chars().next() {
        Some('I') => "ILS", Some('L') => "LOC", Some('R') | Some('H') => "RNAV", Some('D') => "VOR DME",
        Some('V') => "VOR", Some('N') => "NDB", Some('X') => "LDA", Some('P') => "GLS", _ => "approche",
    };
    let rest: String = name.chars().skip(1).collect();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.len() != 2 { return (kind, None); }
    let side = rest.chars().nth(2).filter(|c| matches!(c, 'L' | 'R' | 'C')).map(String::from).unwrap_or_default();
    (kind, Some(format!("{digits}{side}")))
}

/// Approche pour une piste : l'ILS de préférence.
pub fn approach_for<'a>(list: &'a [Procedure], rwy: &str) -> Option<&'a Procedure> {
    let rwy = rwy.trim_start_matches('0');
    let serves = |p: &&Procedure| approach_kind(&p.name).1.is_some_and(|r| r.trim_start_matches('0') == rwy);
    list.iter().filter(serves).find(|p| p.name.starts_with('I')).or_else(|| list.iter().find(serves))
}

/// Contraintes d'une approche pour cette route : la transition que la route nomme (FIM) ou, sinon, celle qui
/// partage le plus de points avec elle (WAKER, KILIE), puis le segment final. Les autres transitions (EXERT →
/// KRSPI 4000) sont écartées ; sans transition reconnue, seul le segment final compte.
pub fn approach_constraints(a: &Procedure, route: &[String]) -> Vec<Constraint> {
    let in_route = |x: &str| route.iter().any(|w| w.eq_ignore_ascii_case(x));
    let t = a.transitions.iter().find(|t| in_route(t)).cloned().or_else(|| {
        a.transitions.iter().map(|t| (t, a.constraints.iter().filter(|c| c.branch == *t && in_route(&c.fix)).count()))
            .filter(|(_, n)| *n > 0).max_by_key(|(_, n)| *n).map(|(t, _)| t.clone())
    });
    let mut out: Vec<Constraint> = vec![];
    for stage in 0..=1 {
        for c in a.constraints.iter().filter(|c| c.stage == stage) {
            let keep = if c.branch.is_empty() { true } else { t.as_deref() == Some(c.branch.as_str()) };
            if keep && !out.iter().any(|x| x.fix == c.fix) { out.push(c.clone()); }
        }
    }
    out
}

pub fn parse(text: &str) -> Procedures {
    let mut out = Procedures::default();
    // approches : branches arrivées au seuil (« I06R/ » ) ; les branches qui suivent sont la remise de gaz
    let mut past_rwy: Vec<String> = vec![];
    for line in text.lines() {
        let (list, rest) = if let Some(r) = line.strip_prefix("SID:") { (&mut out.sids, r) }
                           else if let Some(r) = line.strip_prefix("STAR:") { (&mut out.stars, r) }
                           else if let Some(r) = line.strip_prefix("APPCH:") { (&mut out.approaches, r) }
                           else { continue };
        let f: Vec<&str> = rest.split(',').map(str::trim).collect();
        if f.len() < 5 || f[2].is_empty() { continue; }
        let (name, trans, fix) = (f[2], f[3], f[4]);
        let p = match list.iter_mut().position(|p| p.name == name) {
            Some(i) => &mut list[i],
            None => { list.push(Procedure { name: name.into(), runways: vec![], transitions: vec![], fixes: vec![], constraints: vec![] }); list.last_mut().unwrap() }
        };
        if let Some(r) = trans.strip_prefix("RW") {
            if !r.is_empty() && !p.runways.iter().any(|x| x == r) { p.runways.push(r.to_string()); }
        } else if !trans.is_empty() && trans != "ALL" && !p.transitions.iter().any(|x| x == trans) {
            p.transitions.push(trans.to_string());
        }
        let appch = line.starts_with("APPCH:");
        let key = format!("{name}/{trans}");
        // approche : le seuil de piste et tout ce qui le suit (remise de gaz, AMTRA 3000) ne sont pas des contraintes
        if appch && (past_rwy.contains(&key) || fix.starts_with("RW")) {
            if !past_rwy.contains(&key) { past_rwy.push(key); }
            continue;
        }
        if !fix.is_empty() && !p.fixes.iter().any(|x| x == fix) { p.fixes.push(fix.to_string()); }
        if let Some(mut c) = constraint_of(&f) {
            // approche : transition (type A) volée avant le segment final
            if appch { c.stage = if f.get(1) == Some(&"A") { 0 } else { 1 }; }
            if !p.constraints.iter().any(|x| x.fix == c.fix && x.branch == c.branch) { p.constraints.push(c); }
        }
    }
    out
}

/// La branche « RW06B » (toutes les 06) ou « RW06R » sert-elle la piste « 06R » ?
fn branch_serves(branch: &str, rwy: &str) -> bool {
    let Some(b) = branch.strip_prefix("RW") else { return false };
    let norm = |x: &str| x.trim_start_matches('0').to_uppercase();
    let (b, r) = (norm(b), norm(rwy));
    if let Some(digits) = b.strip_suffix('B') { return r.trim_end_matches(['L', 'R', 'C']) == digits; }
    b == r
}

impl Procedure {
    /// Contraintes de la seule branche volée, dans l'ordre de vol : transition d'entrée choisie (aucune si `None`),
    /// tronc commun, puis branche de la piste. Les autres transitions et les autres pistes sont écartées.
    pub fn branch_constraints(&self, rwy: &str, transition: Option<&str>) -> Vec<Constraint> {
        let keep = |c: &&Constraint| {
            if c.branch.is_empty() { return true; }
            if c.branch.starts_with("RW") { return branch_serves(&c.branch, rwy); }
            transition.is_some_and(|t| t.eq_ignore_ascii_case(&c.branch))
        };
        let mut out: Vec<Constraint> = vec![];
        for stage in 0..=2 {
            for c in self.constraints.iter().filter(|c| c.stage == stage).filter(keep) {
                if !out.iter().any(|x| x.fix == c.fix) { out.push(c.clone()); }
            }
        }
        out
    }
}

/// Coordonnées des points cités, lues dans earth_fix.dat et earth_nav.dat d'X-Plane ;
/// en cas d'homonymes, le plus proche de (lat, lon).
pub fn locate(xplane_path: &str, names: &[String], near: (f64, f64)) -> std::collections::HashMap<String, (f64, f64)> {
    use std::collections::HashMap;
    let mut best: HashMap<String, ((f64, f64), f64)> = HashMap::new();
    if names.is_empty() { return HashMap::new(); }
    let want: std::collections::HashSet<&str> = names.iter().map(|s| s.as_str()).collect();
    let xp = Path::new(xplane_path);
    for base in [xp.join("Custom Data"), xp.join("Resources").join("default data")] {
        let mut consider = |id: &str, lat: f64, lon: f64| {
            if !want.contains(id) { return; }
            let d = crate::airport::haversine_m(lat, lon, near.0, near.1);
            if d > 400_000.0 { return; }
            let e = best.entry(id.to_string()).or_insert(((lat, lon), d));
            if d < e.1 { *e = ((lat, lon), d); }
        };
        if let Ok(t) = std::fs::read_to_string(base.join("earth_fix.dat")) {
            for l in t.lines() {
                let w: Vec<&str> = l.split_whitespace().collect();
                if w.len() >= 3 { if let (Ok(a), Ok(b)) = (w[0].parse(), w[1].parse()) { consider(w[2], a, b); } }
            }
        }
        if let Ok(t) = std::fs::read_to_string(base.join("earth_nav.dat")) {
            for l in t.lines() {
                let w: Vec<&str> = l.split_whitespace().collect();
                if w.len() >= 8 && matches!(w[0], "2" | "3" | "12" | "13") {
                    if let (Ok(a), Ok(b)) = (w[1].parse(), w[2].parse()) { consider(w[7], a, b); }
                }
            }
        }
        if !best.is_empty() { break; }
    }
    best.into_iter().map(|(k, (p, _))| (k, p)).collect()
}

pub fn load(xplane_path: &str, icao: &str) -> Option<Procedures> {
    if !crate::airport::valid_icao(icao) { return None; }
    let xp = Path::new(xplane_path);
    for dir in [xp.join("Custom Data").join("CIFP"), xp.join("Resources").join("default data").join("CIFP")] {
        if let Ok(t) = std::fs::read_to_string(dir.join(format!("{}.dat", icao.to_uppercase()))) {
            return Some(parse(&t));
        }
    }
    None
}

/// La procédure dessert-elle cette piste ? (« 25B » couvre 25L, 25R et 25C ; sans piste : toutes)
fn serves(p: &Procedure, rwy: &str) -> bool {
    if p.runways.is_empty() { return true; }
    let num: String = rwy.chars().take_while(|c| c.is_ascii_digit()).collect();
    p.runways.iter().any(|r| r == rwy || *r == format!("{num}B") || *r == num)
}

/// Choix d'une procédure : celle citée dans la route, sinon celle qui passe par un point de la route.
/// Renvoie (procédure, transition éventuelle) et la liste des autres possibles pour cette piste.
pub fn choose<'a>(list: &'a [Procedure], rwy: &str, route: &[String], from_end: bool) -> (Option<(&'a Procedure, Option<String>)>, Vec<&'a str>) {
    let ok: Vec<&Procedure> = list.iter().filter(|p| serves(p, rwy)).collect();
    let names: Vec<&str> = ok.iter().map(|p| p.name.as_str()).take(8).collect();
    // points de la route, dans l'ordre où on les rencontre (depuis la fin pour une arrivée)
    let mut pts: Vec<&String> = route.iter().collect();
    if from_end { pts.reverse(); }
    if let Some(p) = ok.iter().find(|p| route.iter().any(|w| w.eq_ignore_ascii_case(&p.name))) {
        let t = p.transitions.iter().find(|t| route.iter().any(|w| w.eq_ignore_ascii_case(t))).cloned();
        return (Some((p, t)), names);
    }
    // sans nom : la procédure qui partage le plus de points avec la route (ZUUMA2 a ZUUMA et WAKER, DOWNE4 seulement
    // WAKER) ; à égalité, celle qui contient le point le plus proche de la fin (arrivée) ou du début (départ)
    let has = |p: &Procedure, w: &str| p.fixes.iter().chain(p.transitions.iter()).any(|f| f.eq_ignore_ascii_case(w));
    let best = ok.iter().map(|p| {
        let n = pts.iter().filter(|w| has(p, w)).count();
        let first = pts.iter().position(|w| has(p, w)).unwrap_or(usize::MAX);
        (p, n, first)
    }).filter(|(_, n, _)| *n > 0).max_by(|a, b| a.1.cmp(&b.1).then(b.2.cmp(&a.2)));
    match best {
        Some((p, _, _)) => {
            let t = p.transitions.iter().find(|t| route.iter().any(|w| w.eq_ignore_ascii_case(t))).cloned();
            (Some((p, t)), names)
        }
        None => (None, names),
    }
}

#[cfg(test)]
mod constraint_tests {
    use super::*;
    #[test]
    fn contraintes_star() {
        let t = "STAR:010,2,ANJLL4,RW25B,ANJLL,K2,D,C,E  , ,   ,IF, , , , , , , , , , ,+,15000,     ,18000, ,250, , , , , ,0,N,S;\n\
                 STAR:020,2,ANJLL4,RW25B,WAKER,K2,P,C,E  , ,   ,TF, , , , , , , , , , , ,06000,     ,     ,-,210, , , , , ,0,N,S;\n\
                 STAR:030,2,ANJLL4,RW25B,FOOBA,K2,P,C,E  , ,   ,TF, , , , , , , , , , ,B,FL120,09000,     , ,   , , , , , ,0,N,S;\n\
                 STAR:040,2,ANJLL4,RW25B,RW25R,K2,P,G,E  , ,   ,TF, , , , , , , , , , , ,     ,     ,     , ,   , , , , , ,0,N,S;";
        let p = parse(t);
        let ap = parse("APPCH:010,A,I06R,OTES,OTES,K2,P,C,E  , ,   ,IF, , , , , , , , , , ,+,03600,     ,18000, ,   , , , , , ,0,N,S;\n\
                        APPCH:020,I,I06R, ,GIGII,K2,P,C,E F, ,   ,CF, , , , , , , , , , ,G,01800,     ,     , ,   , , , , , ,0,N,S;");
        assert_eq!(ap.approaches[0].constraints.len(), 2);
        assert_eq!(ap.approaches[0].constraints[0].text(), "OTES : 3600 ft ou plus");
        assert_eq!(approach_kind("I06R"), ("ILS", Some("06R".into())));
        assert_eq!(approach_kind("R25LZ"), ("RNAV", Some("25L".into())));
        assert_eq!(approach_for(&ap.approaches, "6R").map(|p| p.name.as_str()), Some("I06R"));
        let c = &p.stars[0].constraints;
        assert_eq!(c.len(), 3);
        assert_eq!(c[0].text(), "ANJLL : 15000 ft ou plus, 250 kt max");
        assert_eq!(c[1].text(), "WAKER : 6000 ft, 210 kt max");
        assert_eq!(c[2].text(), "FOOBA : entre 9000 et 12000 ft");
        assert!(parse("STAR:010,2,X,RW25B,Y").stars[0].constraints.is_empty());
    }
}

#[cfg(test)]
mod klax_tests {
    use super::*;
    // extrait du vrai KLAX.dat (CIFP X-Plane) : ZUUMA2 et DOWNE4 (passent par WAKER), ILS 06R avec ses transitions
    const KLAX: &str = include_str!("../tests/data/KLAX_extrait.dat");
    fn words(s: &str) -> Vec<String> { s.split_whitespace().map(String::from).collect() }
    #[test]
    fn route_fim_zuuma_waker_kilie() {
        let p = parse(KLAX);
        let route = words("FIM ZUUMA WAKER KILIE");
        let (c, _) = choose(&p.stars, "06R", &route, true);
        let (star, t) = c.unwrap();
        assert_eq!((star.name.as_str(), t), ("ZUUMA2", None));
        let mut cons: Vec<Constraint> = star.branch_constraints("06R", None).into_iter()
            .filter(|c| route.iter().any(|w| *w == c.fix)).collect();
        let a = approach_for(&p.approaches, "06R").unwrap();
        for c in approach_constraints(a, &route) { if !cons.iter().any(|x| x.fix == c.fix) { cons.push(c); } }
        let got: Vec<String> = cons.iter().map(|c| format!("{}:{}", c.fix, c.alt_ft.unwrap_or(0))).collect();
        // ni KRSPI (transition EXERT), ni le seuil, ni AMTRA (remise de gaz)
        assert_eq!(got, vec!["ZUUMA:11000", "WAKER:6000", "KILIE:5600", "OTTES:3600", "GUPPI:1800"]);
    }
}

#[cfg(test)]
mod branch_tests {
    use super::*;
    // arrivée à branches : deux transitions d'entrée, un tronc commun, une branche par sens de piste
    const DOWNE: &str = "\
STAR:010,1,DOWNE4,ZUUMA,ZUUMA,K2,E,A,E  , ,   ,IF, , , , , , , , , , ,+,11000,     ,18000, ,   , , , , , ,0,N,S;
STAR:020,1,DOWNE4,ZUUMA,CHATY,K2,E,A,E  , ,   ,TF, , , , , , , , , , ,+,05400,     ,18000, ,   , , , , , ,0,N,S;
STAR:010,1,DOWNE4,HEC,HEC,K2,D,A,E  , ,   ,IF, , , , , , , , , , ,+,12000,     ,18000, ,   , , , , , ,0,N,S;
STAR:010,2,DOWNE4,ALL,DOWNE,K2,E,A,E  , ,   ,TF, , , , , , , , , , ,+,08000,     ,18000, ,   , , , , , ,0,N,S;
STAR:010,3,DOWNE4,RW06B,WAKER,K2,E,A,E  , ,   ,TF, , , , , , , , , , , ,06000,     ,18000,-,210, , , , , ,0,N,S;
STAR:020,3,DOWNE4,RW06B,KILIE,K2,E,A,E  , ,   ,TF, , , , , , , , , , ,+,05600,     ,18000, ,   , , , , , ,0,N,S;
STAR:010,3,DOWNE4,RW24B,KRSPI,K2,E,A,E  , ,   ,TF, , , , , , , , , , , ,04000,     ,18000, ,   , , , , , ,0,N,S;
STAR:020,3,DOWNE4,RW24B,WAKER,K2,E,A,E  , ,   ,TF, , , , , , , , , , , ,07000,     ,18000, ,   , , , , , ,0,N,S;";
    fn words(s: &str) -> Vec<String> { s.split_whitespace().map(String::from).collect() }
    #[test]
    fn branche_zuuma_06r() {
        let p = parse(DOWNE);
        let star = &p.stars[0];
        // transition trouvée même si un simple point (KILIE) vient avant elle depuis la fin de la route
        let (c, _) = choose(&p.stars, "06R", &words("FIM ZUUMA WAKER KILIE"), true);
        let (sel, t) = c.unwrap();
        assert_eq!((sel.name.as_str(), t.as_deref()), ("DOWNE4", Some("ZUUMA")));
        let fixes: Vec<String> = star.branch_constraints("06R", Some("ZUUMA")).iter().map(|c| format!("{}:{}", c.fix, c.alt_ft.unwrap())).collect();
        assert_eq!(fixes, vec!["ZUUMA:11000", "CHATY:5400", "DOWNE:8000", "WAKER:6000", "KILIE:5600"]);
        // ni KRSPI (pistes 24), ni HEC (autre transition), ni WAKER à 7000
        let all = star.branch_constraints("24L", None);
        assert_eq!(all.iter().map(|c| c.fix.as_str()).collect::<Vec<_>>(), vec!["DOWNE", "KRSPI", "WAKER"]);
        assert_eq!(all[2].alt_ft, Some(7000));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CIFP: &str = "\
SID:010,1,ORCKA4,RW25R,LAXX1,K2,D,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,
SID:020,1,ORCKA4,RW24L,LAXX2,K2,D,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,
SID:030,2,ORCKA4,,ORCKA,K2,D,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,
SID:040,3,ORCKA4,DAG,DAG,K2,D,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,
SID:010,1,GARDY4,RW06B,GARDY,K2,D,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,
STAR:010,1,ANJLL4,SXC,SXC,K2,D,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,
STAR:020,2,ANJLL4,,ANJLL,K2,D,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,
STAR:030,3,ANJLL4,RW25B,FIM,K2,D,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,
APPCH:010,A,I25R,,FIM,K2,D,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,";
    #[test]
    fn sid_star() {
        let p = parse(CIFP);
        assert_eq!(p.sids.len(), 2);
        assert_eq!(p.sids[0].runways, vec!["25R", "24L"]);
        assert_eq!(p.sids[0].transitions, vec!["DAG"]);
        let route: Vec<String> = ["DAG", "J146", "PGS"].iter().map(|s| s.to_string()).collect();
        let (c, names) = choose(&p.sids, "25R", &route, false);
        let (sid, t) = c.unwrap();
        assert_eq!((sid.name.as_str(), t.as_deref()), ("ORCKA4", Some("DAG")));
        assert_eq!(names, vec!["ORCKA4"]);
        let (c, names) = choose(&p.sids, "06L", &route, false);
        assert!(c.is_none());
        assert_eq!(names, vec!["GARDY4"]);
        let arr: Vec<String> = ["PGS", "SXC", "FIM"].iter().map(|s| s.to_string()).collect();
        let (c, _) = choose(&p.stars, "25L", &arr, true);
        assert_eq!(c.unwrap().0.name, "ANJLL4");
    }
}
