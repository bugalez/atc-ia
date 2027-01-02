//! Correction de ce que la reconnaissance vocale a compris.
//!
//! La reconnaissance déforme souvent les mêmes mots : l'indicatif (« Taichi sept »,
//! « Taïti 7 »), les codes OACI (« Clax » pour KLAX), « IFR », « Prévol »...
//! On connaît le vol (indicatif, aéroports, stations) : on remplace les mots
//! proches par les bons, puis on applique les corrections personnelles du pilote.
use regex::Regex;

pub struct Corrector {
    /// mot de l'indicatif (« Tahiti ») et son numéro (« 7 »)
    cs_word: String,
    cs_num: String,
    icaos: Vec<String>,
    /// mots à reconnaître malgré une petite déformation : (forme normalisée, forme correcte)
    words: Vec<(String, String)>,
    rules: Vec<(Regex, String)>,
    /// corrections du pilote : appliquées avant et après les corrections automatiques
    user: Vec<(Regex, String)>,
    /// prononciations de l'indicatif complet : (son, son du numéro, nombre de mots)
    cs_sounds: Vec<(String, String, usize)>,
    /// points des procédures (WAKER, GUPPI…) : (forme normalisée, nom)
    fixes: Vec<(String, String)>,
}

/// minuscules, sans accents ni h, lettres doublées fusionnées : « Taïti », « Tahiti » -> « taiti »
fn norm(w: &str) -> String {
    let mut out = String::new();
    for c in w.to_lowercase().chars() {
        let c = match c {
            'à' | 'â' | 'ä' => 'a', 'é' | 'è' | 'ê' | 'ë' => 'e', 'î' | 'ï' | 'y' => 'i',
            'ô' | 'ö' => 'o', 'ù' | 'û' | 'ü' => 'u', 'ç' => 's', c => c,
        };
        if c == 'h' || !c.is_alphanumeric() { continue; }
        if out.ends_with(c) { continue; }
        out.push(c);
    }
    out
}

/// prononciation approximative d'un code OACI : « Clax », « Klaax » -> « klaks »
fn sound(w: &str) -> String {
    let n = norm(w).replace(['c', 'q'], "k").replace('x', "ks");
    let mut out = String::new();
    for c in n.chars() { if !out.ends_with(c) { out.push(c); } }
    out
}

/// Mots courants jamais remplacés par un nom de point (« Plus, collationne » n'est pas « PLLUT »).
const COMMON: &[&str] = &["plus", "tout", "tous", "toute", "cap", "pour", "sous", "vers", "puis", "avec", "bien", "train",
    "volet", "volets", "piste", "pistes", "point", "points", "nous", "vous", "elle", "est", "sont", "pas", "mais", "donc",
    "alors", "aussi", "encore", "deja", "apres", "avant", "entre", "dans", "bon", "bonne", "merci", "check", "checked",
    "fuel", "trim", "flaps", "gear", "landing", "takeoff", "cabin", "call", "doors", "auto", "seat", "belts", "sign",
    "on", "off", "set", "armed", "completed", "parking", "brake", "lights", "radio", "contact", "tower", "ground",
    "chose", "faire", "fait", "faut", "peux", "veux", "quand", "comme", "votre", "notre", "monte", "descend", "descends",
    "gauche", "droite", "moteur", "moteurs", "vitesse", "altitude", "niveau", "vent", "nord", "ouest", "sud", "porte", "portes"];

/// Son « à la française » d'un mot : h muet, lettres doublées, e et s finaux muets (« hôtesse » = OTTES).
fn fr_sound(w: &str) -> String {
    let n = norm(w).replace("ph", "f").replace("qu", "k").replace(['c', 'q'], "k").replace('y', "i");
    let n = n.strip_prefix('h').unwrap_or(&n).to_string();
    let mut out = String::new();
    for c in n.chars() { if !out.ends_with(c) { out.push(c); } }
    while out.len() > 3 && (out.ends_with('e') || out.ends_with('s')) { out.pop(); }
    out
}

fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Prononciation simplifiée (français) : « Taitisset », « Tahiti sept » -> « taitiset ».
pub fn phon(w: &str) -> String {
    let low = w.to_lowercase();
    // nombres : chiffres et mots ramenés à leur son
    let num = |t: &str| -> Option<&'static str> {
        Some(match t {
            "0" | "zéro" | "zero" => "sero", "1" | "un" | "une" => "un", "2" | "deux" => "de", "3" | "trois" => "troa",
            "4" | "quatre" => "katr", "5" | "cinq" => "sink", "6" | "six" => "sis", "7" | "sept" => "set",
            "8" | "huit" => "uit", "9" | "neuf" => "nef", "10" | "dix" => "dis", "17" => "diset", _ => return None,
        })
    };
    if let Some(n) = num(&low) { return n.to_string(); }
    if low.chars().all(|c| c.is_ascii_digit()) {
        return low.chars().filter_map(|c| num(&c.to_string())).collect();
    }
    let mut t = String::new();
    for c in low.chars() {
        t.push(match c {
            'à' | 'â' | 'ä' => 'a', 'é' | 'è' | 'ê' | 'ë' => 'e', 'î' | 'ï' | 'y' => 'i',
            'ô' | 'ö' => 'o', 'ù' | 'û' | 'ü' => 'u', 'ç' => 's', 'z' => 's', c => c,
        });
    }
    let t = t.replace("ph", "f").replace("qu", "k").replace("eau", "o").replace("au", "o").replace("eu", "e")
        .replace("ce", "se").replace("ci", "si").replace('c', "k").replace('x', "ks").replace('h', "");
    let mut out = String::new();
    for c in t.chars().filter(|c| c.is_alphanumeric()) { if !out.ends_with(c) { out.push(c); } }
    // lettres finales muettes
    while out.len() > 2 && (out.ends_with('e') || out.ends_with('s')) { out.pop(); }
    out
}

