//! Texte à prononcer : les chiffres restent écrits en chiffres à l'écran (« 121.650 », « FL120 »),
//! et sont transformés ici en mots, à la façon de la radio, juste avant la synthèse vocale.
//! Ainsi la voix (Piper ou Windows) n'a plus à deviner comment lire un nombre ou une abréviation.
use regex::{Captures, Regex};
use std::sync::OnceLock;

const FR: [&str; 10] = ["zéro", "un", "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "neuf"];
const EN: [&str; 10] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "niner"];
const NATO: [&str; 26] = ["Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot", "Golf", "Hotel", "India",
    "Juliett", "Kilo", "Lima", "Mike", "November", "Oscar", "Papa", "Québec", "Romeo", "Sierra", "Tango",
    "Uniform", "Victor", "Whiskey", "X-ray", "Yankee", "Zulu"];

fn digits(s: &str, fr: bool) -> String {
    s.chars().filter_map(|c| c.to_digit(10)).map(|d| if fr { FR[d as usize] } else { EN[d as usize] })
        .collect::<Vec<_>>().join(" ")
}

fn spell(letters: &str) -> String {
    letters.chars().filter(|c| c.is_ascii_alphabetic())
        .map(|c| NATO[(c.to_ascii_uppercase() as u8 - b'A') as usize]).collect::<Vec<_>>().join(" ")
}

struct Rules { freq: Regex, fl: Regex, rwy: Regex, code: Regex, hdg: Regex, qnh: Regex, call: Regex, units: Vec<(Regex, &'static str, &'static str)> }

fn rules() -> &'static Rules {
    static R: OnceLock<Rules> = OnceLock::new();
    R.get_or_init(|| Rules {
        // fréquences : 121.650, 118,7
        freq: Regex::new(r"\b(1[1-3]\d)[.,](\d{1,3})\b").unwrap(),
        // niveaux de vol : FL120, FL 350, niveau 120
        fl: Regex::new(r"(?i)\b(?:FL\s?|niveau\s+|flight level\s+)(\d{2,3})\b").unwrap(),
        // pistes : 27L, piste 09, runway 25R
        rwy: Regex::new(r"(?i)\b(piste|runway|rwy)\s+(\d{1,2})\s?([LRC])?\b|\b(\d{2})([LRC])\b").unwrap(),
        // transpondeur / QNH / cap suivis d'un nombre : lus chiffre par chiffre
        code: Regex::new(r"(?i)\b(transpondeur|squawk|code)\s+(\d{4})\b").unwrap(),
        hdg: Regex::new(r"(?i)\b(cap|heading)\s+(\d{3})\b").unwrap(),
        qnh: Regex::new(r"(?i)\b(QNH|altimètre|altimeter)\s+(\d{3,4})\b").unwrap(),
        // indicatif écrit en code (TN7, AFR1234, F-GKXA reste tel quel) : épelé
        call: Regex::new(r"\b([A-Z]{2,3})(\d{1,4})([A-Z]{0,2})\b").unwrap(),
        units: vec![
            (Regex::new(r"(?i)(\d)\s?ft\b").unwrap(), "$1 pieds", "$1 feet"),
            (Regex::new(r"(?i)(\d)\s?kts?\b").unwrap(), "$1 nœuds", "$1 knots"),
            (Regex::new(r"(?i)(\d)\s?NM\b").unwrap(), "$1 nautiques", "$1 miles"),
            (Regex::new(r"(\d)\s?hPa\b").unwrap(), "$1 hectopascals", "$1 hectopascals"),
            (Regex::new(r"(\d)\s?°").unwrap(), "$1 degrés", "$1 degrees"),
        ],
    })
}

/// Prépare un texte pour la voix (français si `fr`, sinon anglais).
pub fn for_voice(text: &str, fr: bool) -> String {
    let r = rules();
    let side = |c: &str| match (c.to_ascii_uppercase().as_str(), fr) {
        ("L", true) => " gauche", ("R", true) => " droite", ("C", true) => " centre",
        ("L", false) => " left", ("R", false) => " right", ("C", false) => " center", _ => "" };
    let mut t = r.freq.replace_all(text, |c: &Captures| {
        let dec = c[2].trim_end_matches('0');
        let dec = if dec.is_empty() { "0" } else { dec };
        format!("{} {} {}", digits(&c[1], fr), if fr { "décimal" } else { "decimal" }, digits(dec, fr))
    }).into_owned();
    t = r.fl.replace_all(&t, |c: &Captures| format!("{} {}", if fr { "niveau" } else { "flight level" }, digits(&c[1], fr))).into_owned();
    t = r.rwy.replace_all(&t, |c: &Captures| match c.get(2) {
        Some(n) => format!("{} {}{}", &c[1], digits(&format!("{:0>2}", n.as_str()), fr), c.get(3).map(|s| side(s.as_str())).unwrap_or("")),
        None => format!("{}{}", digits(&c[4], fr), side(&c[5])),
    }).into_owned();
    for re in [&r.code, &r.hdg, &r.qnh] {
        t = re.replace_all(&t, |c: &Captures| format!("{} {}", &c[1], digits(&c[2], fr))).into_owned();
    }
    t = r.call.replace_all(&t, |c: &Captures| {
        let tail = if c[3].is_empty() { String::new() } else { format!(" {}", spell(&c[3])) };
        format!("{} {}{}", spell(&c[1]), digits(&c[2], fr), tail)
    }).into_owned();
    for (re, f, e) in &r.units { t = re.replace_all(&t, if fr { *f } else { *e }).into_owned(); }
    t
}

/// La voix est-elle française ? (identifiant Piper fr_…, ou voix Windows française)
pub fn is_french_voice(engine: &str, name: &str) -> bool {
    if engine == "piper" { return name.starts_with("fr_"); }
    let n = name.to_lowercase();
    ["hortense", "julie", "paul", "french", "français", "fr-fr", "fr-ca", "denise", "henri"].iter().any(|k| n.contains(k))
        || name.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn radio_fr() {
        assert_eq!(for_voice("contactez le Sol 121.650", true), "contactez le Sol un deux un décimal six cinq");
        assert_eq!(for_voice("montez FL120", true), "montez niveau un deux zéro");
        assert_eq!(for_voice("alignez-vous piste 27L", true), "alignez-vous piste deux sept gauche");
        assert_eq!(for_voice("point d'arrêt 06R", true), "point d'arrêt zéro six droite");
        assert_eq!(for_voice("transpondeur 4521, TN7", true), "transpondeur quatre cinq deux un, Tango November sept");
        assert_eq!(for_voice("cap 270, QNH 1013", true), "cap deux sept zéro, QNH un zéro un trois");
        assert_eq!(for_voice("montez 5000 ft, 210 kt", true), "montez 5000 pieds, 210 nœuds");
        assert_eq!(for_voice("piste 9", true), "piste zéro neuf");
        // ce qui n'est pas un code reste inchangé
        assert_eq!(for_voice("Tahiti 7, autorisé décollage", true), "Tahiti 7, autorisé décollage");
    }
    #[test]
    fn radio_en() {
        assert_eq!(for_voice("contact tower 118.7, runway 25R", false), "contact tower one one eight decimal seven, runway two five right");
        assert!(is_french_voice("piper", "fr_FR-upmc-medium"));
        assert!(!is_french_voice("piper", "en_US-ryan-medium"));
    }
}