/// Un mot épelé en lettres/chiffres : « tango » -> t, « ène » -> n, « sept » -> 7, « TNT7 » -> tnt7.
fn spell(w: &str) -> String {
    let low = w.to_lowercase();
    let letter = match low.as_str() {
        "tango" | "té" | "tê" | "thé" => "t", "november" | "ène" | "enne" | "haine" => "n", "alpha" => "a", "bravo" | "bé" => "b",
        "charlie" | "cé" => "c", "delta" | "dé" => "d", "echo" => "e", "foxtrot" | "effe" => "f", "golf" | "gé" => "g",
        "hotel" | "ache" => "h", "india" => "i", "juliett" | "juliet" | "ji" => "j", "kilo" | "ka" => "k", "lima" | "elle" => "l",
        "mike" | "emme" => "m", "oscar" => "o", "papa" | "pé" => "p", "quebec" => "q", "romeo" | "erre" => "r",
        "sierra" | "esse" => "s", "uniform" => "u", "victor" | "vé" => "v", "whiskey" => "w", "xray" | "ixe" => "x",
        "yankee" => "y", "zulu" | "zède" => "z",
        "zéro" | "zero" => "0", "un" => "1", "deux" => "2", "trois" => "3", "quatre" => "4", "cinq" => "5", "six" => "6",
        "sept" => "7", "huit" => "8", "neuf" => "9",
        _ => return low.chars().filter(|c| c.is_ascii_alphanumeric()).collect(),
    };
    letter.to_string()
}

/// Nombre dit en toutes lettres (0 à 99) : « vingt-cinq », « trente et un », « zéro sept ».
fn fr_number(words: &[&str]) -> Option<(u32, usize)> {
    let unit = |w: &str| ["zéro", "un", "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "neuf"].iter()
        .position(|u| *u == w).map(|p| p as u32);
    let w0 = words.first()?.to_lowercase();
    if let Ok(n) = w0.parse::<u32>() { return (n < 100).then_some((n, 1)); }
    if let Some(i) = TEENS.iter().position(|t| *t == w0) { return Some((10 + i as u32, 1)); }
    if let Some(d) = TENS.iter().position(|t| !t.is_empty() && *t == w0) {
        let mut n = d as u32 * 10;
        let w1 = words.get(1).map(|w| w.to_lowercase()).unwrap_or_default();
        if w1 == "et" && words.get(2).is_some_and(|w| w.eq_ignore_ascii_case("un")) { return Some((n + 1, 3)); }
        if let Some(u) = unit(&w1).filter(|u| *u > 0) { n += u; return Some((n, 2)); }
        return Some((n, 1));
    }
    if let Some(u) = unit(&w0) {
        // « zéro sept » -> 07 ; « deux cinq » -> 25
        if let Some(u2) = words.get(1).and_then(|w| unit(&w.to_lowercase())) { return Some((u * 10 + u2, 2)); }
        return Some((u, 1));
    }
    None
}

const DIGITS: [&str; 10] = ["zéro", "un", "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "neuf"];
const TENS: [&str; 10] = ["", "dix", "vingt", "trente", "quarante", "cinquante", "soixante", "", "", ""];
const TEENS: [&str; 10] = ["dix", "onze", "douze", "treize", "quatorze", "quinze", "seize", "dix-sept", "dix-huit", "dix-neuf"];

/// façons de dire un numéro d'indicatif : « 42 » -> « quatre deux », « quarante-deux »
fn spoken_numbers(n: &str) -> Vec<String> {
    let mut v = vec![n.chars().filter_map(|c| c.to_digit(10)).map(|d| DIGITS[d as usize]).collect::<Vec<_>>().join(" ")];
    if let Ok(x) = n.parse::<usize>() {
        let s = match x {
            0..=9 => None,
            10..=19 => Some(TEENS[x - 10].to_string()),
            20..=69 if x % 10 == 0 => Some(TENS[x / 10].to_string()),
            20..=69 if x % 10 == 1 => Some(format!("{} et un", TENS[x / 10])),
            20..=69 => Some(format!("{}-{}", TENS[x / 10], DIGITS[x % 10])),
            _ => None,
        };
        if let Some(s) = s { v.push(s.clone()); v.push(s.replace('-', " ")); }
    }
    v.retain(|s| !s.is_empty());
    v
}

impl Corrector {
    /// `callsign` : indicatif parlé (« Tahiti 7 ») ; `user_rules` : lignes « entendu = correct ».
    pub fn new(callsign: &str, icaos: &[String], stations: &[&str], user_rules: &str) -> Corrector {
        let (cs_word, cs_num) = match callsign.trim().rsplit_once(' ') {
            Some((w, n)) if n.chars().all(|c| c.is_ascii_digit()) => (w.to_string(), n.to_string()),
            _ => {
                // indicatif compact : « TN7 » -> « TN » + « 7 »
                let c = callsign.trim();
                let split = c.find(|ch: char| ch.is_ascii_digit()).unwrap_or(c.len());
                let (w, n) = c.split_at(split);
                if (1..=3).contains(&w.len()) && w.chars().all(|ch| ch.is_ascii_alphabetic())
                    && !n.is_empty() && n.chars().all(|ch| ch.is_ascii_digit()) {
                    (w.to_uppercase(), n.to_string())
                } else { (c.to_string(), String::new()) }
            }
        };
        let mut words: Vec<(String, String)> = vec![];
        for w in cs_word.split_whitespace().chain(stations.iter().copied()) {
            if w.chars().count() >= 5 { words.push((norm(w), w.to_string())); }
        }
        for w in ["clairance", "transpondeur", "collationne", "approche", "décollage", "alignement"] {
            words.push((norm(w), w.to_string()));
        }
        let mut user = vec![];
        for line in user_rules.lines().take(200) {
            if let Some((from, to)) = line.split_once('=') {
                let (from, to) = (from.trim(), to.trim());
                if !from.is_empty() && from.len() <= 60 && to.len() <= 60 {
                    if let Ok(r) = Regex::new(&format!(r"(?i)(?:^|\b){}(?:\b|$)", regex::escape(from))) { user.push((r, to.to_string())); }
                }
            }
        }
        let mut rules = vec![];
        let mut add = |pat: &str, to: &str| if let Ok(r) = Regex::new(pat) { rules.push((r, to.to_string())); };
        add(r"(?i)\bcl[ée]a?rr?[ae]nce\b", "clairance");
        add(r"(?i)\bclairance\s*(?:i?er|ié)\s*f\s*r\b", "clairance IFR");
        add(r"(?i)\b(?:i\s*[eé]\s*f+(?:\s*r)?|i\s*f\s*r|[iy]\s+f[ae]i?re?|ieff?er)\b", "IFR");
        add(r"(?i)\btransponder\b", "transpondeur");
        add(r"(?i)\bpr[ée][\s-]?vol(?:e|es|le)?\b", "Prévol");
        add(r"(?i)\bd[ée]cimal\b", "décimale");
        add(r"(?i)\bpis\b", "piste");
        add(r"(?i)\b(?:k[ée]r[ea]nsk[iy]|cl[ée]r[ea]n[cs][iy]e?)\s*(?:i\s*)?f\s*r\b", "clairance IFR");
        add(r"(?i)\bpriv[eé]?ole?\b", "Prévol");
        add(r"(?i)\bà prouver\b", "approuvé");
        // « de Montclair en Cfr », « Montclairons Ciefr » : demande clairance IFR
        add(r"(?i)\b(?:de\s+)?mont\s*cl[ae]i?r\w*\s+(?:en\s+)?c?i?e?\s*f\s*r\b", "demande clairance IFR");
        add(r"(?i)\bc\s?i?e?fr\b", "IFR");
        add(r"(?i)\baiguement\b", "alignement");
        // vocabulaire du cockpit souvent déformé
        add(r"(?i)\bauto[\s-]?(?:turtle|trottle|throttle|trotel|throtel)\b", "autothrottle");
        add(r"(?i)\b(?:spanque|squad|squack|scouac|skwak|squaw)\b", "squawk");
        add(r"(?i)^\s*(?:compl[ée]tide|compliqu[ée]e?|compl[ée]t[ée]d?)\s*[.!]?\s*$", "completed");
        add(r"(?i)\bcheck(?:ered|ed|é)\b", "checked");
        add(r"(?i)\bti(?:c|k)+\s?o(?:f|v)+\b", "takeoff");
        add(r"(?i)\btakeoff\s+pids?\b", "takeoff speeds");
        add(r"(?i)\bsite\s+bel(?:t|ts|sais|sé|se)?\b", "seat belts");
        add(r"(?i)\bd[ée]barr?[ae]sure\b", "departure");
        add(r"(?i)\bcorrespondeur\b", "transpondeur");
        add(r"(?i)\bt\s?a\s?r\s?a\b", "TA/RA");
        add(r"(?i)\btangu\b", "Tango");
        add(r"(?i)\bsix\s*(?:ers?|airs?)\b", "06R");
        add(r"(?i)\bb[ia]n[gk]+\s?angle\b", "bank angle");
        add(r"(?i)\bri[ck]+[ao]l+e?\b", "recall");
        // « checken », « chicken » : checked ; « Latice », « lattis », « Latisse » : l'ATIS (01/01 17:49–18:02)
        add(r"(?i)\b(?:chec?ken|chicken|tchecked|checkt)\b", "checked");
        add(r"(?i)(?:\ble\s+)?\b(?:lat+[iy]s+e?|lat+[iy]ce|lat+is|l'\s?h?at+[iy](?:c|ss?)e)\b", "l'ATIS");
        // mots de check-list mal entendus (vol 3.5.4)
        add(r"(?i)\bca[bp]+ine?\s?c(?:o|au|a)l+e?s?\b", "cabin call");
        add(r"(?i)\bs[iy]d\s?bel+t?s?\s?s[iy]gne?\b", "seat belt sign");
        add(r"(?i)\bdors?\s?[oa]u?\s?to\b", "doors auto");
        add(r"(?i)\bpoule?(\s+\d)", "fuel$1");
        add(r"(?i)\b(?:ream|trime)\b", "trim");
        add(r"(?i)\bv[iy]\s?t?(?:ou|oo|wo)\b", "V2");
        add(r"(?i)\btree\b", "three");
        add(r"(?i)\bel\s?na\s+v[ée]\s?na\b", "LNAV VNAV");
        add(r"(?i)\bbond?ing\s+and\s+\w+\b", "boarding announcement");
        add(r"(?i)\bauto[\s-]?bra(?:que|k|ke)\b", "autobrake");
        add(r"(?i)\bsco[\s-]?pil+o?t?\b", "copilote");
        add(r"(?i)\bl+o(?:ck|k|que)\b", "LOC");
        add(r"(?i)\b(?:jack|chuck|tchek|tchèque|chèque|shake|jacques)[\s-]?lists?\b", "checklist");
        add(r"(?i)\b(?:ice|aï?s|black)\s?(?:loop|loupe|sheep|ship|slope)\b", "glide slope");
        add(r"(?i)\bac+l[ée]rance\b", "la clairance");
        add(r"(?i)\b(?:g|l)?[ae]nd[ie]n?g?\s?(?:g|j|dj)?[ie]+r\s?d(?:on|aon|aoun)\b", "landing gear down");
        let mut cs_sounds = vec![];
        if !cs_num.is_empty() {
            let base: String = cs_word.split_whitespace().map(phon).collect();
            let mut variants = spoken_numbers(&cs_num);
            variants.push(cs_num.clone());
            for v in variants {
                let n: String = v.split([' ', '-']).filter(|x| !x.is_empty()).map(phon).collect();
                let count = cs_word.split_whitespace().count() + v.split([' ', '-']).filter(|x| !x.is_empty()).count();
                if !n.is_empty() && base.len() >= 3 { cs_sounds.push((format!("{base}{n}"), n, count)); }
            }
        }
        Corrector { cs_word, cs_num, icaos: icaos.to_vec(), words, rules, user, cs_sounds, fixes: vec![] }
    }

    /// Ajoute les points des procédures (SID, STAR, approche) : « Walker », « Wacker » -> WAKER, « Gupi » -> GUPPI.
    pub fn add_fixes(&mut self, names: &[String]) {
        for n in names {
            let k = norm(n);
            if k.len() >= 4 && !self.fixes.iter().any(|(_, x)| x == n) { self.fixes.push((k, n.to_uppercase())); }
        }
    }

    pub fn fix(&self, text: &str) -> String {
        // « l'hôtesse de cabine » : la personne, pas le point OTTES (mis de côté le temps des corrections)
        let cabin_ctx = { let l = text.to_lowercase(); ["cabine", "pnc", "steward", "hôtesse de", "hotesse de"].iter().any(|k| l.contains(k)) };
        let s = if cabin_ctx { text.replace("hôtesse", "\u{1}h\u{1}").replace("Hôtesse", "\u{1}H\u{1}") } else { text.to_string() };
        let out = self.fix_inner(&s);
        out.replace("\u{1}h\u{1}", "hôtesse").replace("\u{1}H\u{1}", "Hôtesse")
    }

    fn fix_inner(&self, text: &str) -> String {
        let mut s = text.to_string();
        for (re, to) in self.user.iter().chain(&self.rules) { s = re.replace_all(&s, to.as_str()).into_owned(); }
        // « Ire up, trois vertes » : train sorti
        if s.to_lowercase().contains("vert") {
            if let Ok(re) = Regex::new(r"(?i)\bire\s*up\b") { s = re.replace_all(&s, "gear down").into_owned(); }
        }
        // « affirmatif » mal entendu (« spérmatif », « Fermatif », 6/12 17:18:07 et 17:39:12)
        if let Ok(re) = Regex::new(r"(?i)\b(sp[eé]rmatif|fermatif|af[eé]rmatif|afirmatif|affirmati[fv]e?|a?ff?irmatif)\b") {
            s = re.replace_all(&s, "affirmatif").into_owned();
        }
        // mot par mot : indicatif, stations, codes OACI
        let word_re = Regex::new(r"[\p{L}\p{N}]+").unwrap();
        let src = s.clone();
        s = word_re.replace_all(&s, |c: &regex::Captures| {
            let w = &c[0];
            let n = norm(w);
            // mot courant (« plus », « tout », « cap ») : jamais pris pour un nom de point
            let common = COMMON.contains(&n.as_str());
            // majuscule en début de phrase : ce n'est pas un nom propre
            let start = c.get(0).map_or(0, |m| m.start());
            let sentence_start = src[..start].trim_end().is_empty() || src[..start].trim_end().ends_with(['.', '!', '?', ':']);
            if w.chars().all(|c| c.is_alphabetic()) && (3..=6).contains(&w.chars().count()) {
                for icao in &self.icaos {
                    // même son, ou une seule lettre de différence (« Plax », « Klaas » pour KLAX)
                    let (a, b) = (sound(w), sound(icao));
                    if a == b || (a.len() >= 4 && distance(&a, &b) <= 1) { return icao.clone(); }
                }
            }
            // nom de point prononcé à la française (« hôtesse » pour OTTES, « guppy » pour GUPPI)
            if w.chars().count() >= 5 && !common {
                let fs = fr_sound(w);
                if let Some((_, good)) = self.fixes.iter().find(|(_, good)| fs.len() >= 3 && fr_sound(good) == fs) { return good.clone(); }
            }
            // nom de point : un mot écrit avec une majuscule (nom propre), identique ou à une lettre près
            if n.len() >= 4 && !common && w.chars().next().is_some_and(|c| c.is_uppercase()) {
                for (k, good) in &self.fixes {
                    // en début de phrase, seulement le nom exact
                    if sentence_start && norm(good) != n { continue; }
                    let d = distance(&n, k);
                    if d == 0 || (d == 1 && k.len() >= 4 && n.chars().next() == k.chars().next()) { return good.clone(); }
                }
            }
            if n.len() >= 4 {
                for (k, good) in &self.words {
                    let d = distance(&n, k);
                    if d > 0 && (d == 1 || (d == 2 && k.len() >= 7)) && n.chars().next() == k.chars().next() {
                        return good.clone();
                    }
                    if d == 0 { return if w.to_lowercase() == good.to_lowercase() { w.to_string() } else { good.clone() }; }
                }
            }
            w.to_string()
        }).into_owned();
        // « Tahiti sept » -> « Tahiti 7 »
        if !self.cs_num.is_empty() && !self.cs_word.is_empty() {
            for spoken in spoken_numbers(&self.cs_num) {
                let pat = format!(r"(?i)\b({})[\s,]+{}\b", regex::escape(&self.cs_word),
                                  regex::escape(&spoken).replace(r"\ ", r"[\s-]+"));
                if let Ok(re) = Regex::new(&pat) {
                    let compact = self.cs_word.len() <= 3 && self.cs_word.chars().all(|c| c.is_ascii_uppercase());
                    let good = if compact { format!("{}{}", self.cs_word, self.cs_num) } else { format!("{} {}", self.cs_word, self.cs_num) };
                    s = re.replace_all(&s, good.as_str()).into_owned();
                }
            }
        }
        s = self.fix_callsign_sound(&s);
        s = self.fix_compact_callsign(&s);
        s = fix_runways(&s);
        for (re, to) in &self.user { s = re.replace_all(&s, to.as_str()).into_owned(); }
        s
    }

    /// Indicatif compact (« TN7 ») : « TNT7 », « TN sept », « N sept », « T N 7 », « Tango November sept » -> TN7.
    fn fix_compact_callsign(&self, s: &str) -> String {
        let cs = format!("{}{}", self.cs_word, self.cs_num);
        let letters = &self.cs_word;
        let compact = !letters.is_empty() && letters.len() <= 3 && letters.chars().all(|c| c.is_ascii_uppercase())
            && !self.cs_num.is_empty();
        if !compact { return s.to_string(); }
        let target = cs.to_lowercase();
        let word_re = Regex::new(r"[\p{L}\p{N}]+").unwrap();
        let toks: Vec<(usize, usize, String)> = word_re.find_iter(s).map(|m| (m.start(), m.end(), spell(m.as_str()))).collect();
        let mut out = String::new();
        let mut pos = 0;
        let mut i = 0;
        while i < toks.len() {
            let mut best: Option<usize> = None;
            let mut joined = String::new();
            for (j, t) in toks.iter().enumerate().skip(i).take(5) {
                joined += &t.2;
                if !joined.ends_with(self.cs_num.as_str()) { continue; }
                let d = distance(&joined, &target);
                if joined != target && d <= 1 && joined.len() >= 2 { best = Some(j); break; }
                if joined == target && (j > i || s[toks[i].0..toks[j].1] != cs) { best = Some(j); break; }
            }
            match best {
                Some(j) => { out += &s[pos..toks[i].0]; out += &cs; pos = toks[j].1; i = j + 1; }
                None => i += 1,
            }
        }
        out += &s[pos..];
        out
    }

    /// Indicatif reconnu à la prononciation, même coupé ou collé autrement :
    /// « Taitisset », « Tei Tisset », « Daisy 7 », « take tizette » -> « Tahiti 7 ».
    fn fix_callsign_sound(&self, s: &str) -> String {
        if self.cs_sounds.is_empty() { return s.to_string(); }
        let word_re = Regex::new(r"[\p{L}\p{N}]+").unwrap();
        let toks: Vec<(usize, usize, String)> = word_re.find_iter(s).map(|m| (m.start(), m.end(), phon(m.as_str()))).collect();
        let good = format!("{} {}", self.cs_word, self.cs_num);
        // candidats : (distance, début, fin) en indices de mots
        let mut cands: Vec<(usize, usize, usize)> = vec![];
        for (target, num, count) in &self.cs_sounds {
            let tol = (target.len() / 4).max(1);
            for i in 0..toks.len() {
                let mut joined = String::new();
                for (j, tok) in toks.iter().enumerate().take(toks.len().min(i + count + 2)).skip(i) {
                    joined += &tok.2;
                    // doit finir par le numéro (« …set ») et commencer comme l'indicatif (t/d)
                    if !joined.ends_with(num.as_str()) { continue; }
                    let first = joined.chars().next().unwrap_or(' ');
                    let t0 = target.chars().next().unwrap_or(' ');
                    let similar_start = first == t0 || (matches!(first, 't' | 'd') && matches!(t0, 't' | 'd'));
                    if !similar_start { continue; }
                    let d = distance(&joined, target);
                    if d <= tol { cands.push((d, i, j)); }
                }
            }
        }
        cands.sort();
        let mut taken: Vec<(usize, usize)> = vec![];
        for (_, i, j) in cands {
            if taken.iter().any(|(a, b)| i <= *b && j >= *a) { continue; }
            taken.push((i, j));
        }
        taken.sort();
        let mut out = String::new();
        let mut pos = 0;
        for (i, j) in taken {
            out += &s[pos..toks[i].0];
            out += &good;
            pos = toks[j].1;
        }
        out += &s[pos..];
        out
    }
}

/// Pistes : « piste vingt-cinq air » -> « piste 25R », « 25 R » -> « 25R », « zéro sept gauche » -> « 07L ».
fn fix_runways(s: &str) -> String {
    let piste = Regex::new(r"(?i)\bpiste\s+").unwrap();
    let word = Regex::new(r"^[\s-]*([\p{L}\d]+)").unwrap();
    let mut out = String::new();
    let mut pos = 0;
    for m in piste.find_iter(s) {
        if m.start() < pos { continue; }
        // jusqu'à 4 mots après « piste », avec leur position de fin
        let mut words: Vec<(&str, usize)> = vec![];
        let mut at = m.end();
        while words.len() < 4 {
            let Some(c) = word.captures(&s[at..]) else { break };
            let g = c.get(1).unwrap();
            words.push((g.as_str(), at + g.end()));
            at += c.get(0).unwrap().end();
        }
        let list: Vec<&str> = words.iter().map(|w| w.0).collect();
        let Some((n, used)) = fr_number(&list).filter(|(n, _)| (1..=36).contains(n)) else { continue };
        let mut r = format!("{n:02}");
        let mut end = words[used - 1].1;
        if let Some((w, e)) = words.get(used) {
            let side = match w.to_lowercase().as_str() {
                "droite" | "droit" | "air" | "r" | "right" | "ère" | "aire" => Some('R'),
                "gauche" | "elle" | "l" | "left" => Some('L'),
                "centre" | "center" | "c" => Some('C'),
                _ => None,
            };
            if let Some(x) = side { r.push(x); end = *e; }
        }
        out += &s[pos..m.end()];
        out += &r;
        pos = end;
    }
    out += &s[pos..];
    let re2 = Regex::new(r"(?i)\b(\d{2})\s+(?:r|air)\b").unwrap();
    let out = re2.replace_all(&out, "${1}R").into_owned();
    // « 06R droite » : le côté est déjà dit
    let re3 = Regex::new(r"(?i)\b(\d{2}[LRC])\s+(?:droite|gauche|centre)\b").unwrap();
    re3.replace_all(&out, "${1}").into_owned()
}

/// À qui parle le pilote ? « Instructeur, … », « un structure … », « Copilote, … ».
/// Renvoie (destinataire, reste de la phrase).
/// Prénom donné au copilote par le commandant (« je t'appellerai Marcel ») : il sert à l'appeler.
static COPILOT_NAME: std::sync::RwLock<String> = std::sync::RwLock::new(String::new());

pub fn set_copilot_name(name: &str) {
    if let Ok(mut n) = COPILOT_NAME.write() { *n = name.trim().to_string(); }
}

pub fn copilot_name() -> String { COPILOT_NAME.read().map(|n| n.clone()).unwrap_or_default() }

/// « Je t'appellerai Marcel », « tu t'appelles Marcel », « ton prénom sera Marcel » : le prénom donné au copilote.
pub fn naming(text: &str) -> Option<String> {
    let re = Regex::new(r"(?i)(?:je\s+t'?\s*appel+er?(?:ai[st]?|ais)?|tu\s+t'?\s*appel+es?|tu\s+t'?\s*appel+eras|ton\s+(?:nom|prénom)\s+(?:est|sera))\s+([\p{L}-]{3,20})").unwrap();
    let n = re.captures(text)?.get(1)?.as_str();
    let bad = ["comme", "pendant", "pour", "copilote", "instructeur"];
    if bad.contains(&n.to_lowercase().as_str()) { return None; }
    let mut c = n.chars();
    Some(c.next().map(|f| f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase()).unwrap_or_default())
}

pub fn addressee(text: &str) -> Option<(&'static str, String)> {
    let word_re = Regex::new(r"[\p{L}\p{N}']+").unwrap();
    // « Bonjour Marcel, … » : la salutation ne compte pas
    let greet = Regex::new(r"(?i)^\s*(?:bonjour|salut|hé|eh|allô|allo|coucou)\b[\s,]*").unwrap();
    let text: &str = match greet.find(text) { Some(m) if m.end() < text.len() => &text[m.end()..], _ => text };
    let toks: Vec<regex::Match> = word_re.find_iter(text).take(3).collect();
    let name = copilot_name();
    // « …, tu confirmes copilote ? », « …, Marcel ? » : appelé en fin de phrase
    {
        let mut alts = vec!["copilote".to_string(), "copilot".to_string()];
        if name.chars().count() >= 3 { alts.push(regex::escape(&name.to_lowercase())); }
        let re = Regex::new(&format!(r"(?i)[\s,]+({})\s*[?.!]*\s*$", alts.join("|"))).unwrap();
        if let Some(m) = re.find(text) {
            let rest = text[..m.start()].trim().to_string();
            if rest.split_whitespace().count() >= 2 { return Some(("copilote", rest.trim_end_matches([',', ' ']).to_string())); }
        }
    }
    let targets = vec![("instructeur", phon("instructeur")), ("instructeur", phon("instructor")),
                   ("copilote", phon("copilote")), ("copilote", phon("copilot"))];
    // prénom : seulement en premier mot et presque exact (« Merci » ne doit pas devenir « Marcel »)
    if name.chars().count() >= 3 {
        if let Some(m) = toks.first() {
            if distance(&phon(m.as_str()), &phon(&name)) <= 1 {
                let rest = text[m.end()..].trim_start_matches([',', ':', ' ', '.', '!', '?']).trim().to_string();
                return Some(("copilote", rest));
            }
        }
    }
    for n in 1..=toks.len().min(2) {
        let joined: String = toks[..n].iter().map(|m| phon(m.as_str().trim_start_matches("l'").trim_start_matches("L'"))).collect();
        for (who, t) in &targets {
            if joined.len() + 3 >= t.len() && distance(&joined, t) <= if t.len() >= 9 { 3 } else { 2 } {
                let rest = text[toks[n - 1].end()..].trim_start_matches([',', ':', ' ', '.', '!', '?']).trim().to_string();
                return Some((who, rest));
            }
        }
    }
    // « …, copilote ? » : le destinataire en fin de phrase, après une virgule (« s'il te plaît, copilote »)
    let all: Vec<regex::Match> = word_re.find_iter(text).collect();
    if let Some(last) = all.last() {
        let before = text[..last.start()].trim_end();
        if all.len() >= 3 && before.ends_with(',') {
            let p = phon(last.as_str());
            for (who, t) in targets.iter() {
                if p.len() + 3 >= t.len() && distance(&p, t) <= 2 {
                    return Some((who, before.trim_end_matches(',').trim().to_string()));
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod name_tests {
    use super::*;
    #[test]
    fn prenom_du_copilote() {
        assert_eq!(naming("Bonjour copilote, je t'appellerai Marcel pendant ce vol ?"), Some("Marcel".into()));
        assert_eq!(naming("je t'appelerais Marcel"), Some("Marcel".into()));
        set_copilot_name("Marcel");
        assert_eq!(addressee("Merci, TN7"), None);
        assert_eq!(addressee("Tu confirmes la clairance, copilote ?").map(|x| x.0), Some("copilote"));
        assert_eq!(addressee("on garde le cap Marcel").map(|x| x.0), Some("copilote"));
        assert_eq!(addressee("Marcel occupe toi des feux"), Some(("copilote", "occupe toi des feux".into())));
        assert_eq!(addressee("Marcele demande autorisation alignement"), Some(("copilote", "demande autorisation alignement".into())));
        assert_eq!(addressee("Bonjour Marcel, demande la clairance"), Some(("copilote", "demande la clairance".into())));
        set_copilot_name("");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn c() -> Corrector {
        Corrector::new("Tahiti 7", &["KLAX".into()], &["Prévol", "Sol", "Tour", "Départ", "Approche"],
                       "Air Tahiti Nouille = Air Tahiti Nui")
    }
    #[test]
    fn affirmatif_et_hotesse() {
        let mut k = c();
        k.add_fixes(&["OTTES".into()]);
        assert_eq!(k.fix("spérmatif."), "affirmatif.");
        assert_eq!(k.fix("Fermatif"), "affirmatif");
        let f = k.fix("il faudra corriger la voix de l'hôtesse de cabine"); assert!(f.contains("hôtesse de cabine"), "{f}");
    }
    #[test]
    fn vocabulaire_cockpit_et_points() {
        let mut k = c();
        k.add_fixes(&["WAKER".into(), "GUPPI".into(), "DOWNE".into(), "OTTES".into()]);
        assert_eq!(k.fix("Activation auto-turtle."), "Activation autothrottle.");
        assert_eq!(k.fix("Copilote, donne-moi le spanque."), "Copilote, donne-moi le squawk.");
        assert_eq!(k.fix("complétide."), "completed");
        assert_eq!(k.fix("Flight control checkered."), "Flight control checked.");
        assert_eq!(k.fix("Tikov pid 165."), "takeoff speeds 165.");
        assert_eq!(k.fix("site belsais sur un."), "seat belts sur un.");
        assert_eq!(k.fix("Débarrasure briefing complète."), "departure briefing complète.");
        assert_eq!(k.fix("Correspondeur sur T A R A."), "transpondeur sur TA/RA.");
        assert_eq!(k.fix("Ire up trois lumières vertes."), "gear down trois lumières vertes.");
        assert_eq!(k.fix("descente pour la contrainte de Walker"), "descente pour la contrainte de WAKER");
        assert_eq!(k.fix("six mille pieds pour Wacker"), "six mille pieds pour WAKER");
        assert_eq!(k.fix("1800 pieds sur Gupi"), "1800 pieds sur GUPPI");
        // un mot courant (minuscule) n'est pas pris pour un point
        assert_eq!(k.fix("donne-moi le QNH"), "donne-moi le QNH");
        assert_eq!(k.fix("Visuel sur la piste sixers."), "Visuel sur la piste 06R.");
        assert_eq!(k.fix("décollage sur la piste six R droite"), "décollage sur la piste 06R");
        assert_eq!(k.fix("Pourquoi l'avion dit binkangle, binkangle?"), "Pourquoi l'avion dit bank angle, bank angle?");
        assert_eq!(k.fix("Ricale, c'est quoi Ricale?"), "recall, c'est quoi recall?");
        assert_eq!(k.fix("V2 155 Elna Vena activated."), "V2 155 LNAV VNAV activated.");
        assert_eq!(k.fix("Bonding and osmung given."), "boarding announcement given.");
        assert_eq!(k.fix("auto braque armé."), "autobrake armé.");
        assert_eq!(k.fix("Allô, Sco Pilot, tu es toujours là?"), "Allô, copilote, tu es toujours là?");
        assert_eq!(k.fix("Le lock est capturé."), "Le LOC est capturé.");
        assert_eq!(k.fix("ice loop capturé, black sheep aussi"), "glide slope capturé, glide slope aussi");
        assert_eq!(k.fix("demande acclérance"), "demande la clairance");
        assert_eq!(k.fix("gandingir don"), "landing gear down");
        assert_eq!(k.fix("demande 1800 pieds après hôtesse"), "demande 1800 pieds après OTTES");
        assert_eq!(k.fix("pour atteindre guppy"), "pour atteindre GUPPI");
        assert_eq!(k.fix("Donc pour Capincole, le bouton à côté de Sid Belsign."), "Donc pour cabin call, le bouton à côté de seat belt sign.");
        assert_eq!(k.fix("je mette Dorsoto sur le"), "je mette doors auto sur le");
        assert_eq!(k.fix("Poule 19,7 tonnes."), "fuel 19,7 tonnes.");
        assert_eq!(k.fix("autobrake armé sur tree"), "autobrake armé sur three");
        let mut k2 = Corrector::new("TN7", &["KLAX".to_string()], &["Sol", "Tour"], "");
        k2.add_fixes(&["PLLUT".to_string(), "PLUS".to_string(), "WAKER".to_string()]);
        assert_eq!(k2.fix("Plus, collationne s'il te plaît."), "Plus, collationne s'il te plaît.");
        assert_eq!(k2.fix("Plus collationner"), "Plus collationne");
        assert_eq!(k2.fix("on arrive à Walker"), "on arrive à WAKER");
        assert_eq!(k.fix("Jacklist Securing"), "checklist Securing");
        assert_eq!(k.fix("la tour est prête"), "la tour est prête");
    }
    #[test]
    fn destinataire_en_fin() {
        assert_eq!(addressee("Peux-tu t'occuper de la clairance auprès du contrôle, s'il te plaît, copilote?"),
                   Some(("copilote", "Peux-tu t'occuper de la clairance auprès du contrôle, s'il te plaît".to_string())));
        assert_eq!(addressee("Sol, TN7, demande roulage"), None);
    }
    #[test]
    fn journal_du_pilote() {
        let c = c();
        assert_eq!(c.fix("Sol Taichi sept demande repoussage et mise en route."),
                   "Sol Tahiti 7 demande repoussage et mise en route.");
        assert_eq!(c.fix("Taïti sept prêt à rouler."), "Tahiti 7 prêt à rouler.");
        assert_eq!(c.fix("Taïti 7 mise en route des moteurs et roulage."), "Tahiti 7 mise en route des moteurs et roulage.");
        assert_eq!(c.fix("Contrôle prévol T87 au parking demande clairanceier FR pour Clax."),
                   "Contrôle Prévol T87 au parking demande clairance IFR pour KLAX.");
        assert_eq!(c.fix("clairance IEF à destination de Klaax."), "clairance IFR à destination de KLAX.");
        assert_eq!(c.fix("Prévole, demande Clérence. Y faire pour Klax?"), "Prévol, demande clairance. IFR pour KLAX?");
        assert_eq!(c.fix("Contrôle Transponder trois trois six un Taïti sept."),
                   "Contrôle transpondeur trois trois six un Tahiti 7.");
        assert_eq!(c.fix("Air Tahiti Nouille"), "Air Tahiti Nui");
        let c2 = Corrector::new("Tahiti 7", &[], &["Prévol"], "Contrôle prévol = Prévol\nzéro six droit = zéro six droite\nmauvaise ligne");
        assert_eq!(c2.fix("Contrôle prévole Taichi sept"), "Prévol Tahiti 7");
        assert_eq!(c2.fix("piste zéro six droit"), "piste 06R");
    }
    #[test]
    fn ne_casse_pas_les_phrases_justes() {
        let c = c();
        let ok = "Los Angeles Sol, Tahiti 7, au parking, prêt à rouler, piste 06R, transpondeur 3361, KLAX.";
        assert_eq!(c.fix(ok), ok);
        let ok = "Tour, Tahiti 7, aligné piste 06R, prêt au départ, un deux un décimale six cinq";
        assert_eq!(c.fix(ok), ok);
        assert_eq!(c.fix("aligné piste zéro six droite, prêt"), "aligné piste 06R, prêt");
        let ok = "Approche, Tahiti 7, établi ILS, descente vers trois mille pieds, mise en route, roulage";
        assert_eq!(c.fix(ok), ok);
    }
    #[test]
    fn journal_du_19_novembre() {
        let c = c();
        let f = |t: &str| c.fix(t);
        assert_eq!(f("Taitisset demande direct route film."), "Tahiti 7 demande direct route film.");
        assert_eq!(f("Tour Tei Tisset demande. direct"), "Tour Tahiti 7 demande. direct");
        assert_eq!(f("Tour Daisy 7 au point d'arrêt piste 07L prêt."), "Tour Tahiti 7 au point d'arrêt piste 07L prêt.");
        assert_eq!(f("je maintiens la position take tizette."), "je maintiens la position Tahiti 7.");
        assert_eq!(f("Aligner piste vingt-cinq Air Châtenay-Taitisy sept."), "Aligner piste 25R Châtenay-Tahiti 7.");
        assert_eq!(f("aligné pis vingt cinq air j'attends"), "aligné piste 25R j'attends");
        assert_eq!(f("Day 17, demande d'autorisation"), "Tahiti 7, demande d'autorisation");
        assert_eq!(f("autorisé décollage piste 25 air vent 280"), "autorisé décollage piste 25R vent 280");
        assert_eq!(f("point d'arrêt piste 25 R."), "point d'arrêt piste 25R.");
        assert_eq!(f("au point d'arrêt piste vingt cinq et après au départ"), "au point d'arrêt piste 25 et après au départ");
        assert_eq!(f("Tour Tahiti 7 demande autorisation de décoller."), "Tour Tahiti 7 demande autorisation de décoller.");
        assert_eq!(f("piste zéro sept gauche"), "piste 07L");
        assert_eq!(f("vent deux huit zéro à trois trois, sept noeuds"), "vent deux huit zéro à trois trois, sept noeuds");
    }
    #[test]
    fn destinataire() {
        assert_eq!(addressee("un structure est-ce que tu m'entends?"), Some(("instructeur", "est-ce que tu m'entends?".into())));
        assert_eq!(addressee("Instructeur. Suis-je stabilisé ?"), Some(("instructeur", "Suis-je stabilisé ?".into())));
        assert_eq!(addressee("L'instructeur, pourquoi"), Some(("instructeur", "pourquoi".into())));
        assert_eq!(addressee("Copilote demande aide pour"), Some(("copilote", "demande aide pour".into())));
        assert_eq!(addressee("copilote rentré voler."), Some(("copilote", "rentré voler.".into())));
        assert_eq!(addressee("Tour Tahiti 7 prêt"), None);
        assert_eq!(addressee("Contrôle prévol"), None);
        assert_eq!(addressee("Approche Tahiti 7"), None);
    }
    #[test]
    fn indicatif_compact() {
        let c = Corrector::new("TN7", &["KLAX".into()], &["Prévol", "Sol", "Tour"], "");
        assert_eq!(c.fix("Tour Tnt7 au point d'arrêt piste 06 droite."), "Tour TN7 au point d'arrêt piste 06R.");
        assert_eq!(c.fix("alignement piste 06R N sept."), "alignement piste 06R TN7.");
        assert_eq!(c.fix("Je descends. TN sept."), "Je descends. TN7.");
        assert_eq!(c.fix("Aligner piste six RTN sept."), "Aligner piste 06 TN7.");
        assert_eq!(c.fix("Tango November sept prêt"), "TN7 prêt");
        assert_eq!(c.fix("Approche TN7 passant six mille"), "Approche TN7 passant six mille");
        assert_eq!(c.fix("Priveol TN7 au parking demande Clérency FR pour Klaas."), "Prévol TN7 au parking demande clairance IFR pour KLAX.");
        assert_eq!(c.fix("demande Kerensky FR pour Plax."), "demande clairance IFR pour KLAX.");
        assert_eq!(c.fix("Repoussage à prouver"), "Repoussage approuvé");
        assert_eq!(c.fix("Recall checken."), "Recall checked.");
        assert_eq!(c.fix("Annoncez information ATIS."), "Annoncez information ATIS.");
        assert_eq!(c.fix("Passe la radio sur Latice."), "Passe la radio sur l'ATIS.");
        assert_eq!(c.fix("Passe la radio sur le lattis de KLAX."), "Passe la radio sur l'ATIS de KLAX.");
        assert_eq!(c.fix("TN7 au parking de Montclair en Cfr pour Clax."), "TN7 au parking demande clairance IFR pour KLAX.");
        assert_eq!(c.fix("Prévole TN7 au parking de Montclairons Ciefr pour Clax."), "Prévol TN7 au parking demande clairance IFR pour KLAX.");
    }
    #[test]
    fn numeros() {
        assert_eq!(spoken_numbers("42"), vec!["quatre deux", "quarante-deux", "quarante deux"]);
        let c = Corrector::new("Speedbird 42", &[], &[], "");
        assert_eq!(c.fix("Speedbird quarante-deux"), "Speedbird 42");
        assert_eq!(c.fix("speedbird quatre deux"), "Speedbird 42");
    }
}

/// Chiffres dits en lettres par le contrôleur → chiffres : « niveau initial un zéro mille » → « niveau initial 10000 »,
/// « transpondeur cinq deux trois sept » → « transpondeur 5237 », « trois mille six cents » → « 3600 ».
/// Seules les suites d'au moins deux chiffres (ou « X mille ») sont converties : « un compte rendu » reste tel quel.
pub fn spelled_numbers(text: &str) -> String {
    fn digit(w: &str) -> Option<u32> {
        Some(match w.to_lowercase().trim_matches(|c: char| !c.is_alphabetic()) {
            "zéro" | "zero" => 0, "un" | "une" => 1, "deux" => 2, "trois" => 3, "quatre" => 4, "cinq" => 5,
            "six" => 6, "sept" => 7, "huit" => 8, "neuf" => 9, _ => return None,
        })
    }
    let words: Vec<&str> = text.split(' ').collect();
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < words.len() {
        // suite de chiffres
        let mut j = i;
        let mut ds = String::new();
        while j < words.len() && digit(words[j]).is_some() && !words[j].ends_with([',', '.', ';']) {
            ds.push(char::from_digit(digit(words[j]).unwrap(), 10).unwrap());
            j += 1;
        }
        // le dernier chiffre peut porter la ponctuation
        let mut tail = String::new();
        if j < words.len() && j > i && digit(words[j]).is_some() {
            ds.push(char::from_digit(digit(words[j]).unwrap(), 10).unwrap());
            tail = words[j].chars().rev().take_while(|c| !c.is_alphabetic()).collect::<String>().chars().rev().collect();
            j += 1;
        }
        let next = words.get(j).map(|w| w.to_lowercase());
        let mille = next.as_deref().map(|w| w.trim_end_matches([',', '.', ';'])) == Some("mille") && tail.is_empty();
        if !ds.is_empty() && (ds.len() >= 2 || (mille && j > i)) && (j - i >= 2 || mille) {
            let mut n: u64 = ds.parse().unwrap_or(0);
            let mut k = j;
            let mut t = tail.clone();
            if mille {
                n *= 1000;
                t = words[j].chars().rev().take_while(|c| !c.is_alphabetic()).collect::<String>().chars().rev().collect();
                k = j + 1;
                // « trois mille six cents »
                if t.is_empty() {
                    if let (Some(h), Some(c)) = (words.get(k).and_then(|w| digit(w)), words.get(k + 1)) {
                        let cl = c.to_lowercase();
                        if cl.trim_end_matches([',', '.', ';']).starts_with("cent") {
                            n += h as u64 * 100;
                            t = c.chars().rev().take_while(|c| !c.is_alphabetic()).collect::<String>().chars().rev().collect();
                            k += 2;
                        }
                    }
                }
                out.push(format!("{n}{t}"));
            } else {
                out.push(format!("{ds}{t}"));
            }
            i = k;
            continue;
        }
        out.push(words[i].to_string());
        i += 1;
    }
    out.join(" ")
}

#[cfg(test)]
mod tests_numbers {
    use super::spelled_numbers;
    #[test]
    fn chiffres_en_lettres() {
        assert_eq!(spelled_numbers("départ CHATY5, niveau initial un zéro mille, transpondeur cinq deux trois sept."),
                   "départ CHATY5, niveau initial 10000, transpondeur 5237.");
        assert_eq!(spelled_numbers("montez et maintenez quatre mille pieds"), "montez et maintenez 4000 pieds");
        assert_eq!(spelled_numbers("descendez trois mille six cents pieds"), "descendez 3600 pieds");
        assert_eq!(spelled_numbers("un compte rendu d'incident sera établi"), "un compte rendu d'incident sera établi");
        assert_eq!(spelled_numbers("montez niveau un cinq zéro"), "montez niveau 150");
    }
}
