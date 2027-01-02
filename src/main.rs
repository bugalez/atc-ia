//! Contrôleur aérien IA pour X-Plane — programme principal.
//!
//!     atc-ia                      (lit config.yaml et ouvre la page http://127.0.0.1:8080)
//!     atc-ia --config autre.yaml
mod airport;
mod audio;
mod banner;
mod brain;
mod checklist;
mod briefing;
mod coach;
mod copilot;
mod crew;
mod data;
mod correct;
mod config;
mod fms;
mod mic;
mod piper;
mod procedures;
mod sequence;
mod speech;
mod stats;
mod taxi;
mod tracker;
mod voice;
mod voicestudio;
mod web;
mod whisper;
mod xplane;

use airport::{Airport, Station};
use brain::{random_squawk, resolve_station, station_label, Brain};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::BufRead;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// Ce qui survit à un changement de configuration en cours de vol.
struct Carry {
    origin: String,
    destination: String,
    tracker: tracker::Tracker,
    radio: stats::Radio,
    flight_saved: bool,
    last_atc: Option<(String, String)>,
    last_atc_kind: Option<String>,
    atis_letter: HashMap<String, (String, u8)>,
    coach_paused: bool,
    squawk: String,
    duties: Vec<String>,
    vapp: Option<f64>,
    cabin: Option<crew::Cabin>,
    pushback_sent: bool,
    checklists: Option<checklist::Checklists>,
}

/// Étape radio confiée au copilote.
enum RadioStep {
    /// message à transmettre à la station écoutée
    Say(String),
    /// changer COM1 puis appeler la nouvelle station
    Freq(f64, Option<String>),
    /// changement de fréquence demandé par le contrôle : le premier appel est calculé au moment de l'appel
    /// (position réelle), le texte est un secours
    Contact(f64, Option<String>),
}

fn capitalize_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// « la Tour », « le Départ », « l'Approche »…
fn the_station(kind: &str, lang: &str) -> String {
    let l = station_label(kind, lang);
    match kind { "TWR" => format!("la {l}"), "APP" => format!("l'{l}"), _ => format!("le {l}") }
}

/// Altitude dans une instruction : « montez et maintenez 10000 pieds », « niveau initial 10000 », « niveau 150 ».
fn parse_altitude(say: &str) -> Option<i64> {
    let low = say.to_lowercase();
    let re = regex::Regex::new(r"(?:montez|descendez|maintenez|remontez|redescendez|niveau initial|montée initiale|altitude initiale)\D{0,30}?(\d{3,5})\s*(?:pieds|ft)?").ok()?;
    if let Some(c) = re.captures(&low) {
        let v: i64 = c[1].parse().ok()?;
        return (500..=45000).contains(&v).then_some(v);
    }
    let fl = regex::Regex::new(r"niveau (\d{2,3})\b").ok()?;
    let v: i64 = fl.captures(&low)?[1].parse().ok()?;
    (30..=450).contains(&v).then_some(v * 100)
}

/// Altitude de transition : 18 000 ft aux États-Unis et au Canada (au-dessous : QNH, jamais le calage standard).
fn transition_alt(icao: &str) -> Option<u32> {
    let i = icao.trim().to_uppercase();
    (i.len() == 4 && (i.starts_with('K') || i.starts_with('C') || i.starts_with("PA") || i.starts_with("PH"))).then_some(18000)
}

/// Phrase de bord (pour le copilote ou l'instructeur) dite par erreur sur l'alternat radio :
/// « appelle le contrôle pour la montée », « occupe-toi des feux », « on fait quoi ? ».
fn is_intercom_phrase(text: &str) -> bool {
    let low = text.trim().to_lowercase().replace('’', "'");
    let starts = ["appelle ", "contacte ", "occupe-toi", "occupe toi", "passe la ", "passe tes ", "passe les ",
        "dis au ", "dis à ", "demande au ", "demande à la ", "demande à l'", "fais la ", "fais le ", "règle ", "mets ",
        "sors ", "rentre ", "allume ", "éteins ", "donne-moi", "donne moi", "dis-moi", "dis moi"];
    starts.iter().any(|s| low.starts_with(s))
        || ["on fait quoi", "je fais quoi", "qu'est-ce que je", "qu'est-ce qu'on", "s'il te plaît", "s'il te plait"]
            .iter().any(|k| low.contains(k))
}

/// Le commandant veut être consulté avant les appels.
fn asks_for_accord(low: &str) -> bool {
    ["demande-moi", "demande moi", "demandes-moi", "sans mon accord", "sans mon avis", "sans me demander", "mon accord avant",
     "trop vite", "confirme avec moi", "consulte-moi", "consulte moi", "tu me demandes avant", "demande mon accord"]
        .iter().any(|k| low.contains(k))
        && !autonomous_calls(low)
}

/// « Appelle sans me demander » : le copilote refait les appels tout seul.
fn autonomous_calls(low: &str) -> bool {
    ["appelle sans me demander", "appeler sans me demander", "appels sans me demander", "plus besoin de me demander",
     "pas besoin de me demander", "appelle tout seul", "appelle seul", "appeler seul", "fais les appels seul"]
        .iter().any(|k| low.contains(k))
}

/// Phrase sans destinataire qui s'adresse visiblement au copilote, pas au contrôleur.
fn addresses_copilot(text: &str) -> bool {
    let low = text.to_lowercase().replace('’', "'");
    asks_for_accord(&low)
        || ["tu vas trop", "tu prends des initiatives", "arrête d'appeler", "n'appelle pas", "attends-moi", "attends moi",
            "tu m'attends", "tu appelles quand", "sans me demander", "plus besoin de me demander", "appelle tout seul"]
            .iter().any(|k| low.contains(k))
}

/// Ordre de bord sans le nom du copilote (« contact l'ATIS d'abord », « passe sur le Sol ») : pas un message radio,
/// qui porterait l'indicatif (« Contact Départ 125.200, TN7 » est un collationnement).
fn crew_imperative(text: &str, callsign: &str) -> bool {
    let low = text.trim().to_lowercase().replace('’', "'");
    if !callsign.is_empty() && low.contains(&callsign.to_lowercase()) { return false; }
    ["contact l'atis", "contacte ", "écoute l'atis", "prends l'atis", "demande l'atis", "passe sur ", "règle la fréquence",
     "mets la fréquence", "appelle "].iter().any(|k| low.starts_with(k))
}

/// Début d'un message radio transmis par le copilote (tâche « radio » confiée).
const COPILOT_RADIO: &str = "[copilote] ";
const COM1_DATAREF: &str = "sim/cockpit2/radios/actuators/com1_frequency_hz_833";
const COM2_DATAREF: &str = "sim/cockpit2/radios/actuators/com2_frequency_hz_833";

fn now() -> String {
    // heure locale simplifiée (secondes depuis minuit UTC suffisent pour un journal)
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() % 86400;
    format!("{:02}:{:02}:{:02}Z", s / 3600, (s / 60) % 60, s % 60)
}

/// Question posée (à l'instructeur), pas une réponse de check-list.
/// « Sol, TN7, demande … » → « demande … » : station et indicatif retirés du début d'un message.
fn strip_call_header<'a>(message: &'a str, label: &str, cs: &str) -> &'a str {
    let mut m = message.trim();
    for _ in 0..3 {
        let low = m.to_lowercase();
        let cut = [label.to_lowercase(), cs.to_lowercase()].into_iter().find(|p| !p.is_empty() && low.starts_with(p.as_str()))
            .map(|p| p.len());
        match cut {
            Some(n) => m = m[n..].trim_start_matches([',', ' ', '.']),
            None => break,
        }
    }
    m
}

/// L'élément est-il déjà dans le collationnement, sous une autre forme (« roulons » pour « roulez »,
/// « un zéro mille » pour « 10000 ») ? On compare les mots utiles, sans les verbes ni les petits mots.
fn readback_has(readback_low: &str, element: &str) -> bool {
    let skip = ["roulez", "roulons", "montez", "montons", "monte", "maintenez", "maintenons", "maintiens", "descendez",
        "descendons", "descends", "contactez", "contactons", "contact", "contacte", "alignez", "alignons", "vous", "rappelez",
        "rappelons", "rappelle", "et", "le", "la", "les", "l", "au", "aux", "à", "de", "du", "vers", "via", "pour", "sur"];
    let words = |t: &str| -> Vec<String> {
        correct::spelled_numbers(&t.to_lowercase()).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
            .filter(|w| !skip.contains(w)).map(String::from).collect()
    };
    let have = words(readback_low);
    let need = words(element);
    // même famille de mots (« dégageons » / « dégagez ») : mêmes 5 premières lettres
    let stem = |w: &str| w.chars().take(5).collect::<String>();
    !need.is_empty() && need.iter().all(|w| have.contains(w) || (w.chars().count() >= 6 && have.iter().any(|h| h.chars().count() >= 6 && stem(h) == stem(w))))
}

/// Question du commandant au copilote (« qui demande le repoussage ? »), pas un ordre.
fn is_pilot_question(text: &str) -> bool {
    let low = text.trim().to_lowercase().replace('’', "'");
    // « peux-tu demander la clairance ? », « tu peux appeler la Tour ? » : c'est un ordre poli, pas une question
    let polite = ["peux-tu", "peux tu", "pourrais-tu", "pourrais tu", "tu peux", "tu pourrais", "veux-tu", "veux tu"];
    let act = ["demand", "appel", "contact", "relanc", "redemand", "communiqu", "passe", "annonce", "transmet", "collationn"];
    if polite.iter().any(|p| low.contains(p)) && act.iter().any(|a| low.contains(a)) { return false; }
    low.ends_with('?') || ["qui ", "est-ce", "pourquoi", "quand ", "comment", "c'est qui", "on doit", "faut-il", "il faut"]
        .iter().any(|k| low.starts_with(k))
}

/// Éléments chiffrés d'une instruction ATC à collationner : (le nombre, la phrase de collationnement).
/// « maintenez 3600 pieds » alors que l'avion est nettement plus haut (300 ft) : « descendez 3600 pieds ».
fn maintain_to_descend(say: &str, alt_ft: f64) -> String {
    let Ok(re) = regex::Regex::new(r"(?i)\bmaintenez (\d{3,5}) pieds") else { return say.to_string() };
    re.replace_all(say, |c: &regex::Captures| {
        let a: f64 = c[1].parse().unwrap_or(0.0);
        if a > 0.0 && a < alt_ft - 300.0 {
            let v = if c[0].starts_with('M') { "Descendez" } else { "descendez" };
            format!("{v} {} pieds", &c[1])
        } else { c[0].to_string() }
    }).into_owned()
}

/// « cent trente six » → « 136 », « cent quatre-vingt-dix » → « 190 » (vitesses dites en lettres).
fn hundreds_in_words(t: &str) -> String {
    let unit = |w: &str| -> Option<u32> { Some(match w {
        "un" | "une" => 1, "deux" => 2, "trois" => 3, "quatre" => 4, "cinq" => 5, "six" => 6, "sept" => 7, "huit" => 8, "neuf" => 9,
        _ => return None }) };
    let toks: Vec<String> = t.replace('-', " ").split_whitespace().map(String::from).collect();
    let low: Vec<String> = toks.iter().map(|w| w.to_lowercase().trim_matches(|c: char| !c.is_alphabetic()).to_string()).collect();
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < toks.len() {
        if low[i] != "cent" { out.push(toks[i].clone()); i += 1; continue; }
        let mut n = 100;
        let mut j = i + 1;
        let w = |k: usize| low.get(k).map(String::as_str).unwrap_or("");
        let tens = match w(j) {
            "dix" => Some(10), "onze" => Some(11), "douze" => Some(12), "treize" => Some(13), "quatorze" => Some(14),
            "quinze" => Some(15), "seize" => Some(16), "vingt" => Some(20), "trente" => Some(30), "quarante" => Some(40),
            "cinquante" => Some(50), "soixante" => Some(60),
            "quatre" if w(j + 1) == "vingt" => { j += 1; Some(80) }
            _ => None,
        };
        if let Some(mut tn) = tens {
            j += 1;
            if w(j) == "et" { j += 1; }
            if (tn == 60 || tn == 80) && w(j) == "dix" { tn += 10; j += 1; }
            n += tn;
            if let Some(u) = unit(w(j)) { n += u; j += 1; }
        } else if let Some(u) = unit(w(j)) { n += u; j += 1; }
        out.push(n.to_string());
        i = j;
    }
    out.join(" ")
}

/// Niveaux et altitudes bien dits : « niveau 23000 pieds » → « niveau 230 », « niveau 5000 pieds » → « 5000 pieds ».
fn fix_level_words(t: &str) -> String {
    let re = regex::Regex::new(r"(?i)\bniveau\s+(\d[\d\s]{2,6}?)\s*(?:pieds|ft)\b").unwrap();
    re.replace_all(t, |c: &regex::Captures| {
        let n: i64 = c[1].chars().filter(|x| x.is_ascii_digit()).collect::<String>().parse().unwrap_or(0);
        if n >= 10000 { format!("niveau {:03}", n / 100) } else { format!("{n} pieds") }
    }).to_string()
}

/// Collationnement à la première personne et indicatif une seule fois, à la fin :
/// « TN7, roulez point d'arrêt… , TN7 » → « Roulons point d'arrêt…, TN7 » ; « Montez niveau 340 » → « Montons niveau 340 ».
fn nous_readback(r: &str, cs: &str) -> String {
    let mut body = r.trim().trim_end_matches(['.', ' ']).to_string();
    // indicatif en tête (« TN7, … ») et en fin, retirés puis remis une seule fois à la fin
    loop {
        let b = body.trim_start();
        if let Some(rest) = b.strip_prefix(cs) { body = rest.trim_start_matches([',', ' ']).to_string(); } else { break; }
    }
    loop {
        let b = body.trim_end_matches(['.', ' ', ',']);
        if let Some(rest) = b.strip_suffix(cs) { body = rest.trim_end_matches([',', ' ']).to_string(); } else { body = b.to_string(); break; }
    }
    let verbs = [("roulez", "roulons"), ("montez", "montons"), ("descendez", "descendons"), ("contactez", "contactons"),
        ("maintenez", "maintenons"), ("remontez", "remontons"), ("poursuivez", "poursuivons"), ("rejoignez", "rejoignons"),
        ("quittez", "quittons"), ("virez", "virons"), ("réduisez", "réduisons"), ("accélérez", "accélérons"),
        ("traversez", "traversons"), ("dégagez", "dégageons"), ("alignez-vous", "alignons-nous"), ("attendez", "attendons"),
        ("rappelez", "rappellerons"), ("prenez", "prenons"), ("affichez", "affichons"), ("suivez", "suivons"), ("passez", "passons")];
    let mut out: Vec<String> = Vec::new();
    for w in body.split(' ') {
        let (core, tail) = match w.find(|c: char| c == ',' || c == '.') { Some(i) => (&w[..i], &w[i..]), None => (w, "") };
        let lc = core.to_lowercase();
        let rep = verbs.iter().find(|(a, _)| *a == lc).map(|(_, b)| {
            if core.chars().next().is_some_and(|c| c.is_uppercase()) { capitalize_first(b) } else { b.to_string() }
        });
        out.push(format!("{}{tail}", rep.unwrap_or_else(|| core.to_string())));
    }
    let body = capitalize_first(out.join(" ").trim());
    if body.is_empty() { cs.to_string() } else { format!("{body}, {cs}") }
}

/// Collationnement propre : sans les mots du contrôleur (« collationnez », « négatif », « vous êtes… ») et,
/// pour un décollage ou un atterrissage, toujours avec la piste (« Autorisé atterrissage, TN7 » refusé le 6/12).
fn clean_readback(r: &str, say: &str, cs: &str) -> String {
    let mut out = r.to_string();
    for w in [", collationnez", " collationnez", "collationnez, ", ", négatif", "négatif, ", ", collationnement correct", "collationnement correct, "] {
        out = out.replace(w, "");
        let up = capitalize_first(w.trim_start_matches([',', ' ']));
        out = out.replace(&up, "");
    }
    let out = out.trim().trim_start_matches([',', ' ']).to_string();
    let mut out = capitalize_first(&out);
    let low = out.to_lowercase();
    let sl = say.to_lowercase();
    let clearance = ["autorisé atterrissage", "autorisé à atterrir", "autorisé décollage", "autorisé au décollage", "autorisé à décoller"]
        .iter().any(|k| sl.contains(k));
    if clearance && !low.contains("piste") {
        if let Some(i) = sl.find("piste ") {
            let rwy: String = say[i + 6..].chars().take_while(|c| c.is_alphanumeric()).collect();
            if !rwy.is_empty() {
                let body = out.trim_end_matches(['.', ' ']).trim_end_matches(cs).trim_end_matches([',', ' ']).to_string();
                out = format!("Piste {rwy}, {}, {cs}", body.to_lowercase().trim_start_matches([',', ' ']));
                out = out.replace(", , ", ", ");
            }
        }
    }
    out
}

/// Collationnement à la première personne : « alignez-vous … et attendez » → « alignons-nous … et attendons »,
/// « maintenez position » → « maintenons position ».
fn we_form(s: &str) -> String {
    let mut out = s.to_string();
    for (a, b) in [("alignez-vous", "alignons-nous"), ("Alignez-vous", "Alignons-nous"), ("attendez", "attendons"),
                   ("maintenez", "maintenons"), ("Maintenez", "Maintenons")] {
        out = out.replace(a, b);
    }
    out
}

/// « montez et maintenez 10000 pieds » → ("10000", "montons et maintenons 10000 pieds") ; « cap 100 » → ("100", "cap 100").
fn readback_elements(say: &str) -> Vec<(String, String)> {
    let low = say.to_lowercase();
    let mut v = vec![];
    let alt = regex::Regex::new(r"(montez|descendez|maintenez)(?: et maintenez)? (?:vers |à )?(\d{3,5}) pieds").unwrap();
    for c in alt.captures_iter(&low) {
        let verb = match &c[1] { "montez" => "montons", "descendez" => "descendons", _ => "maintenons" };
        let keep = if c[0].contains("et maintenez") { " et maintenons" } else { "" };
        v.push((c[2].to_string(), format!("{verb}{keep} {} pieds", &c[2])));
    }
    let fl = regex::Regex::new(r"(montez|descendez)( et maintenez)? (?:au |le )?niveau (\d{2,3})").unwrap();
    for c in fl.captures_iter(&low) {
        let verb = if &c[1] == "montez" { "montons" } else { "descendons" };
        let keep = if c.get(2).is_some() { " et maintenons" } else { "" };
        v.push((c[3].to_string(), format!("{verb}{keep} niveau {}", &c[3])));
    }
    // « maintenez le niveau 360 », « poursuivez la montée vers le niveau 360 » : le niveau se collationne aussi
    // (« TN7 » seul, et le contrôleur recommençait, 01/01 17:43:45 et 17:53:16)
    let keep = regex::Regex::new(r"(maintenez|poursuivez)(?: la montée| la descente)?(?: vers| au)?(?: le)? niveau (\d{2,3})").unwrap();
    for c in keep.captures_iter(&low) {
        if v.iter().any(|(n, _)| n == &c[2]) { continue; }
        let verb = if &c[1] == "maintenez" { "maintenons" } else { "poursuivons" };
        v.push((c[2].to_string(), format!("{verb} niveau {}", &c[2])));
    }
    let hdg = regex::Regex::new(r"\bcap (\d{3})\b").unwrap();
    for c in hdg.captures_iter(&low) { v.push((c[1].to_string(), format!("cap {}", &c[1]))); }
    v
}

/// Nom de SID/STAR à dire : « ATRE7A » → « ATREX sept Alpha » (le point de la procédure qui commence par
/// les mêmes lettres), « IRNMN2 » → « IRNMN deux ». (« ATRE7A » épelé par le contrôleur, 27/12)
fn spoken_procedure(name: &str, fixes: &[String]) -> String {
    let re = regex::Regex::new(r"^([A-Z]{2,5})(\d)([A-Z]?)$").unwrap();
    let Some(c) = re.captures(name) else { return name.to_string() };
    let root = &c[1];
    let fix = fixes.iter().find(|f| f.starts_with(root) && f.len() <= 5 && f.chars().all(|ch| ch.is_ascii_alphabetic()))
        .cloned().unwrap_or_else(|| root.to_string());
    const DIG: [&str; 10] = ["zéro", "un", "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "neuf"];
    const ALPHA: [&str; 26] = ["Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot", "Golf", "Hotel", "India",
        "Juliett", "Kilo", "Lima", "Mike", "November", "Oscar", "Papa", "Quebec", "Romeo", "Sierra", "Tango",
        "Uniform", "Victor", "Whiskey", "X-ray", "Yankee", "Zulu"];
    let d = DIG[c[2].parse::<usize>().unwrap_or(0)];
    match c[3].chars().next() {
        Some(l) => format!("{fix} {d} {}", ALPHA[(l as u8 - b'A') as usize]),
        None => format!("{fix} {d}"),
    }
}

/// Message qui ne contient que l'indicatif (avec « reçu », « bien reçu »…) : un accusé de réception.
fn is_bare_ack(m: &str, cs: &str) -> bool {
    let low = m.to_lowercase().replace(&cs.to_lowercase(), " ");
    low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
        .all(|w| ["reçu", "bien", "copié", "roger", "wilco", "merci"].contains(&w))
}

fn is_question(text: &str) -> bool {
    let low = text.to_lowercase();
    text.contains('?') || ["comment", "explique", "pourquoi", "quoi", "est-ce que", "qu'est-ce"].iter().any(|k| low.contains(k))
}

pub fn log(tag: &str, msg: &str) {
    log_meta(tag, msg, None);
}

/// Journal avec détails pour la page (type de message ATC, réponse attendue...).
/// Débogage : lignes techniques montrées sur la page et dans la console (Configuration → Débogage).
static DBG_FINALE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static DBG_RADAR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static DBG_TAXI: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Fichier de configuration (pour enregistrer le prénom donné au copilote à la voix).
static CFG_PATH: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn log_meta(tag: &str, msg: &str, meta: Option<Value>) {
    use std::sync::atomic::Ordering::Relaxed;
    let t = now();
    journal_write(&format!("{t} [{tag}] {msg}\n"));
    // lignes techniques : toujours dans journal.txt, à l'écran seulement si le débogage les demande
    let hidden = (tag == "Finale" && !DBG_FINALE.load(Relaxed)) || (tag == "radar" && !DBG_RADAR.load(Relaxed))
        || (tag == "Roulage" && msg.contains("recalculé") && !DBG_TAXI.load(Relaxed));
    if hidden { return; }
    println!("{t} [{tag}] {msg}");
    web::push_meta(&t, tag, msg, meta);
}

/// Journal de la session, en UTF-8, dans le dossier de données (journal.txt ; la session précédente
/// est gardée dans journal-precedent.txt). Plus besoin de Tee-Object.
static JOURNAL: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);

fn journal_open() {
    let p = data::path("journal.txt");
    if p.is_file() { let _ = std::fs::rename(&p, data::path("journal-precedent.txt")); }
    if let Ok(f) = std::fs::File::create(&p) { *JOURNAL.lock().unwrap_or_else(|e| e.into_inner()) = Some(f); }
}

fn journal_write(line: &str) {
    use std::io::Write;
    if let Some(f) = JOURNAL.lock().unwrap_or_else(|e| e.into_inner()).as_mut() { let _ = f.write_all(line.as_bytes()); }
}

struct MetarCache(HashMap<String, (Instant, Option<String>)>);

impl MetarCache {
    fn get(&mut self, icao: &str) -> Option<String> {
        let fresh = self.0.get(icao).is_some_and(|(t, _)| t.elapsed() < Duration::from_secs(600));
        if !fresh {
            let old = self.0.get(icao).and_then(|(_, m)| m.clone());
            let m = briefing::fetch_metar(icao).or(old);
            self.0.insert(icao.to_string(), (Instant::now(), m));
        }
        self.0[icao].1.clone()
    }
}

struct App {
    fp: config::FlightPlan,
    lang: String,
    strict: bool,
    squawk: String,
    tracker: tracker::Tracker,
    brain: Brain,
    xp: xplane::XPlane,
    metars: MetarCache,
    voices: Option<std::sync::Arc<voice::Voices>>,
    plan: voice::VoicePlan,
    radio_effect: bool,
    atis_ia: bool,
    force_rwy: bool,
    last_station: Option<(String, i64)>,
    coach: Option<coach::Coach>,
    phraseology: bool,
    coach_speaks: bool,
    /// instructeur en pause : il ne dit plus rien de lui-même (sauf sécurité), garde tout pour le débriefing
    coach_paused: bool,
    /// vitesses maximales des volets (plaquette), pour l'instructeur et le copilote
    flap_limits: String,
    /// commandes propres à l'avion, et commandes du repoussage (Configuration → Copilote)
    custom_cmds: std::collections::HashMap<String, String>,
    pushback_cmd: String,
    pushback_stop_cmd: String,
    pushback_sent: bool,
    /// check-lists lues par le copilote (si le copilote est activé)
    checklists: Option<checklist::Checklists>,
    last_reminder_check: Option<Instant>,
    /// dernier débriefing du vol (réaffiché par /debrief au lieu d'en refaire un)
    last_debrief: Option<String>,
    /// radio du copilote mise en attente par le commandant (« on attend » ... « vas-y »)
    radio_hold: bool,
    /// le pilote a lui-même changé de fréquence (le copilote attend avant d'y toucher)
    pilot_tuned_at: Option<Instant>,
    copilot_tuned_at: Option<Instant>,
    last_com1: f64,
    /// dernier message du contrôleur, dernier guidage radar spontané
    last_atc_at: Option<Instant>,
    last_vector: Option<Instant>,
    /// bandeau des derniers messages ATC dans X-Plane (fichier lu par un script FlyWithLua)
    banner: banner::Banner,
    xplane_path: String,
    /// contraintes déjà rappelées par l'instructeur
    constraint_hinted: std::collections::HashSet<String>,
    /// passage aux points contraints : distance minimale (avec altitude et vitesse), points contrôlés, résultats
    fix_track: HashMap<String, (f64, f64, f64)>,
    fix_checked: std::collections::HashSet<String>,
    fix_results: Vec<Value>,
    last_constraint_check: Option<Instant>,
    last_raw: Option<xplane::Raw>,
    reload: bool,
    /// le pilote commence un nouveau vol (bouton de la page ou avion déplacé au sol)
    new_flight: bool,
    /// explication de l'instructeur à donner après le message du contrôleur (contrainte annulée, plancher…)
    atc_note: Option<String>,
    provider: String,
    last_pilot: Option<(String, Instant)>,
    /// corrige ce que la reconnaissance vocale a mal compris
    corrector: correct::Corrector,
    /// micro : afficher le texte compris dans la zone de saisie au lieu d'émettre
    mic_confirm: bool,
    /// souffleur : phrase à transmettre après chaque message ATC
    prompter: bool,
    prompter_mode: String,
    /// note radio du vol en cours
    radio: stats::Radio,
    flight_saved: bool,
    history: Vec<stats::Flight>,
    /// dernier message ATC (station, texte), pour « Répétez »
    last_atc: Option<(String, String)>,
    /// type du dernier message ATC (pour savoir si le pilote collationnait)
    last_atc_kind: Option<String>,
    model: String,
    /// flèche de guidage au sol (onglet Radio)
    taxi_guidance: bool,
    /// lettre ATIS en cours : (METAR qui l'a produite, rang de la lettre)
    atis_letter: HashMap<String, (String, u8)>,
    /// aéroports dont l'ATIS a été diffusé pendant ce vol (le copilote n'annonce la lettre qu'après l'avoir écouté)
    atis_heard: std::collections::HashSet<String>,
    /// SID et STAR (fichiers CIFP d'X-Plane)
    procs_origin: Option<procedures::Procedures>,
    procs_dest: Option<procedures::Procedures>,
    /// copilote (actions sur l'avion), actions en attente de vérification, résultats des tests
    copilot: Option<copilot::Copilot>,
    pending: Vec<copilot::Pending>,
    copilot_tests: std::collections::BTreeMap<String, bool>,
    cabin: Option<crew::Cabin>,
    /// tâches confiées au copilote, messages radio qu'il doit transmettre, échanges automatiques d'affilée
    duties: copilot::Duties,
    radio_queue: std::collections::VecDeque<(Instant, RadioStep)>,
    auto_exchanges: std::collections::VecDeque<Instant>,
    /// la dernière émission vers le contrôle vient du copilote : il gère la réponse (collationnement, transfert)
    copilot_on_air: bool,
    /// aligné sur la piste depuis (autorisation de décollage donnée par la Tour une fois aligné)
    lined_up_since: Option<Instant>,
    /// dernière descente proposée par le radar (pas plus d'une toutes les 2 min 30)
    descent_hint_at: Option<Instant>,
    /// dernière alerte d'attitude (Bank angle, taux de descente)
    attitude_alert_at: Option<Instant>,
    /// niveau d'alerte relief déjà annoncé (TerrainRadar : 1 = 60 s, 2 = 30 s)
    terrain_level: i64,
    /// dernière fréquence COM2 vue (kHz), pour l'ATIS sur COM2
    last_com2: i64,
    /// dernier message du contrôle collationné par le copilote (pour ne pas le recollationner en boucle)
    last_readback: Option<(String, Instant)>,
    /// derniers messages radio (pour l'instructeur)
    radio_tail: std::collections::VecDeque<String>,
    /// dernière annonce de roulage (pour ne pas la répéter après un recalcul identique)
    taxi_last_say: Option<(String, Instant)>,
    /// « rappelez établi » demandé avant la capture du LOC : (station, message, depuis), envoyé une fois capté
    established_call: Option<(String, String, Instant)>,
    /// appel « au point d'arrêt » demandé avant d'y être : (station, message, depuis)
    holding_call: Option<(String, String, Instant)>,
    /// rappels de l'instructeur sur l'ordre radio (une fois chacun) et chronomètres associés
    hints: std::collections::HashSet<&'static str>,
    hold_since: Option<Instant>,
    vacated_since: Option<Instant>,
    /// dernier appel lancé par le copilote (étape, heure), pour ne jamais le répéter en boucle
    copilot_call: Option<(sequence::Step, Instant, u32)>,
    /// annonces du copilote déjà faites (« dis-moi quand demander le repoussage »...)
    copilot_said: std::collections::HashSet<&'static str>,
    /// étape radio en cours et depuis quand ; l'avion a-t-il bougé depuis le repoussage, et depuis quand est-il arrêté
    step_since: Option<(sequence::Step, Instant)>,
    push_moved: bool,
    /// position au début de l'étape de roulage (le repoussage doit l'avoir fait reculer)
    push_origin: Option<(f64, f64)>,
    stopped_since: Option<Instant>,
    /// tests du copilote en attente (un à la fois)
    test_queue: std::collections::VecDeque<String>,
    traffic: Option<crew::Traffic>,
    /// le commandant a lui-même parlé à la radio (il collationne et appelle lui-même pendant un moment)
    pilot_spoke_at: Option<Instant>,
    /// changement de fréquence demandé trop tôt (« contactez le Départ » au sol) : fait au bon moment
    deferred_contact: Option<(String, f64)>,
    /// transfert en attente de l'accord du commandant
    held_contact: Option<(f64, Option<String>)>,
    /// code transpondeur déjà affiché par le copilote
    squawk_set: Option<String>,
    /// remise de gaz : hauteur minimale récente en approche, remise déjà signalée
    ga_low: Option<(f64, Instant)>,
    ga_done: bool,
    /// positions de contrôle qui ont déjà parlé à l'avion (radar contact donné une fois)
    atc_contacts: HashMap<String, Instant>,
    /// X-Plane est en rejeu (replay) : tout est en pause
    in_replay: bool,
    /// itinéraire de roulage figé (autorisation de roulage, ou après l'atterrissage)
    taxi_follow: Option<taxi::Follow>,
    /// dernier itinéraire proposé au contrôleur (celui qu'il annonce « via … »)
    taxi_tentative: Option<(String, taxi::Route, bool)>,
    taxi_off_since: Option<Instant>,
    /// annonces vocales du copilote pendant le roulage
    taxi_callouts: bool,
    /// écart toléré avant de recalculer l'itinéraire de roulage (plus grand tant qu'on n'a pas rejoint le réseau)
    taxi_off_tol: f64,
    /// guide d'accostage : (poste, distance restante, écart latéral à droite)
    docking: Option<(String, f64, f64)>,
    /// calage de l'accostage : position du point de référence de l'avion par rapport au point du poste (m, + = plus
    /// avancé), mesurée sur l'avion garé par X-Plane au départ ou quand le pilote dit « on est sur le marquage »
    dock_ref: Option<f64>,
    dock_cal_tried: bool,
    dock_said: std::collections::HashSet<&'static str>,
    /// le copilote demande l'accord avant ses appels (configuration ; « appelle sans me demander » l'enlève)
    ask_calls: bool,
    /// altitudes des cartes imposées au contrôleur
    strict_charts: bool,
    /// volume du contrôle pendant une check-list (0 à 1)
    checklist_duck: f32,
    /// appel proposé au commandant, en attente de sa réponse : (clé, question, quand)
    call_ask: Option<(String, String, Instant)>,
    /// heure de la dernière remise de gaz
    ga_at: Option<Instant>,
    /// fréquence sur laquelle le premier appel a été fait
    called_on: Option<f64>,
    /// dernier message réellement émis par le copilote à la radio (le copilote ne dit jamais « c'est parti » sans lui)
    last_tx: Option<(String, Instant)>,
    /// prénom du chef de cabine (signe ses annonces)
    cabin_name: String,
    /// prénom du second PNC
    cabin_name2: String,
    /// alertes radar (transferts) retenues jusqu'au collationnement du message précédent
    held_events: Vec<String>,
    /// dernière émission RADIO du commandant (pas l'interphone)
    pilot_tx_at: Option<Instant>,
    /// dernière demande radio faite à la demande du commandant ; texte de la clairance IFR reçue
    captain_request_at: Option<Instant>,
    ifr_clearance: Option<String>,
    /// relances de la même question sans réponse ; question rendue muette (« arrête de répéter »)
    call_repeats: u32,
    call_muted: Option<String>,
    /// V1 annoncée par le commandant (check-lists)
    v1: Option<f64>,
    /// dernière phrase du copilote (pour ne pas dire deux fois la même chose)
    last_copilot: std::cell::RefCell<Option<(String, Instant)>>,
    /// Dernière réponse à un élément de check-list (réponse répétée quelques secondes après : ignorée).
    last_cl_answer: Option<Instant>,
    /// appel accepté (« oui », « vas-y ») : fait au prochain passage (valable 30 s)
    call_ok: Option<(String, Instant)>,
    /// appel refusé (« non », « attends ») : reproposé plus tard
    call_refused: Option<(String, Instant)>,
    last_taxi_write: Option<Instant>,
    /// guidage au sol pour la page (calculé à chaque passage)
    taxi_status: Value,
    /// consignes du commandant (« on garde 6000 jusqu'à WAKER ») : (résumé, demande radio, depuis)
    captain_orders: Vec<(String, String, Instant)>,
    /// le contrôle contredit une consigne : collationnement en attente de l'accord du commandant
    /// (collationnement, position de contrôle, demande à faire si le commandant négocie, depuis)
    pending_confirm: Option<(String, String, String, Instant)>,
    /// le copilote vient de négocier : la réponse du contrôle est celle qu'on a demandée, on la collationne
    negotiated_at: Option<Instant>,
    /// « tais-toi » : le copilote ne parle plus (sauf pour collationner) jusqu'à « vas-y »
    copilot_quiet: bool,
}

impl App {
    fn airport_for(&self, st: &Station) -> Option<&Airport> {
        match (&self.tracker.dest, &self.tracker.origin) {
            (Some(d), _) if d.icao == st.icao => Some(d),
            (_, o) => o.as_ref(),
        }
    }

    fn context(&mut self, st: &Station) -> Value {
        let apt = self.airport_for(st).cloned();
        let brief = apt.as_ref().map(|a| {
            let metar = self.metars.get(&a.icao);
            let active = self.active_runway_for(a);
            let freqs: serde_json::Map<String, Value> = a.freqs.iter()
                .filter_map(|(k, v)| v.first().map(|f| (k.clone(), json!(f.mhz)))).collect();
            json!({
                "icao": a.icao, "nom": a.name, "altitude_ft": a.elev_ft,
                "pistes": a.runway_ends().iter().map(|e| e.name).collect::<Vec<_>>(),
                "piste_en_service": active,
                "frequences": freqs,
                "metar": metar.clone(),
                "qnh": metar.as_deref().and_then(briefing::parse_qnh),
            })
        });
        let label = station_label(&st.kind, &self.lang);
        let pos = format!("{} {label}", apt.as_ref().map(|a| a.name.clone()).unwrap_or(st.icao.clone()));
        // roulage : itinéraire réel d'après le réseau de taxiways d'X-Plane
        let active_rwy = brief.as_ref().and_then(|b| b["piste_en_service"].as_str().map(String::from));
        let plan = self.taxi_plan(active_rwy.as_deref());
        // c'est cet itinéraire que le contrôleur annonce : il sera figé à l'autorisation
        if self.taxi_follow.is_none() { self.taxi_tentative = plan.clone().map(|(to, r)| (to, r, self.tracker.been_airborne)); }
        let roulage = plan.map(|(to, r)| json!({
            "vers": to, "via": r.via, "pistes_a_traverser": r.crossings, "distance_m": r.length_m.round() }));
        let point_arret = self.holding_point_now();
        let atis = apt.as_ref().map(|a| self.atis_info(a));
        // SID avant le décollage, STAR ensuite (seulement la branche volée ; une SID seulement si le plan de vol la nomme)
        let route = self.route_words();
        let airborne = self.tracker.been_airborne;
        let key = if airborne { "star" } else { "sid" };
        let list = if airborne { self.procs_dest.as_ref().map(|p| &p.stars) } else { self.procs_origin.as_ref().map(|p| &p.sids) };
        let proc_info = match (list, active_rwy.as_deref()) {
            (Some(list), Some(rwy)) if !list.is_empty() => {
                let names = procedures::choose(list, rwy, &route, airborne).1;
                let c = self.chosen_procedure(!airborne, rwy);
                let mut j = json!({ "piste": rwy,
                    // au départ, la SID qui rejoint le premier point de la route est donnée même si le plan ne la nomme pas
                    // (clairance sans SID à Paris-CDG le 11/12, 20:01:00) ; à l'arrivée, seulement la STAR nommée
                    "propose": c.as_ref().filter(|x| x.2 || !airborne).map(|(p, t, _, _)| match t { Some(t) => format!("{} transition {t}", p.name), None => p.name.clone() }),
                    "contraintes": c.as_ref().map(|x| x.3.iter().map(|k| k.text()).collect::<Vec<_>>()).unwrap_or_default(),
                    "possibles": names });
                // nom parlé : « ATRE7A » se dit « ATREX sept Alpha » (le point complet, puis le chiffre et la lettre)
                if let Some((p, _, _, _)) = c.as_ref() {
                    j["propose_a_dire"] = json!(spoken_procedure(&p.name, &p.fixes));
                }
                if !airborne && c.is_none() {
                    j["sans_sid"] = json!(match route.first() {
                        Some(f) => format!("Le plan de vol ne nomme aucune SID : clairance « après décollage, direct {f} » (n'impose aucune SID)."),
                        None => "Le plan de vol ne nomme aucune SID : « départ selon plan de vol » (n'impose aucune SID).".to_string(),
                    });
                }
                if airborne && c.as_ref().is_some_and(|x| !x.2) {
                    j["sans_star"] = json!("Le plan de vol ne nomme pas de STAR (points seulement) : ne dis jamais « via l'arrivée » ; \
                        fais descendre point par point (« descendez 6000 pieds pour WAKER »).");
                }
                Some(j)
            }
            _ => None,
        };
        // approche aux instruments prévue (ILS de la piste en service) et ses contraintes publiées
        let approach_info = (self.tracker.been_airborne).then(|| {
            let rwy = active_rwy.as_deref()?;
            let a = procedures::approach_for(&self.procs_dest.as_ref()?.approaches, rwy)?;
            let (kind, r) = procedures::approach_kind(&a.name);
            Some(json!({ "nom": format!("{kind} {}", r.unwrap_or_default()),
                         "contraintes": procedures::approach_constraints(a, &self.route_words()).iter().map(|k| k.text()).collect::<Vec<_>>() }))
        }).flatten();
        let arrival = self.arrival_situation();
        // plancher de sécurité : contrainte du prochain point (et le point suivant si elle est annulée)
        let floor = self.arrival_floor().map(|a| json!({ "prochain_point": a[0].0, "plancher_securite_ft": a[0].1,
            "si_contrainte_annulee_pas_sous_ft": a.get(1).map(|x| x.1) }));
        json!({
            "station": { "position": pos.trim(), "kind": st.kind, "frequence": st.mhz },
            "indicatif": self.fp.callsign_spoken,
            "ordre_radio": { "etape_attendue": sequence::next(&self.tracker).label(),
                             "station_attendue": sequence::next(&self.tracker).station() },
            "type_avion": self.fp.aircraft,
            "plan_de_vol": { "origine": self.fp.origin, "destination": self.fp.destination,
                "vol_local": self.fp.origin.eq_ignore_ascii_case(&self.fp.destination),
                             "route": self.fp.route, "niveau_croisiere_ft": self.fp.cruise_ft,
                             // altitude de la clairance : le niveau du plan de vol s'il est bas (vol local à 10000 ft),
                             // sinon une montée initiale de 10000 ft (FL ensuite par le Départ)
                             "altitude_initiale_ft": self.fp.cruise_ft.map(|c| if c <= 15000 { c } else { 10000 }),
                             "degagement": self.fp.alternate },
            "avion": self.tracker.summary(),
            "plancher_securite": floor,
            // trop loin pour l'Approche ou le Départ : c'est le Contrôle (Approche de Los Angeles à 185 NM, 01/01)
            "secteur": self.sector_hint(st),
            // relief sondé dans X-Plane (et TerrainRadar s'il est là) : altitude minimale pour le guidage radar
            "relief": self.relief_info(),
            // guidage radar vers l'interception (« demande vecteurs pour l'ILS », « je suis perdu »)
            "guidage_radar": self.vectors_info(),
            "carte_stricte": self.strict_charts,
            "position_reelle": self.position_word(),
            // déjà en contact avec cette position : pas de nouveau « radar contact »
            "deja_en_contact": self.atc_contacts.get(&st.kind).is_some_and(|t| t.elapsed() < Duration::from_secs(1800)),
            "autorisations_en_cours": serde_json::to_value(&self.tracker.clr).unwrap(),
            "incidents_en_cours": self.tracker.open_incidents(),
            "incidents_deja_traites": self.tracker.incidents.iter().filter(|i| i.traite).count(),
            "aeroport": brief,
            "piste_en_service": brief.as_ref().and_then(|b| b["piste_en_service"].as_str().map(String::from)),
            "code_transpondeur_propose": self.squawk,
            "roulage": roulage,
            "point_arret_actuel": point_arret,
            "atis": atis,
            key: proc_info,
            "approche_prevue": approach_info,
            "situation_arrivee": arrival,
            "trafic_recent": self.traffic.as_ref().map(|t| t.context()),
        })
    }

    /// Poste de stationnement à l'arrivée : celui d'où l'avion est parti (même aéroport), sinon un poste au contact
    /// pour gros porteur près du centre de l'aéroport.
    fn arrival_gate(&self) -> Option<taxi::Gate> {
        let a = self.tracker.dest.as_ref().filter(|_| self.tracker.been_airborne)?;
        let same = self.tracker.origin.as_ref().is_some_and(|o| o.icao == a.icao);
        self.tracker.parking.filter(|_| same).and_then(|(la, lo)| a.taxi.gate_at(la, lo))
            .or_else(|| a.taxi.choose_gate((a.lat, a.lon))).cloned()
    }

    /// Aéroport où l'avion roule : le départ avant le vol, la destination après.
    fn ground_airport(&self) -> Option<&Airport> {
        if self.tracker.been_airborne { self.tracker.dest.as_ref().or(self.tracker.origin.as_ref()) }
        else { self.tracker.origin.as_ref() }
    }

    /// Itinéraire de roulage : vers le point d'arrêt de la piste assignée (ou en service) avant le vol,
    /// vers le parking après l'atterrissage.
    fn taxi_plan(&self, active: Option<&str>) -> Option<(String, taxi::Route)> {
        // itinéraire déjà figé : c'est lui (le contrôleur ne change pas d'avis en cours de route)
        if let Some(f) = self.taxi_follow.as_ref().filter(|f| f.inbound == self.tracker.been_airborne) {
            return Some((f.to.clone(), f.route.clone()));
        }
        self.taxi_plan_fresh(active)
    }

    /// Itinéraire calculé depuis la position actuelle.
    fn taxi_plan_fresh(&self, active: Option<&str>) -> Option<(String, taxi::Route)> {
        let (r, s) = (self.last_raw.as_ref()?, self.tracker.s.as_ref()?);
        if !s.on_ground { return None; }
        let a = self.ground_airport()?;
        if a.taxi.edges.is_empty() { return None; }
        let (lat, lon) = (r.g("lat"), r.g("lon"));
        if !self.tracker.been_airborne {
            let ends = a.runway_ends();
            let rwy = self.tracker.clr.runway.clone().filter(|x| ends.iter().any(|e| e.name == x))
                .or_else(|| active.map(String::from))?;
            let e = ends.iter().find(|e| e.name == rwy)?;
            let route = a.taxi.route_to_runway(lat, lon, &rwy, (e.thr.lat, e.thr.lon))?;
            Some((format!("point d'arrêt piste {rwy}"), route))
        } else {
            // itinéraire du retour seulement une fois la piste dégagée (pas pendant la décélération)
            if s.gs_kt > 25.0 { return None; }
            // le poste : celui du départ (même aéroport), sinon un poste au contact pour gros porteur
            if let Some(g) = self.arrival_gate() {
                if let Some(r) = a.taxi.route_to_gate(lat, lon, &g) {
                    let to = if g.name.is_empty() { "parking".to_string() } else { format!("poste {}", g.name) };
                    return Some((to, r));
                }
            }
            let same = self.tracker.origin.as_ref().is_some_and(|o| o.icao == a.icao);
            let to = self.tracker.parking.filter(|_| same)?;
            Some(("parking".into(), a.taxi.route_to_point(lat, lon, to)?))
        }
    }

    /// Point d'arrêt où se trouve l'avion (seuil le plus proche parmi les pistes de la zone active).
    fn holding_point_now(&self) -> Option<String> {
        let (r, s) = (self.last_raw.as_ref()?, self.tracker.s.as_ref()?);
        if !s.on_ground { return None; }
        let a = self.ground_airport()?;
        let (lat, lon) = (r.g("lat"), r.g("lon"));
        let rwys = a.taxi.holding_at(lat, lon)?;
        let ends = a.runway_ends();
        rwys.iter().filter_map(|n| ends.iter().find(|e| e.name == n))
            .min_by(|x, y| airport::haversine_m(lat, lon, x.thr.lat, x.thr.lon)
                .partial_cmp(&airport::haversine_m(lat, lon, y.thr.lat, y.thr.lon)).unwrap())
            .map(|e| e.name.to_string())
    }

    /// Lettre ATIS déjà donnée pour l'aéroport de la phase (départ au sol, destination en vol).
    fn known_atis_letter(&self) -> Option<String> {
        const ALPHA: [&str; 26] = ["Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot", "Golf", "Hotel", "India",
            "Juliett", "Kilo", "Lima", "Mike", "November", "Oscar", "Papa", "Quebec", "Romeo", "Sierra", "Tango",
            "Uniform", "Victor", "Whiskey", "X-ray", "Yankee", "Zulu"];
        let a = if self.tracker.been_airborne || self.tracker.s.as_ref().is_some_and(|s| !s.on_ground) { self.tracker.dest.as_ref() }
            else { self.tracker.origin.as_ref() }?;
        if !self.atis_heard.contains(&a.icao) { return None; }
        self.atis_letter.get(&a.icao).map(|(_, i)| ALPHA[*i as usize].to_string())
    }

    /// Lettre ATIS : change à chaque nouveau METAR (vérifiée seulement avec l'ATIS du programme).
    fn atis_info(&mut self, a: &Airport) -> Value {
        if !self.atis_ia { return json!({ "lettre": null }); }
        let metar = self.metars.get(&a.icao).unwrap_or_default();
        // une lettre par aéroport : une seule lettre partagée changeait à chaque passage d'un aéroport
        // à l'autre (November, Oscar, Quebec en une minute à Brest, 19/12 20:44–20:45)
        let idx = match self.atis_letter.get(&a.icao) {
            Some((m, i)) if *m == metar => *i,
            Some((_, i)) => (*i + 1) % 26,
            None => rand::random::<u8>() % 26,
        };
        self.atis_letter.insert(a.icao.clone(), (metar, idx));
        const ALPHA: [&str; 26] = ["Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot", "Golf", "Hotel", "India",
            "Juliett", "Kilo", "Lima", "Mike", "November", "Oscar", "Papa", "Quebec", "Romeo", "Sierra", "Tango",
            "Uniform", "Victor", "Whiskey", "X-ray", "Yankee", "Zulu"];
        json!({ "lettre": ALPHA[idx as usize] })
    }

    /// Guidage au sol pour la page : flèche, consigne en clair, plan autour de l'avion.
    fn guidance(&mut self) -> Value {
        if !self.taxi_guidance { return Value::Null; }
        let (Some(r), Some(s)) = (self.last_raw.clone(), self.tracker.s.clone()) else { return Value::Null };
        if !s.on_ground || (s.runway_aligned.is_some() && !self.tracker.been_airborne) { return Value::Null; }
        if !self.tracker.been_airborne && (self.tracker.clr.takeoff || self.tracker.clr.lineup) { return Value::Null; }
        let net = self.ground_airport().map(|a| a.taxi.clone());
        let Some(f) = self.taxi_follow.as_mut() else { return Value::Null };
        if f.reversing { return json!({ "repoussage": true }); }
        let g = f.guide(r.g("lat"), r.g("lon"), r.g("hdg_true"), s.gs_kt);
        let map = net.map(|n| f.map(&n, r.g("lat"), r.g("lon"), 450.0)).unwrap_or(Value::Null);
        json!({ "vers": f.to, "via": f.route.via, "traverser": f.route.crossings, "guide": g,
                "consigne": f.instruction(), "sur": f.current_name(), "hors_itineraire_m": f.off_m.round(),
                "cap": (r.g("hdg_true") * 10.0).round() / 10.0, "vitesse_ms": (r.gs_ms * 10.0).round() / 10.0, "plan": map,
                "accostage": self.docking.as_ref().map(|(n, rem, lat)| json!({ "poste": n, "reste_m": (rem * 10.0).round() / 10.0,
                    "ecart_m": (lat * 10.0).round() / 10.0 })) })
    }

    /// Roulage : fige l'itinéraire à l'autorisation (ou après l'atterrissage), suit la progression, le recalcule si
    /// l'avion s'en écarte, fait les annonces du copilote et écrit la consigne et le plan pour X-Plane.
    fn taxi_tick(&mut self) {
        let (Some(r), Some(s)) = (self.last_raw.clone(), self.tracker.s.clone()) else { return };
        let inbound = self.tracker.been_airborne;
        // au départ : plus de guidage une fois aligné ou autorisé à décoller (ni pendant la course au décollage)
        let c = &self.tracker.clr;
        // à l'arrivée : seulement après l'autorisation du Sol (ou 3 min après avoir dégagé, si personne ne la donne)
        let inbound_ok = c.taxi_in || self.vacated_since.is_some_and(|t| t.elapsed() > Duration::from_secs(180));
        let wanted = s.on_ground && self.taxi_guidance && if inbound { s.gs_kt < 40.0 && inbound_ok } else {
            c.taxi && !c.takeoff && !c.lineup && s.gs_kt < 40.0 && s.runway_aligned.is_none()
                && self.tracker.phase != tracker::Phase::TakeoffRoll };
        if !wanted {
            if self.taxi_follow.take().is_some() { self.banner.taxi(None, None); }
            self.taxi_status = Value::Null;
            return;
        }
        let (lat, lon) = (r.g("lat"), r.g("lon"));
        if self.taxi_follow.as_ref().is_none_or(|f| f.inbound != inbound) {
            let plan = self.taxi_tentative.take().filter(|(_, _, b)| *b == inbound).map(|(t, r, _)| (t, r))
                .or_else(|| self.taxi_plan_fresh(None));
            let Some((to, route)) = plan else { return };
            log("Roulage", &format!("itinéraire figé : {}{} m vers {to}", if route.via.is_empty() { String::new() }
                else { format!("via {} · ", route.via.join(", ")) }, route.length_m.round()));
            self.taxi_follow = Some(taxi::Follow::new(to, route, inbound));
        }
        let Some(f) = self.taxi_follow.as_mut() else { return };
        f.update(lat, lon);
        // écart de plus de 60 m pendant 5 s en roulant : nouvel itinéraire depuis la position
        // (loin du réseau, au parking ou en sortie de repoussage, l'écart reste grand tant que l'avion n'a pas rejoint
        // le taxiway : la tolérance est alors l'écart au moment du calcul, plus 40 m)
        if f.off_m > self.taxi_off_tol.max(60.0) && s.gs_kt > 2.0 {
            let t = *self.taxi_off_since.get_or_insert_with(Instant::now);
            if t.elapsed() > Duration::from_secs(5) {
                self.taxi_off_since = None;
                let old_via = self.taxi_follow.take().map(|f| f.route.via.clone()).unwrap_or_default();
                if let Some((to, route)) = self.taxi_plan_fresh(None) {
                    let same = route.via == old_via;
                    log("Roulage", &format!("itinéraire recalculé : via {} vers {to}{}", route.via.join(", "), if same { " (inchangé)" } else { "" }));
                    if !same && self.taxi_callouts && self.copilot.is_some() {
                        self.copilot_say(&format!("On a quitté l'itinéraire : nouveau chemin via {}.", route.via.join(", ")));
                    }
                    let mut nf = taxi::Follow::new(to, route, inbound);
                    nf.update(lat, lon);
                    self.taxi_off_tol = nf.off_m + 40.0;
                    self.taxi_follow = Some(nf);
                }
                return;
            }
        } else {
            self.taxi_off_since = None;
            // l'avion a rejoint l'itinéraire : tolérance normale
            if f.off_m < 30.0 { self.taxi_off_tol = 60.0; }
        }
        let Some(f) = self.taxi_follow.as_mut() else { return };
        // annonces du copilote : un virage à 120 m, une piste à traverser à 150 m, l'arrivée à 100 m
        let mut say = vec![];
        // au départ, pas d'annonce moteurs arrêtés (repoussage, démarrage : « Prochaine à droite » le 10/12, 19:42:12)
        if self.taxi_callouts && s.gs_kt > 2.0 && !f.reversing && (inbound || s.engines) {
            if let Some((d, side, onto, i)) = f.next_turn() {
                // un seul virage annoncé par taxiway : « à droite sur BD9 » puis « à gauche sur BD9 » 20 s après
                // (19/12 22:28:56–22:29:16) ; l'arrivée au poste dit « vers le poste », pas « sur poste »
                let same_name = !onto.is_empty() && f.said.contains(&format!("n{onto}"));
                if (40.0..130.0).contains(&d) && f.said.insert(format!("t{i}")) && !same_name {
                    if !onto.is_empty() { f.said.insert(format!("n{onto}")); }
                    let dest = if onto.to_lowercase().starts_with("poste") { format!(" vers le {}", onto.to_lowercase()) }
                        else if onto.is_empty() { String::new() } else { format!(" sur {onto}") };
                    say.push(format!("Prochaine à {side}{dest}."));
                }
            }
            if let Some((d, rwy)) = f.next_crossing() {
                if d < 160.0 && f.said.insert(format!("x{rwy}")) { say.push(format!("Piste {rwy} à traverser dans {} mètres.", ((d / 10.0).round() * 10.0) as i64)); }
            }
            if f.remaining() < 110.0 && f.said.insert("end".into()) {
                say.push(if f.inbound { format!("{} juste devant : suis le guide d'accostage.", capitalize_first(&f.to)) }
                         else { format!("{} dans 100 mètres.", capitalize_first(&f.to)) });
            }
        }
        let instr = f.instruction();
        let cur = f.current_name();
        let net = self.ground_airport().map(|a| a.taxi.clone());
        let map = if self.last_taxi_write.is_none_or(|t| t.elapsed() >= Duration::from_millis(900)) {
            self.last_taxi_write = Some(Instant::now());
            self.taxi_follow.as_ref().zip(net).map(|(f, n)| f.map(&n, lat, lon, 450.0))
        } else { None };
        let line = format!("{}{instr}", if cur.is_empty() { String::new() } else { format!("Tu es sur {cur} · ") });
        // guide d'accostage : poste de l'arrivée, sauf avion garé (frein de parc serré, arrêté)
        let parked = s.gs_kt < 0.5 && r.g("park_brake") > 0.5;
        let to_stand = self.taxi_follow.as_ref().is_some_and(|f| f.to.starts_with("poste"));
        let gate = if inbound && to_stand && !parked { self.arrival_gate() } else { None };
        // calage mesuré : l'arrêt est là où X-Plane gare cet avion (le marquage au sol), roue avant décalée d'autant
        let nose_m = taxi::nose_ahead_m(r.g("nose_gear_z"));
        let gate = gate.map(|mut g| {
            if let Some(d) = self.dock_ref { (g.lat, g.lon) = taxi::offset(g.lat, g.lon, g.hdg, d + nose_m); }
            g
        });
        self.banner.set_stand(gate.as_ref().map(|g| (g.name.clone(), g.lat, g.lon, g.hdg)));
        // le poste marque la roue avant (positionnement X-Plane) : on mesure depuis le train avant, pas depuis
        // le centre de l'avion, sinon un 787 s'arrête 25 m trop loin, dans l'aérogare
        let nose = taxi::nose_ahead_m(r.g("nose_gear_z"));
        let (nlat, nlon) = taxi::offset(lat, lon, r.g("hdg_true"), nose);
        self.docking = gate.map(|g| {
            let (rem, lat_m) = taxi::docking(&g, nlat, nlon);
            (g.name.clone(), rem, lat_m)
        }).filter(|(_, rem, lat_m)| *rem < 80.0 && *rem > -20.0 && lat_m.abs() < 40.0);
        if let Some((_, rem, _)) = self.docking {
            if rem.abs() < 1.0 && s.gs_kt < 3.0 && self.dock_said.insert("stop") { say.push("Stop. On est au poste.".into()); }
            if rem < -2.0 && self.dock_said.insert("trop") { say.push("Trop loin, on a dépassé la marque.".into()); }
        } else if !inbound { self.dock_said.clear(); }
        self.banner.taxi(Some(line), map.map(|m| (m, r.g("hdg_true"), (lat, lon))));
        // même annonce il y a moins de 45 s (itinéraire recalculé à l'identique) : pas deux fois
        say.retain(|m| !self.taxi_last_say.as_ref().is_some_and(|(x, t)| x == m && t.elapsed() < Duration::from_secs(45)));

        if let Some(m) = say.last() { self.taxi_last_say = Some((m.clone(), Instant::now())); }
        if self.copilot.is_some() { for m in say { self.copilot_say(&m); } }
        self.taxi_status = self.guidance();
    }

    /// Poste le plus proche de l'avion arrêté, aligné sur son cap : (poste, position du point de référence de
    /// l'avion le long de l'axe du poste, en m, + = plus avancé que le point du poste).
    fn gate_here(&self) -> Option<(String, f64)> {
        let s = self.tracker.s.as_ref()?;
        if !s.on_ground || s.gs_kt > 1.0 { return None; }
        let r = self.last_raw.as_ref()?;
        let (lat, lon, hdg) = (r.g("lat"), r.g("lon"), r.g("hdg_true"));
        let a = self.ground_airport()?;
        a.taxi.gates.iter().filter_map(|g| {
            let (rem, lat_m) = taxi::docking(g, lat, lon);
            let dh = ((hdg - g.hdg + 540.0) % 360.0 - 180.0).abs();
            (rem.abs() < 45.0 && lat_m.abs() < 6.0 && dh < 20.0).then(|| (g.name.clone(), -rem, rem.abs() + lat_m.abs()))
        }).min_by(|x, y| x.2.total_cmp(&y.2)).map(|(n, d, _)| (n, d))
    }

    /// Enregistre le calage de l'accostage depuis la position actuelle (l'avion est sur le marquage).
    fn dock_calibrate(&mut self, manual: bool) -> bool {
        let Some((name, d)) = self.gate_here() else {
            if manual { self.copilot_say("Je ne vois pas de poste aligné sous l'avion : arrête-toi sur la marque, nez dans l'axe, puis redis-le."); }
            return false;
        };
        let d = (d * 10.0).round() / 10.0;
        self.dock_ref = Some(d);
        let _ = std::fs::write(data::path("calage_accostage.txt"), format!("{d}"));
        log("Accostage", &format!("calage {} au {name} : point de l'avion à {d:+.1} m du point du poste", if manual { "donné par le pilote" } else { "mesuré au départ" }));
        if manual { self.copilot_say(&format!("Noté : au poste, le guide t'arrêtera exactement à cette position ({name}).")); }
        true
    }

    /// Au début de la session, avion posé par X-Plane au poste et pas encore déplacé : c'est la position du marquage.
    fn dock_auto_calibrate(&mut self) {
        // un calage déjà enregistré (surtout celui donné par le pilote) n'est pas remplacé
        if self.dock_cal_tried || self.tracker.been_airborne || self.dock_ref.is_some() { return; }
        let Some(s) = self.tracker.s.as_ref() else { return };
        // l'avion a bougé (repoussage, roulage) : ce n'est plus la place où X-Plane l'a posé
        if s.gs_kt > 1.0 || self.tracker.clr.pushback { self.dock_cal_tried = true; return; }
        // on réessaie tant qu'il est immobile (X-Plane peut finir de charger le vol après la connexion),
        // moteurs allumés ou non
        if self.dock_calibrate(false) { self.dock_cal_tried = true; }
    }

    /// Aéroports du vol, sans doublon (départ = destination pour un tour de piste).
    fn airports(&self) -> Vec<&Airport> {
        let mut v: Vec<&Airport> = vec![];
        for a in [&self.tracker.origin, &self.tracker.dest].into_iter().flatten() {
            if !v.iter().any(|x| x.icao == a.icao) { v.push(a); }
        }
        v
    }

    /// COM1 est-il réglé sur une fréquence ATIS ?
    fn on_atis(&self) -> bool {
        self.tracker.s.is_some() && resolve_station(&self.tracker, true).is_some_and(|s| s.kind == "ATIS")
    }

    fn speak_atc(&self, kind: &str, text: &str) {
        let Some(v) = &self.voices else { return };
        if self.on_atis() && kind != "ATIS" {
            log("radio", "(voix coupée : COM1 est sur l'ATIS)");
            return;
        }
        v.say(voice::Utterance { text: text.into(), voice: self.plan.for_station(kind), radio: self.radio_effect, gain: self.atc_gain() });
    }

    fn ask(&mut self, st: &Station, pilot: Option<&str>, event: Option<&str>) {
        // l'indicateur s'allume avant la météo (qui peut prendre quelques secondes)
        web::set_thinking(true);
        let ctx = self.context(st);
        let res = self.brain.respond(&ctx, pilot, event);
        web::set_thinking(false);
        match res {
            Ok(mut out) => {
                self.guard_atc(st, &mut out);
                self.tracker.apply(&out["set"]);
                let say = out["say"].as_str().unwrap_or("").trim().to_string();
                self.tracker.apply_from_text(&say);
                if !say.is_empty() {
                    if self.tracker.s.as_ref().is_some_and(|s| !s.on_ground) { self.atc_contacts.insert(st.kind.clone(), Instant::now()); }
                    let meta = self.atc_meta(&out, &say);
                    // note radio : une « correction » ne compte que si elle répond à un collationnement du pilote
                    let kind = meta["type"].as_str().unwrap_or("info").to_string();
                    let counts = kind != "correction" || (pilot.is_some() && self.last_atc_kind.as_deref() == Some("collationner"));
                    // échange géré par le copilote (tâche radio, ou réponse à son propre appel) : pas noté au commandant
                    if !(self.duties.radio || self.copilot_on_air) && counts { self.radio.atc(&kind, &say); }
                    if pilot.is_some() || kind == "collationner" { self.last_atc_kind = Some(kind.clone()); }
                    self.copilot_answer(&out);
                    self.last_atc = Some((st.kind.clone(), say.clone()));
                    self.push_tail(format!("{} : {say}", station_label(&st.kind, &self.lang)));
                    // clairance IFR du Prévol : gardée telle quelle pour le copilote
                    if st.kind == "DEL" && say.to_lowercase().contains("transpondeur") { self.ifr_clearance = Some(say.clone()); }
                    self.last_atc_at = Some(Instant::now());
                    let next_f = out["set"]["next_frequency"].as_f64().filter(|f| (118.0..137.0).contains(f));
                    self.banner.atc(station_label(&st.kind, &self.lang), &kind, &say,
                                    meta["reponse"].as_str().map(String::from), next_f);
                    log_meta(&station_label(&st.kind, &self.lang).to_uppercase(), &say, Some(meta));
                    self.speak_atc(&st.kind, &say);
                    if let Some(n) = self.atc_note.take() { if self.coach.is_some() { self.instructor_say(&n); } else { log("radar", &n); } }
                }
                let by_copilot = pilot.is_some_and(|p| p.starts_with(COPILOT_RADIO));
                if pilot.is_some() && self.phraseology && !by_copilot {
                    if let Some(c) = out["coach"].as_str().map(str::trim).filter(|c| !c.is_empty() && *c != "null") {
                        let c = coach::brief(c, 200);
                        self.radio.remarques += 1;
                        if !self.coach_paused {
                            log("INSTRUCTEUR", &format!("Phraséologie : {c}"));
                            self.instructor_voice(&c);
                        }
                    }
                }
            }
            Err(e) => log("Erreur IA", &e),
        }
    }

    /// Garde-fous sur la réponse du contrôleur, d'après la position réelle de l'avion :
    /// la Tour n'aligne ni ne fait décoller un avion qui n'est pas au point d'arrêt, et ne le transfère
    /// au Départ qu'une fois en l'air (le transfert viendra après le décollage).
    fn guard_atc(&mut self, st: &Station, out: &mut Value) {
        // chiffres en lettres (« un zéro mille ») : en chiffres, pour le programme comme pour l'affichage
        if let Some(t) = out["say"].as_str().map(correct::spelled_numbers) { out["say"] = json!(t); }
        if let Some(t) = out["reponse_attendue"].as_str().map(correct::spelled_numbers) { out["reponse_attendue"] = json!(t); }
        // fréquence donnée dans le texte (« contactez l'Approche 124.050 ») mais pas dans les données : on la lit
        if out["set"]["next_frequency"].as_f64().is_none() {
            let say = out["say"].as_str().unwrap_or("").to_lowercase();
            if let Ok(re) = regex::Regex::new(r"(?:contactez|appelez|rappelez|passez)\D{0,40}?(1[1-3]\d)[.,](\d{1,3})") {
                if let Some(c) = re.captures(&say) {
                    if let Ok(f) = format!("{}.{}", &c[1], &c[2]).parse::<f64>() {
                        if (118.0..137.0).contains(&f) {
                            if !out["set"].is_object() { out["set"] = json!({}); }
                            out["set"]["next_frequency"] = json!(f);
                        }
                    }
                }
            }
        }
        // « niveau 23000 pieds » → « niveau 230 » ; « niveau 5000 pieds » → « 5000 pieds » (19/12 21:55:10, 22:06:36)
        if let Some(t) = out["say"].as_str().map(fix_level_words) { out["say"] = json!(t); }
        // compte rendu d'incident annoncé une seule fois (répété dans l'autorisation d'approche, 19/12 22:20:00)
        if let Some(t) = out["say"].as_str().map(String::from) {
            if t.to_lowercase().contains("compte rendu d'incident") {
                if self.hints.contains("incident_said") {
                    let re = regex::Regex::new(r"(?i)\s*un compte rendu d'incident sera établi[^.]*\.").unwrap();
                    out["say"] = json!(re.replace_all(&t, "").trim().to_string());
                } else { self.hints.insert("incident_said"); }
            }
        }
        // fréquence inconnue (inventée, ou d'un autre aéroport) : remplacée par la vraie fréquence de la position
        // nommée (« Sol 121.900 » inventé à Brest, « Approche 121.155 » de Paris juste après Brest)
        self.fix_frequency(out);
        // altitude donnée dans le texte mais pas dans les données : on la lit
        if out["set"]["altitude_ft"].as_f64().is_none() {
            if let Some(a) = out["say"].as_str().and_then(parse_altitude) {
                if !out["set"].is_object() { out["set"] = json!({}); }
                out["set"]["altitude_ft"] = json!(a);
            }
        }
        let Some(s) = self.tracker.s.clone() else { return };
        // en montée initiale, jamais une altitude inférieure à l'altitude actuelle (« montez 4000 » à 5500 ft)
        let say_l = out["say"].as_str().unwrap_or("").to_lowercase();
        let climb_order = (say_l.contains("montez") || say_l.contains("poursuivez la montée"))
            && !say_l.contains("descendez") && !say_l.contains("redescendez");
        // l'avion a dépassé son altitude autorisée : « redescendez » est légitime, on n'y touche pas
        let busted = self.tracker.clr.altitude_ft.is_some_and(|c| s.alt_ft > c as f64 + 250.0);
        if !s.on_ground && s.vs_fpm > 300.0 && self.tracker.phase == tracker::Phase::Departure && climb_order && !busted {
            if let Some(a) = out["set"]["altitude_ft"].as_f64().filter(|a| *a < s.alt_ft - 200.0) {
                let keep = self.tracker.clr.altitude_ft.filter(|x| *x as f64 > s.alt_ft + 200.0)
                    .or(self.fp.cruise_ft.filter(|x| *x as f64 > s.alt_ft + 200.0));
                if let Some(k) = keep {
                    let say = out["say"].as_str().unwrap_or("").replace(&format!("{a:.0}"), &k.to_string());
                    log("radar", &format!("(altitude {a:.0} ft donnée à un avion qui monte à {:.0} ft : remplacée par {k} ft)", s.alt_ft));
                    out["say"] = json!(say);
                    out["set"]["altitude_ft"] = json!(k);
                    if let Some(r) = out["reponse_attendue"].as_str().map(|r| r.replace(&format!("{a:.0}"), &k.to_string())) {
                        out["reponse_attendue"] = json!(r);
                    }
                }
            }
        }
        // « maintenez 3600 pieds » à un avion qui est à 5200 ft : c'est une descente → « descendez 3600 pieds »
        if !s.on_ground {
            if let Some(t) = out["say"].as_str().map(String::from) {
                let fixed = maintain_to_descend(&t, s.alt_ft);
                if fixed != t {
                    log("radar", &format!("(« maintenez » sous l'altitude de l'avion ({:.0} ft) : « descendez »)", s.alt_ft));
                    out["say"] = json!(fixed);
                    if let Some(r) = out["reponse_attendue"].as_str().map(|r| r.replace("maintenons", "descendons").replace("Maintenons", "Descendons")) {
                        out["reponse_attendue"] = json!(r);
                    }
                }
            }
        }
        // petit écart (moins de 600 ft) : « vérifiez votre altitude », pas « remontez » (16 598 ft pour 17 000, 11/12 21:15:30)
        if !s.on_ground {
            if let (Some(t), Some(c)) = (out["say"].as_str().map(String::from), self.tracker.clr.altitude_ft) {
                let l = t.to_lowercase();
                if l.contains("remontez") && (s.alt_ft - c as f64).abs() < 600.0 {
                    let alt = if c >= 10000 { format!("niveau {}", c / 100) } else { format!("{c} pieds") };
                    let new = format!("{}, vérifiez votre altitude, maintenez {alt}.", self.fp.callsign_spoken);
                    log("radar", &format!("(écart de {:.0} ft : « {new} » au lieu de « remontez »)", (s.alt_ft - c as f64).abs()));
                    out["say"] = json!(new);
                }
            }
        }
        self.guard_floor(&s, out);
        if !s.on_ground || st.kind != "TWR" || self.tracker.been_airborne { return; }
        // « aligné piste 06R » (participe) : c'est un ordre, « alignez-vous »
        if let Some(t) = out["say"].as_str() {
            if let Ok(re) = regex::Regex::new(r"(?i)\baligné(?:s)?(?: vous)? piste") {
                if re.is_match(t) && !t.to_lowercase().contains("vous êtes aligné") {
                    out["say"] = json!(re.replace_all(t, "alignez-vous piste").into_owned());
                }
            }
        }
        // pas de « maintenez position, trafic » ni de nouvel « alignez-vous » sans trafic réel sur la piste :
        // la Tour aligne l'avion au point d'arrêt, puis l'autorise au décollage
        if let Some(t) = out["say"].as_str().map(String::from) {
            let l = t.to_lowercase();
            let takeoff = ["autorisé décollage", "autorisé au décollage", "autorisé à décoller"].iter().any(|k| l.contains(k));
            let hold = l.contains("maintenez position") || l.contains("maintenez au point d'arrêt");
            let lineup_again = l.contains("alignez-vous") && self.tracker.clr.lineup;
            let busy = self.traffic.as_ref().is_some_and(|tr| tr.runway_busy(60));
            // « alignez-vous et attendez » déjà donné, avion pas encore sur la piste : pas d'autorisation de décollage
            // dans la foulée (alignement puis décollage 18 s après, sans être aligné, le 10/12 19:53:23–19:53:41) ;
            // elle viendra une fois aligné (lineup_takeoff_tick)
            if takeoff && self.tracker.clr.lineup && !self.tracker.clr.takeoff && s.runway.is_none() && !busy {
                let cs = self.fp.callsign_spoken.clone();
                let new = if l.contains("collationnement") { format!("{cs}, collationnement correct.") }
                          else { format!("{cs}, alignez-vous et attendez, je vous rappelle.") };
                log("radio", &format!("(« {t} » avant que l'avion soit aligné : remplacé par « {new} »)"));
                out["say"] = json!(new);
                out["type"] = json!("info");
                out["reponse_attendue"] = Value::Null;
                out["a_collationner"] = json!([]);
                if let Some(o) = out["set"].as_object_mut() { o.remove("takeoff"); }
                return;
            }
            if !takeoff && !busy && (hold || lineup_again) && (self.holding_point_now().is_some() || s.runway.is_some()) {
                if let Some(rwy) = self.planned_runway() {
                    let cs = self.fp.callsign_spoken.clone();
                    let new = if self.tracker.clr.lineup || s.runway.is_some() {
                        let wind = self.wind_phrase();
                        out["set"]["lineup"] = json!(true);
                        out["set"]["takeoff"] = json!(true);
                        out["a_collationner"] = json!([format!("piste {rwy}"), "autorisé décollage"]);
                        out["reponse_attendue"] = json!(format!("Piste {rwy}, autorisé décollage, {cs}"));
                        format!("{cs}, piste {rwy}, {wind}, autorisé décollage.")
                    } else {
                        out["set"]["lineup"] = json!(true);
                        out["a_collationner"] = json!([format!("alignez-vous piste {rwy} et attendez")]);
                        out["reponse_attendue"] = json!(format!("Alignons-nous piste {rwy} et attendons, {cs}"));
                        format!("{cs}, alignez-vous piste {rwy} et attendez.")
                    };
                    log("radar", &format!("(« {t} » sans trafic sur la piste : remplacé par « {new} »)"));
                    out["say"] = json!(new);
                    out["type"] = json!("collationner");
                }
            }
        }
        // « alignez-vous piste 06R » sans décollage : « et attendez », sinon le pilote croit pouvoir décoller
        if let Some(t) = out["say"].as_str().map(String::from) {
            let l = t.to_lowercase();
            let takeoff = ["autorisé décollage", "autorisé au décollage", "autorisé à décoller"].iter().any(|k| l.contains(k));
            if !takeoff && !l.contains("attendez") {
                if let Ok(re) = regex::Regex::new(r"(?i)(alignez-vous piste [0-9]{2}[lrcgd]?)") {
                    if re.is_match(&t) {
                        out["say"] = json!(re.replace(&t, "$1 et attendez").into_owned());
                        if let Some(r) = out["reponse_attendue"].as_str().map(String::from) {
                            if let Ok(rr) = regex::Regex::new(r"(?i)(alignons piste [0-9]{2}[lrcgd]?)") {
                                if !r.to_lowercase().contains("attendons") { out["reponse_attendue"] = json!(rr.replace(&r, "$1 et attendons").into_owned()); }
                            }
                        }
                    }
                }
            }
        }
        let say = out["say"].as_str().unwrap_or("").to_string();
        let low = say.to_lowercase();
        let cs = self.fp.callsign_spoken.clone();
        let near = self.holding_point_now().is_some() || s.runway.is_some();
        let gives_runway = low.contains("align") || ["autorisé décollage", "autorisé au décollage", "autorisés décollage", "autorisé à décoller"]
            .iter().any(|k| low.contains(k));
        if gives_runway && !near && s.gs_kt < 40.0 {
            log("radar", &format!("(la Tour n'aligne pas un avion {} : message remplacé)", self.position_word()));
            out["say"] = json!(format!("{cs}, Tour, vous n'êtes pas au point d'arrêt : rappelez la Tour une fois au point d'arrêt."));
            out["set"]["lineup"] = Value::Null;
            out["set"]["takeoff"] = Value::Null;
            out["set"]["next_frequency"] = Value::Null;
            out["type"] = json!("info");
            out["a_collationner"] = json!([]);
            out["reponse_attendue"] = json!(format!("Rappellerons au point d'arrêt, {cs}"));
            return;
        }
        // « contactez le Départ » au sol : retiré (la Tour transfère une fois l'avion en l'air)
        let is_dep_handoff = |p: &str| { let p = p.to_lowercase(); p.contains("départ") && ["contactez", "passez", "appelez"].iter().any(|k| p.contains(k)) };
        // découpe en propositions sans casser les fréquences (« 125.825 »)
        let parts_re = regex::Regex::new(r"\s*,\s*|\.\s+|\.$").unwrap();
        if parts_re.split(&say).any(is_dep_handoff) {
            let kept: Vec<&str> = parts_re.split(&say).map(str::trim).filter(|p| !p.is_empty() && !is_dep_handoff(p)).collect();
            if kept.len() > 1 {
                out["say"] = json!(format!("{}.", kept.join(", ")));
                out["set"]["next_frequency"] = Value::Null;
                if let Some(a) = out["a_collationner"].as_array_mut() { a.retain(|e| !e.as_str().is_some_and(is_dep_handoff)); }
                if let Some(r) = out["reponse_attendue"].as_str().map(String::from) {
                    let r2: Vec<&str> = r.split(',').map(str::trim).filter(|p| !p.is_empty() && !is_dep_handoff(p)).collect();
                    out["reponse_attendue"] = json!(r2.join(", "));
                }
            }
        }
    }

    /// « V1 132, VR 151, V2 160 » (check-list, réponse au copilote) : retenu pour l'analyse du décollage.
    fn note_takeoff_speeds(&mut self, text: &str) {
        // « V 1 cent trente six V air cent quarante cinq » : chiffres en lettres et « V air » compris (19/12 20:56:53)
        let text = hundreds_in_words(&correct::spelled_numbers(text));
        let text = regex::Regex::new(r"(?i)\bv\s*(?:air|erre|r)\b").unwrap().replace_all(&text, "VR").to_string();
        let text = text.as_str();
        let get = |re: &str| regex::Regex::new(re).ok()?.captures(text)?.get(1)?.as_str().parse::<f64>().ok()
            .filter(|v| (100.0..200.0).contains(v));
        if let Some(v) = get(r"(?i)\bv\s?1\b\W*(\d{3})") { self.v1 = Some(v); }
        let Some(c) = self.coach.as_mut() else { return };
        if let Some(v) = get(r"(?i)\bv\s?r\b\W*(\d{3})") { c.vr = Some(v); }
        if let Some(v) = get(r"(?i)\b(?:v\s?2|v\s?deux|vitou|vtu|v\s?too)\b\W*(\d{3})") { c.v2 = Some(v); }
    }

    /// Plancher de sécurité en arrivée, d'après la carte : (altitude, point, contrainte annulable du prochain point).
    /// Le prochain point de la STAR ou de l'approche pas encore passé donne la contrainte (6000 ft à WAKER) ;
    /// le point suivant donne le plancher quand le contrôle annule cette contrainte (caps radar, « contrainte annulée »).
    fn arrival_floor(&mut self) -> Option<Vec<(String, i64)>> {
        if !self.tracker.been_airborne || self.tracker.clr.approach || self.tracker.clr.landing { return None; }
        // pendant le départ, les points de la SID ne sont pas un plancher d'arrivée
        if self.tracker.phase == tracker::Phase::Departure { return None; }
        let s = self.tracker.s.clone()?;
        if s.on_ground || s.dist_dest_nm.is_none_or(|d| d > 80.0) { return None; }
        let rwy = self.planned_runway()?;
        let apt = self.tracker.dest.clone()?;
        let thr = apt.runway_ends().into_iter().find(|e| e.name == rwy).map(|e| (e.thr.lat, e.thr.lon))?;
        let (lat, lon) = self.last_raw.as_ref().map(|r| (r.lat, r.lon))?;
        let me = airport::haversine_m(lat, lon, thr.0, thr.1) * airport::M_TO_NM;
        let min_of = |c: &procedures::Constraint| match (c.alt_type, c.alt_ft, c.alt2_ft) {
            (Some("au-dessous"), _, _) | (_, None, _) => None,
            (Some("entre"), Some(a), Some(b)) => Some(a.min(b)),
            (_, Some(a), _) => Some(a),
        };
        let list = self.active_constraints();
        // dernier point déjà passé : tout ce qui est avant est derrière l'avion
        let last_done = list.iter().rposition(|c| self.fix_checked.contains(&c.fix));
        let ahead: Vec<(String, i64)> = list.iter().enumerate()
            .filter(|(i, c)| last_done.is_none_or(|d| *i > d) && !self.fix_checked.contains(&c.fix))
            // un point nettement plus loin de la piste que l'avion est contourné (direct) : il ne compte plus
            .filter(|(_, c)| c.pos.is_some_and(|(la, lo)| airport::haversine_m(la, lo, thr.0, thr.1) * airport::M_TO_NM < me + 3.0))
            .filter_map(|(_, c)| min_of(c).map(|a| (c.fix.clone(), a))).collect();
        if ahead.is_empty() { return None; }
        Some(ahead)
    }

    /// Poste qui devrait avoir l'avion s'il n'est pas sur le bon : en vol, à plus de 100 NM de la destination et
    /// de 80 NM du départ, c'est le Contrôle (fréquence fictive de la destination), pas l'Approche ni le Départ.
    fn sector_hint(&self, st: &Station) -> Value {
        let Some(s) = self.tracker.s.as_ref().filter(|s| !s.on_ground) else { return Value::Null };
        let far_dest = s.dist_dest_nm.is_none_or(|d| d > 100.0);
        let far_origin = s.dist_origin_nm.is_none_or(|d| d > 80.0);
        if far_dest && far_origin && (st.kind == "APP" || st.kind == "DEP") {
            return json!({ "poste_qui_doit_avoir_l_avion": "Contrôle", "frequence": self.ctr_freq(),
                "distance_destination_nm": s.dist_dest_nm.map(|d| d.round()),
                "regle": "Tu n'es pas le bon poste à cette distance : réponds « contactez le Contrôle <frequence> » \
                    (jamais le Départ d'un autre aéroport), sans donner toi-même de montée ni de descente." });
        }
        Value::Null
    }

    /// Altitude minimale tirée du relief : sommet le plus haut dans les 25 NM (sonde X-Plane, ou TerrainRadar
    /// affiché) + 1000 ft, + 2000 ft au-dessus de 5000 ft de relief, arrondie à la centaine supérieure.
    fn relief_floor(&self) -> Option<i64> {
        let r = self.last_raw.as_ref()?;
        let mut top = (r.g("relief_ok") > 0.5).then(|| r.g("relief_max_ft"));
        if r.g("tr_visible") > 0.5 && r.g("tr_high_ft") > 0.0 { top = Some(top.unwrap_or(0.0).max(r.g("tr_high_ft"))); }
        let top = top?;
        let margin = if top > 5000.0 { 2000.0 } else { 1000.0 };
        Some((((top + margin) / 100.0).ceil() * 100.0) as i64)
    }

    fn relief_info(&self) -> Value {
        let Some(r) = self.last_raw.as_ref() else { return Value::Null };
        let Some(f) = self.relief_floor() else { return Value::Null };
        json!({ "sommet_25nm_ft": r.g("relief_max_ft").round(), "devant_15nm_ft": r.g("relief_ahead_ft").round(),
                "altitude_minimale_ft": f,
                "regle": "En guidage radar ou sans procédure publiée, ne donne jamais une altitude sous altitude_minimale_ft." })
    }

    /// Cap et altitude pour rejoindre l'axe de la piste prévue (point à 10 NM dans l'axe), d'après la position réelle.
    fn vectors_info(&mut self) -> Value {
        let Some(s) = self.tracker.s.clone().filter(|s| !s.on_ground && self.tracker.been_airborne) else { return Value::Null };
        let Some(r) = self.last_raw.clone() else { return Value::Null };
        let Some(a) = self.tracker.dest.clone() else { return Value::Null };
        let Some(rwy) = self.planned_runway() else { return Value::Null };
        let ends = a.runway_ends();
        let Some(e) = ends.iter().find(|e| e.name == rwy) else { return Value::Null };
        // point d'interception : 10 NM avant le seuil, dans l'axe
        let back = (e.brg + 180.0).to_radians();
        let (ilat, ilon) = (e.thr.lat + 10.0 * back.cos() / 60.0,
                            e.thr.lon + 10.0 * back.sin() / (60.0 * e.thr.lat.to_radians().cos().max(0.05)));
        let brg_true = airport::bearing_deg(r.lat, r.lon, ilat, ilon);
        let var = r.g("hdg_true") - r.g("hdg_mag");
        let cap = ((brg_true - var).rem_euclid(360.0) / 5.0).round() * 5.0;
        let dist = airport::haversine_m(r.lat, r.lon, ilat, ilon) * airport::M_TO_NM;
        let axe = ((e.brg - var).rem_euclid(360.0)).round();
        let intercept = ((a.elev_ft + 3000.0) / 100.0).ceil() as i64 * 100;
        let floor = self.relief_floor().unwrap_or(0).max(intercept);
        let cap = if cap == 0.0 { 360.0 } else { cap };
        json!({ "piste": rwy, "cap_vers_interception": cap as i64, "distance_interception_nm": dist.round(),
                "axe_piste_mag": axe as i64, "altitude_interception_ft": floor,
                "altitude_actuelle_ft": (s.alt_ft / 100.0).round() * 100.0,
                "regle": "Si le pilote demande des vecteurs ou se dit perdu : « prenez le cap … », une altitude jamais sous \
                    altitude_interception_ft, puis, à 8-10 NM de l'axe, un cap à 30° de l'axe pour intercepter et \
                    « autorisé approche ILS piste … »." })
    }

    /// Altitude sous l'altitude minimale du relief (pas de procédure publiée ici) : remontée, et expliquée.
    fn guard_relief(&mut self, s: &tracker::State, out: &mut Value, a: f64) {
        let Some(f) = self.relief_floor() else { return };
        if a >= f as f64 - 50.0 || s.dist_dest_nm.is_some_and(|d| d < 8.0) || s.dist_origin_nm.is_some_and(|d| d < 5.0) { return; }
        let say = out["say"].as_str().unwrap_or("").to_string();
        // altitude publiée d'un point cité (« 2600 pieds pour FEKIL », ILS 07L) près de la destination : carte
        // stricte, le relief ne la remplace pas (« remplacée par 9000 ft », 01/01 17:54:33)
        if s.dist_dest_nm.is_some_and(|d| d < 60.0) && self.published_alt_named(&say, a) { return; }
        let num = format!("{a:.0}");
        let new_say = if say.contains(&num) { say.replace(&num, &f.to_string()) }
            else { format!("{}, descendez et maintenez {f} pieds.", self.fp.callsign_spoken) };
        log("radar", &format!("(altitude {num} ft sous l'altitude minimale du relief : remplacée par {f} ft)"));
        out["say"] = json!(new_say);
        if !out["set"].is_object() { out["set"] = json!({}); }
        out["set"]["altitude_ft"] = json!(f);
        if let Some(r) = out["reponse_attendue"].as_str().map(|r| r.replace(&num, &f.to_string())) { out["reponse_attendue"] = json!(r); }
        self.atc_note = Some(format!("Relief jusqu'à {:.0} ft autour de toi : le contrôle ne te fait pas descendre sous {f} ft \
            tant qu'il n'y a pas de procédure publiée.", self.last_raw.as_ref().map_or(0.0, |r| r.g("relief_max_ft").max(r.g("tr_high_ft")))));
    }

    /// La phrase cite-t-elle un point d'une procédure de la destination (STAR, approche) publié à cette altitude ?
    fn published_alt_named(&self, say: &str, a: f64) -> bool {
        let Some(p) = self.procs_dest.as_ref() else { return false };
        let up = say.to_uppercase();
        let named = |fix: &str| up.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == fix);
        p.stars.iter().chain(p.approaches.iter()).flat_map(|x| x.constraints.iter())
            .any(|c| named(&c.fix) && [c.alt_ft, c.alt2_ft].iter().flatten().any(|x| (*x as f64 - a).abs() < 60.0))
    }

    /// Une descente sous le profil de la carte est remontée au plancher ; une contrainte annulée clairement
    /// par le contrôleur est acceptée et expliquée par l'instructeur.
    fn guard_floor(&mut self, s: &tracker::State, out: &mut Value) {
        // altitude dans la donnée structurée, ou seulement dans la phrase (« cap 100, descendez 4500 pieds »)
        let Some(a) = out["set"]["altitude_ft"].as_f64().or_else(|| out["say"].as_str().and_then(parse_altitude).map(|a| a as f64)) else { return };
        // (carte stricte : une descente vers une autre altitude que celle du prochain point est corrigée)
        if a >= s.alt_ft - 200.0 && !self.strict_charts { return; }
        let low = out["say"].as_str().unwrap_or("").to_lowercase();
        // jamais pendant le départ ni la montée initiale
        if self.tracker.phase == tracker::Phase::Departure || (s.vs_fpm > 300.0 && !low.contains("descendez")) { return; }
        // jamais sur une autorisation d'approche (« autorisé approche ILS… maintenez 3900 jusqu'à l'établissement »)
        if low.contains("approche ils") || low.contains("autorisé approche") || low.contains("autorisé pour l'approche") { return; }
        // un « maintenez / remontez » qui rappelle l'altitude déjà autorisée n'est pas une nouvelle clairance
        let reminder = self.tracker.clr.altitude_ft.is_some_and(|c| (c as f64 - a).abs() < 60.0)
            && !low.contains("descendez") && (low.contains("maintenez") || low.contains("remontez") || low.contains("négatif"));
        if reminder { return; }
        let Some(ahead) = self.arrival_floor() else {
            // pas de procédure publiée devant l'avion : le relief sert de plancher (3.6.9)
            self.guard_relief(s, out, a);
            return;
        };
        if out["set"]["altitude_ft"].is_null() {
            if !out["set"].is_object() { out["set"] = json!({}); }
            out["set"]["altitude_ft"] = json!(a);
        }
        let (fix, cons) = ahead[0].clone();
        if self.strict_charts {
            // points de l'arrivée (pas de l'approche) encore devant : pas de cap radar avant le dernier
            let rwy = self.planned_runway().unwrap_or_default();
            let star_fixes: Vec<String> = self.chosen_procedure(false, &rwy).map(|x| x.3.iter().map(|c| c.fix.clone()).collect()).unwrap_or_default();
            let star_left = ahead.iter().filter(|(f, _)| star_fixes.contains(f)).count();
            let descending = a < s.alt_ft - 200.0;
            self.guard_strict(out, a, &fix, cons, star_left, descending);
            return;
        }
        if a >= cons as f64 - 50.0 { return; }
        let low = out["say"].as_str().unwrap_or("").to_lowercase();
        let cancelled = ["annul", "vecteur", "guidage radar", "direct", "cap "].iter().any(|k| low.contains(k));
        // contrainte annulée : le plancher devient le point suivant (le profil de la carte un cran plus bas)
        let floor = if cancelled { ahead.get(1).map(|(f, x)| (f.clone(), *x)) } else { Some((fix.clone(), cons)) };
        match floor {
            Some((ffix, f)) if a < f as f64 - 50.0 => {
                let say = out["say"].as_str().unwrap_or("").to_string();
                let num = format!("{a:.0}");
                let new_say = if say.contains(&num) { say.replace(&num, &f.to_string()) }
                    else { format!("{}, descendez et maintenez {f} pieds.", self.fp.callsign_spoken) };
                log("radar", &format!("(altitude {num} ft sous le profil de la carte : remplacée par {f} ft, {ffix})"));
                out["say"] = json!(new_say);
                out["set"]["altitude_ft"] = json!(f);
                if let Some(r) = out["reponse_attendue"].as_str().map(|r| r.replace(&num, &f.to_string())) { out["reponse_attendue"] = json!(r); }
                if let Some(arr) = out["a_collationner"].as_array_mut() {
                    for e in arr.iter_mut() { if let Some(t) = e.as_str() { *e = json!(t.replace(&num, &f.to_string())); } }
                }
                self.atc_note = Some(if cancelled {
                    format!("Le contrôle annule la contrainte de {fix} ({cons} ft), mais pas plus bas que {f} ft à {ffix} : c'est le profil de la carte (relief).")
                } else {
                    format!("{fix} est à {cons} ft minimum sur la carte (relief) : le contrôle te garde à {f} ft jusqu'au point.")
                });
            }
            _ if cancelled => {
                self.atc_note = Some(format!("Le contrôle annule la contrainte de {fix} ({cons} ft) et te fait descendre à {a:.0} ft : tu suis le contrôle, c'est lui qui assure la marge avec le relief."));
            }
            _ => {}
        }
    }

    /// Volume du contrôle et du trafic : plus bas pendant une check-list en cours (on entend mieux le copilote).
    fn atc_gain(&self) -> f32 {
        let running = self.checklists.as_ref().is_some_and(|c| c.run.as_ref().is_some_and(|r| !r.paused));
        if running { self.checklist_duck } else { 1.0 }
    }

    /// Carte stricte : l'altitude donnée est celle du prochain point de l'arrivée (WAKER 6000, KILIE 5600…),
    /// sans caps radar tant qu'il reste des points avant le dernier.
    fn guard_strict(&mut self, out: &mut Value, a: f64, fix: &str, cons: i64, star_left: usize, descending: bool) {
        let say = out["say"].as_str().unwrap_or("").to_string();
        let low = say.to_lowercase();
        let vectors = regex::Regex::new(r"\b(?:cap|prenez le cap|virez)\b\s*\d{2,3}").is_ok_and(|re| re.is_match(&low));
        // corrigé : plus bas que la carte, ou une descente vers une autre altitude que celle du prochain point ;
        // jamais une altitude plus basse que la prochaine contrainte, jamais en dessous d'un point pas encore passé
        let wrong_alt = a < cons as f64 - 50.0 || (descending && (a - cons as f64).abs() > 50.0);
        if !wrong_alt && !(vectors && star_left >= 1) { return; }
        let cs = self.fp.callsign_spoken.clone();
        // « via l'arrivée » seulement si le plan de vol nomme la STAR
        let star = self.current_procedure().filter(|x| self.tracker.been_airborne && x.2).map(|x| x.0.name.clone()).unwrap_or_default();
        let via = if star.is_empty() { "descendez ".to_string() } else { format!("descendez via l'arrivée {star}, ") };
        // après le dernier point de l'arrivée, un cap radar reste permis : seule l'altitude est corrigée
        let hdg = out["set"]["heading"].as_i64().filter(|_| star_left == 0 && vectors);
        let new_say = match hdg {
            Some(h) => format!("{cs}, prenez le cap {h:03}, descendez {cons} pieds pour {fix}."),
            None => format!("{cs}, {via}{cons} pieds pour {fix}."),
        };
        log("radar", &format!("(carte stricte : « {say} » remplacé, {fix} à {cons} ft)"));
        out["say"] = json!(new_say);
        if !out["set"].is_object() { out["set"] = json!({}); }
        out["set"]["altitude_ft"] = json!(cons);
        if hdg.is_none() { if let Some(o) = out["set"].as_object_mut() { o.remove("heading"); } }
        if !star.is_empty() { out["set"]["via_star"] = json!(true); }
        out["type"] = json!("collationner");
        out["a_collationner"] = json!(match hdg { Some(h) => vec![format!("cap {h:03}"), format!("{cons} pieds")], None => vec![format!("{cons} pieds")] });
        out["reponse_attendue"] = json!(match hdg {
            Some(h) => format!("Cap {h:03}, descendons {cons} pieds pour {fix}, {cs}"),
            None => format!("{}{cons} pieds pour {fix}, {cs}", if star.is_empty() { "Descendons ".to_string() } else { format!("Descendons via l'arrivée {star}, ") }),
        });
        self.atc_note = Some(format!("Carte stricte : {fix} se passe à {cons} ft, le contrôle s'y tient."));
    }

    /// Détails affichés sous un message ATC : couleur, éléments à collationner, phrase à transmettre.
    fn atc_meta(&self, out: &Value, say: &str) -> Value {
        let kind = match out["type"].as_str().unwrap_or("") {
            k @ ("collationner" | "info" | "correction" | "correct") => k,
            _ => "info",
        };
        // seuls les éléments vraiment présents dans le message sont mis en gras
        let elements: Vec<&str> = out["a_collationner"].as_array().into_iter().flatten()
            .filter_map(|e| e.as_str()).map(str::trim)
            .filter(|e| !e.is_empty() && say.to_lowercase().contains(&e.to_lowercase())).take(8).collect();
        let txt = |k: &str| out[k].as_str().map(str::trim).filter(|t| !t.is_empty() && *t != "null").map(String::from);
        let mut m = json!({ "type": kind, "elements": elements });
        if self.prompter {
            m["reponse"] = json!(txt("reponse_attendue"));
            m["prochain"] = json!(txt("prochain_appel"));
        }
        m
    }

    fn pilot(&mut self, text: &str) -> bool {
        self.banner.replied();
        // message radio transmis par le copilote : directement à la station
        if let Some(m) = text.strip_prefix(COPILOT_RADIO) {
            // appel adressé à une position (« Sol, TN7… ») alors que COM1 est ailleurs : le copilote règle
            // d'abord la bonne fréquence (appels au Sol sur l'ancienne fréquence, 19/12 20:45:15 ; boucle
            // « Pas de station sur cette fréquence », 3.6.7)
            let named = Self::kind_called(m);
            let current = resolve_station(&self.tracker, self.strict).filter(|s| s.kind != "ATIS");
            let mut st = current.clone();
            if let Some(k) = named {
                let here = current.as_ref().is_some_and(|c| c.kind == k
                    || self.apt_for(k).is_some_and(|a| airport::kinds_for_freq(c.mhz, &a).iter().any(|x| x == k)));
                if !here {
                    if let (Some(f), Some(a)) = (self.freq_of(k), self.apt_for(k)) {
                        self.tune_com1_only(f);
                        st = Some(airport::Station { kind: k.into(), icao: a.icao.clone(), mhz: f });
                    } else if k == "CTR" {
                        let f = self.ctr_freq();
                        self.tune_com1_only(f);
                        let icao = self.tracker.dest.as_ref().map(|a| a.icao.clone()).unwrap_or_default();
                        st = Some(airport::Station { kind: "CTR".into(), icao, mhz: f });
                    }
                } else if let Some(c) = st.as_mut() { c.kind = k.into(); }
            }
            let Some(st) = st else {
                log("COPILOTE", "Pas de station sur cette fréquence, je ne peux pas transmettre.");
                return true;
            };
            log("PILOTE", &format!("(copilote) {m}"));
            // simple accusé de réception (« TN7 », « reçu, TN7 ») : rien à répondre pour le contrôleur ; c'était
            // une boucle de questions et réponses (« TN7 » 5 fois de suite, 01/01 17:53:16–17:53:52)
            if is_bare_ack(m, &self.fp.callsign_spoken) {
                self.last_pilot = Some((m.to_string(), Instant::now()));
                self.push_tail(format!("Nous (copilote) : {m}"));
                return true;
            }
            // appel fait sur cette fréquence : un transfert en attente vers elle n'est plus à proposer
            // (« Transfert vers le Sol… je l'appelle ? » 15 minutes après l'appel au Sol, 19/12 21:00:15)
            if self.held_contact.as_ref().is_some_and(|(f, _)| (f - st.mhz).abs() < 0.004) { self.held_contact = None; self.call_ask = None; }
            self.radio_queue.retain(|(_, x)| !matches!(x, RadioStep::Contact(f, _) if (f - st.mhz).abs() < 0.004));
            self.called_on = Some(st.mhz);
            self.last_pilot = Some((m.to_string(), Instant::now()));
            self.push_tail(format!("Nous (copilote) : {m}"));
            self.copilot_on_air = true;
            self.ask(&st, Some(&format!("{COPILOT_RADIO}{m}")), None);
            return true;
        }
        // bouton « Cabine » : on parle directement aux PNC (3.6.8)
        if let Some(t) = text.strip_prefix(mic::MARK_CABIN) {
            let t = self.corrector.fix(t.trim());
            self.cabin_talk(&t);
            return true;
        }
        // texte dicté au micro : on corrige les mots mal compris
        let to_instructor = text.starts_with(mic::MARK_INSTR);
        // interphone : tout va au copilote (« Copilote, … » ajouté si la phrase ne le nomme pas déjà)
        let to_copilot = text.starts_with(mic::MARK_COPILOT);
        let dictated = to_instructor || to_copilot || text.starts_with(mic::MARK);
        let fixed;
        let text = if dictated {
            let raw = text.trim_start_matches([mic::MARK, mic::MARK_INSTR, mic::MARK_COPILOT]).trim();
            fixed = {
                let f = self.corrector.fix(raw);
                if to_copilot && correct::addressee(&f).is_none() { format!("Copilote, {f}") } else { f }
            };
            if fixed != raw { log("Micro", &format!("entendu « {raw} », corrigé")); }
            // phrase pour le copilote ou la cabine dite sur l'alternat radio (« Contacte la cabine… », 6/12 17:13:02) :
            // elle part à l'interphone au lieu d'attendre « Émettre » sur la page
            let fl = fixed.to_lowercase();
            let first = fl.split(|c: char| !c.is_alphanumeric() && c != 'é').find(|w| !w.is_empty()).unwrap_or("");
            let for_crew = correct::addressee(&fixed).is_some_and(|(w, _)| w == "copilote")
                || ["contacte", "demande", "appelle", "rappelle", "préviens", "dis", "signale", "relance"].contains(&first)
                || fl.contains("cabine") || fl.contains("pnc") || fl.starts_with("et on attend") || fl.starts_with("on attend");
            if self.mic_confirm && !to_instructor && !to_copilot && for_crew {
                log("Micro", "(phrase pour l'équipage : passée à l'interphone)");
                let f = if correct::addressee(&fixed).is_none_or(|(w, _)| w != "copilote") { format!("Copilote, {fixed}") } else { fixed.clone() };
                return self.pilot(&format!("{}{f}", mic::MARK_COPILOT));
            }
            if self.mic_confirm && !to_instructor && !to_copilot {
                web::set_draft(&fixed);
                log("Micro", &format!("à vérifier : « {fixed} » — corrige si besoin puis Émettre"));
                return true;
            }
            fixed.as_str()
        } else { text };
        let text = text.trim();
        if text.is_empty() { return true; }
        if text.starts_with('/') { return self.command(text); }
        self.note_takeoff_speeds(text);
        // « On est sur le marquage » (au poste, arrêté) : calage du guide d'accostage
        {
            let low = text.to_lowercase();
            if (low.contains("marquage") || low.contains("la marque")) && (low.contains("on est") || low.contains("je suis") || low.contains("arrêt"))
                && self.gate_here().is_some() {
                log("PILOTE", text);
                self.dock_calibrate(true);
                return true;
            }
        }
        // « Je t'appellerai Marcel » : le copilote retient son prénom, quel que soit l'alternat
        if let Some(name) = correct::naming(text) {
            correct::set_copilot_name(&name);
            if let Some(p) = CFG_PATH.get() {
                if let Ok(mut c) = config::load(p) { c.crew.copilot_name = name.clone(); let _ = config::save(p, &c); }
            }
            log("INTERPHONE", &format!("Pilote : {text}"));
            if self.copilot.is_some() {
                self.copilot_say(&format!("Entendu, appelle-moi {name}. Je réponds à « {name} » comme à « copilote »."));
            } else {
                log("Équipage", &format!("prénom du copilote : {name} (copilote désactivé dans la configuration)"));
            }
            return true;
        }
        // réponse à une check-list proposée (« c'est parti », « pas tout de suite »), quel que soit l'alternat
        // réponse à « Je demande le roulage ? » (plus récente qu'une check-list proposée)
        if self.call_answer(text) { return true; }
        if self.checklist_proposal_reply(text) { return true; }
        // check-list : réponse à l'élément lu ou commande (« reprends la checklist »), quel que soit l'alternat
        if self.checklist_answer(text) { return true; }
        // radio du copilote : « on attend » / « vas-y », quel que soit l'alternat
        if self.duties.radio && self.radio_hold_command(text) { return true; }
        if correct::addressee(text).is_none() && !is_question(text) && self.checklist_command(text) {
            log("PILOTE", &format!("(check-list) {text}"));
            return true;
        }
        // alternat de bord (interphone) : copilote ou instructeur, jamais le contrôle
        if to_instructor {
            self.intercom(text);
            return true;
        }
        if let Some(q) = text.strip_prefix('?') {
            self.instructor_question(q.trim());
            return true;
        }
        // « Instructeur, … », « un structure … » (mal compris), « Copilote, … » : pas pour la radio
        if let Some((who, rest)) = correct::addressee(text) {
            if !rest.is_empty() {
                if who == "copilote" && self.copilot.is_some() {
                    self.copilot_request(&rest);
                } else if who == "copilote" {
                    self.instructor_question_as(&format!("(au copilote) {rest}"),
                        &format!("(le pilote parle à son copilote, mais le copilote est désactivé dans la configuration. Tu es l'INSTRUCTEUR : ne te fais jamais passer pour le copilote, ne réponds pas à sa place ; dis-lui en une phrase de le faire lui-même et comment) {rest}"));
                } else {
                    self.instructor_question(&rest);
                }
            }
            return true;
        }
        // phrase qui s'adresse au copilote (« tu vas trop vite », « demande-moi avant ») : pas pour le contrôle
        if self.copilot.is_some() && (addresses_copilot(text) || crew_imperative(text, &self.fp.callsign_spoken)) {
            log("Micro", &format!("« {text} » : phrase pour le copilote (pas transmise au contrôle)"));
            self.copilot_request(text);
            return true;
        }
        // alternat radio, mais une phrase de bord (« appelle le contrôle pour la montée ») : pas transmise
        if dictated && is_intercom_phrase(text) {
            log("Micro", &format!("« {text} » : phrase de bord, redirigée vers l'interphone (pas transmise au contrôle)"));
            self.intercom(text);
            return true;
        }
        // même message reçu deux fois en moins de 5 s (double clic, double Entrée) : on ignore
        if self.last_pilot.as_ref().is_some_and(|(t, at)| t == text && at.elapsed() < Duration::from_secs(5)) {
            return true;
        }
        self.last_pilot = Some((text.to_string(), Instant::now()));
        self.push_tail(format!("Nous (commandant) : {text}"));
        self.pilot_spoke_at = Some(Instant::now());
        self.pilot_tx_at = Some(Instant::now());
        // le commandant parle lui-même au contrôle : c'est lui qui gère la suite de l'échange
        self.copilot_on_air = false;
        // (seule une émission radio du commandant remet le compteur à zéro : une réponse de check-list ne le fait plus,
        // la boucle de collationnement avec la Tour du 10/12, 19:53:59–19:56:05, venait de là)
        self.auto_exchanges.clear();
        log("PILOTE", text);
        let Some(st) = resolve_station(&self.tracker, self.strict) else {
            let mut known = vec![];
            for a in self.airports() {
                for (k, v) in &a.freqs {
                    if let Some(f) = v.first() { known.push(format!("{} {k} {:.3}", a.icao, f.mhz)); }
                }
            }
            let com1 = self.tracker.s.as_ref().map_or(0.0, |s| s.com1_mhz);
            log("radio", &format!("(silence — COM1 {com1:.3} ne correspond à aucune position. Fréquences connues : {})",
                                  if known.is_empty() { "aucune".into() } else { known.join(", ") }));
            return true;
        };
        if st.kind == "ATIS" {
            log("radio", "(fréquence ATIS : écoute seule)");
            return true;
        }
        // ordre des communications : pas de repoussage, de roulage ni de départ sans clairance
        if st.kind != "DEL" {
            if let Some(step) = sequence::skipped(&self.tracker, text) {
                let freq = self.airport_for(&st).and_then(|a| a.freq_of(&[step.station()]));
                let say = format!("{}, {}, contactez d'abord le Prévol{} pour votre clairance.",
                    self.fp.callsign_spoken, station_label(&st.kind, &self.lang),
                    freq.map(|f| format!(" sur {f:.3}")).unwrap_or_default());
                log_meta(&station_label(&st.kind, &self.lang).to_uppercase(), &say,
                         Some(json!({ "type": "correction", "elements": [] })));
                self.speak_atc(&st.kind, &say);
                self.radio.messages += 1;
                self.instructor_say(&format!("Ordre radio : la clairance au Prévol{} d'abord.",
                    freq.map(|f| format!(" ({f:.3})")).unwrap_or_default()));
                return true;
            }
        }
        // l'IA sait que le texte vient de la reconnaissance vocale (erreurs possibles, pas de reproche de prononciation)
        let p = if dictated { format!("[dicté au micro] {text}") } else { text.to_string() };
        self.radio.messages += 1;
        self.ask(&st, Some(&p), None);
        true
    }

    /// Interphone de bord : « Copilote, … » au copilote, « Instructeur, … » à l'instructeur ; sans nom, les
    /// questions et demandes d'explication vont à l'instructeur, les ordres et les annonces au copilote.
    /// Interphone, règle du commandant (25/12) : tout va au copilote, questions comprises ; l'instructeur
    /// seulement quand la phrase commence par « Instructeur », quelle que soit la touche. Avant, une demande
    /// en forme de question (« Est-ce que tu peux t'occuper de la radio ? ») partait chez l'instructeur
    /// (X-Plane 12, 25/12 21:19:23 à 21:20:42).
    fn intercom(&mut self, text: &str) {
        match correct::addressee(text) {
            Some(("instructeur", r)) => { if !r.is_empty() { self.instructor_question(&r); } }
            Some((_, r)) if self.copilot.is_some() => { if !r.is_empty() { self.copilot_request(&r); } }
            Some((_, r)) if !r.is_empty() => self.instructor_question_as(&format!("(au copilote) {r}"),
                &format!("(le pilote parle à son copilote, mais le copilote est désactivé dans la configuration. Tu es l'INSTRUCTEUR : ne te fais jamais passer pour le copilote, ne réponds pas à sa place ; dis-lui en une phrase de le faire lui-même et comment) {r}")),
            Some(_) => {}
            None if self.copilot.is_some() => self.copilot_request(text),
            None => self.instructor_question(text),
        }
    }

    /// « On fait la Before start checklist ? » : « oui », « c'est parti » la lance ; « pas tout de suite »,
    /// « on attend » la reporte (elle n'est pas lancée et ne compte pas comme une réponse).
    fn checklist_proposal_reply(&mut self, text: &str) -> bool {
        // copilote mis en silence : « vas-y » lui rend la parole, ce n'est pas un « oui » à la check-list
        if self.copilot_quiet { return false; }
        let Some(raw) = self.last_raw.clone() else { return false };
        let squawk = self.tracker.clr.squawk.clone();
        // un transfert ou un appel attend une réponse : le « ok » est pour lui, pas pour la check-list
        let other_pending = self.held_contact.is_some() || self.call_ask.is_some();
        let atc_at = self.last_atc_at;
        let Some(c) = self.checklists.as_mut() else { return false };
        if c.run.as_ref().is_some_and(|r| !r.paused) { return false; }
        let Some((id, at)) = c.proposed.clone() else { return false };
        if at.elapsed() > Duration::from_secs(90) { c.proposed = None; return false; }
        // déjà faite : on ne la relit pas
        if c.done.contains(&id) { c.proposed = None; return false; }
        // un appel ou un transfert attend sa réponse : le « oui » est pour lui. Un simple message du contrôle
        // depuis la proposition ne la périme plus (« affirmatif » à la Preflight ignoré, 19/12 20:45:05)
        let _ = atc_at;
        if other_pending { return false; }
        let low = text.to_lowercase().replace('’', "'");
        let words = low.split_whitespace().count();
        let toks: Vec<&str> = low.split(|c: char| !c.is_alphanumeric() && c != 'é' && c != '\'').filter(|t| !t.is_empty()).collect();
        let no = ["pas tout de suite", "plus tard", "pas maintenant", "en attente", "on attend", "pas encore"].iter().any(|k| low.contains(k))
            || toks.iter().any(|t| matches!(*t, "non" | "négatif" | "attends" | "attend" | "attendez" | "standby"));
        let yes = ["oui", "ok", "okay", "d'accord", "c'est parti", "vas-y", "vas y", "allons-y", "on y va", "go", "affirm",
                   "affirmatif", "confirmatif", "confirmé", "positif", "roger", "ouais", "parfait", "yes", "let's go", "on la fait", "allez"].iter().any(|k| {
            let t = low.trim_end_matches(['.', '!', ',']);
            t == *k || t.starts_with(&format!("{k} ")) || t.starts_with(&format!("{k},")) || t.ends_with(&format!(" {k}"))
        });
        let name = c.lists.iter().find(|l| l.id == id).map(|l| checklist::title(&l.name)).unwrap_or_default();
        // « négatif, on la fera au point d'arrêt » : reproposée au point d'arrêt, pas 90 s après (10/12 19:48:46)
        if no && ["point d'arrêt", "point d'arret", "point d'attente", "holding"].iter().any(|k| low.contains(k)) {
            if !c.at_holding.contains(&id) { c.at_holding.push(id.clone()); }
            c.remind_later(&id);
            c.postponed = None;
            log("INTERPHONE", &format!("Copilote : {text}"));
            log("Consigne", &format!("{name} checklist au point d'arrêt"));
            self.copilot_say(&format!("Compris, je te proposerai la {name} checklist au point d'arrêt."));
            return true;
        }
        if no && words <= 25 {
            c.proposed = None;
            c.postponed = Some((id.clone(), Instant::now()));
            // « Non, rappelle l'approche… » : la liste attend, et la demande qui suit est faite (17:37:40 le 6/12)
            let more = ["appel", "rappel", "contact", "demande", "signale", "annonce", "dis-lui", "dis lui", "préviens", "règle", "affiche"]
                .iter().any(|k| low.contains(k));
            if more {
                self.copilot_say(&format!("D'accord, la {name} checklist plus tard."));
                return false;
            }
            log("INTERPHONE", &format!("Copilote : {text}"));
            self.copilot_say(&format!("D'accord, on la fera plus tard : je te la reproposerai."));
            return true;
        }
        if yes && words <= 6 && !checklist::is_checklist_word(&low) {
            let Some(i) = c.lists.iter().position(|l| l.id == id) else { return false };
            log("INTERPHONE", &format!("Copilote : {text}"));
            let outs = c.start(i, &raw, squawk.as_deref());
            self.checklist_out(outs);
            return true;
        }
        false
    }

    /// « Copilote, rentre le train » : l'IA traduit en actions de la liste fermée, le programme vérifie et exécute.
    /// « Copilote, occupe-toi des feux » : tâche confiée, gérée ensuite automatiquement.
    fn copilot_request(&mut self, text: &str) {
        if self.confirm_reply(text) { return; }
        log("INTERPHONE", &format!("Copilote : {text}"));
        // « affirmatif », « oui » juste après une question du copilote (« je passe en écoute ATIS ? ») : c'est
        // l'accord pour ce qu'il proposait (« Je n'ai pas compris : tu veux que j'appelle qui ? », 01/01 17:50:12)
        let owned;
        let text = match self.yes_to_copilot_question(text) {
            Some(q) => { owned = format!("Oui, fais-le : {q}"); owned.as_str() }
            None => text,
        };
        let low = text.to_lowercase().replace('’', "'");
        // un ordre radio clair du commandant lève l'attente (plus de « dis vas-y », 10/12 19:33:12)
        let neg = low.starts_with("non") || low.starts_with("négatif") || low.contains("n'appelle pas") || low.contains("attends");
        if !neg && ["appelle", "demande", "contacte", "rappelle", "relance", "tu peux appeler", "tu peux demander"].iter().any(|k| low.contains(k)) {
            self.radio_hold = false;
            self.copilot_quiet = false;
            self.call_refused = None;
        }
        // « passe sur l'ATIS », « mets l'ATIS » : fréquence vraiment réglée (COM2, COM1 reste sur le contrôle),
        // et jamais un ATIS inventé (11/12 19:43:40)
        if low.contains("atis") && ["passe", "mets", "met ", "règle", "regle", "affiche", "écoute", "ecoute", "radio sur", "sur l'atis", "com"]
            .iter().any(|k| low.contains(k)) && !low.contains('?') {
            let on_ground = self.tracker.s.as_ref().is_none_or(|s| s.on_ground);
            let apt = if self.tracker.been_airborne || !on_ground { self.tracker.dest.clone() } else { self.tracker.origin.clone() };
            if let Some(a) = apt { if let Some(f) = a.freq_of(&["ATIS"]) {
                let com1 = low.contains("com 1") || low.contains("com1");
                if com1 { self.tune_com1_only(f); } else { self.set_com2(f); }
                self.copilot_say(&format!("ATIS de {} sur {f:.3}, en {} : écoute-le.", a.icao, if com1 { "COM1" } else { "COM2" }));
                return;
            } }
            self.copilot_say("Je ne trouve pas de fréquence ATIS pour cet aéroport.");
            return;
        }
        // « Cabine, … » (ou « Camine », « PNC, … ») au début : ordre pour la cabine, transmis à Hina (11/12 20:27:51)
        let first_w = low.trim_start().split(|c: char| !c.is_alphanumeric()).next().unwrap_or("");
        if matches!(first_w, "cabine" | "camine" | "cabin" | "pnc" | "hôtesse" | "hotesse") || low.starts_with("équipage commercial") {
            self.copilot_say("Je transmets à la cabine.");
            self.pnc_say("Bien reçu, commandant, c'est fait.");
            return;
        }
        let words = low.split_whitespace().count();
        let toks: Vec<String> = low.split(|c: char| !c.is_alphanumeric() && c != 'é' && c != '-').filter(|t| !t.is_empty()).map(String::from).collect();
        // « appelle sans me demander » / « demande-moi avant d'appeler »
        if autonomous_calls(&low) {
            self.ask_calls = false;
            self.copilot_say("Compris : je fais les appels sans te demander. Dis « demande-moi avant » pour revenir.");
            return;
        }
        if asks_for_accord(&low) {
            self.ask_calls = true;
            self.copilot_say("Compris : je te demande ton accord avant chaque appel au contrôle. Je collationne seul.");
            return;
        }
        // « tais-toi », « silence », « stop » : il se tait et n'appelle plus de lui-même jusqu'à « vas-y »
        if ["tais-toi", "tais toi", "taisez-vous", "silence", "chut", "ferme-la", "la ferme"].iter().any(|k| low.contains(k))
            || (words <= 3 && toks.iter().any(|t| t == "stop") && !checklist::is_checklist_word(&low)) {
            self.copilot_say("Je me tais. Dis « vas-y » quand tu veux que je reprenne.");
            self.copilot_quiet = true;
            self.radio_hold = true;
            self.radio_queue.retain(|(_, s)| !matches!(s, RadioStep::Say(_)));
            return;
        }
        if self.copilot_quiet && ["vas-y", "vas y", "reprends", "tu peux parler", "parle", "reprend"].iter().any(|k| low.contains(k)) {
            self.copilot_quiet = false;
            self.radio_hold = false;
            self.copilot_say("Je reprends.");
            return;
        }
        // « négatif », « non » : le collationnement ou l'appel prévu est annulé (la suite dira ce qu'il veut)
        if matches!(toks.first().map(String::as_str), Some("négatif" | "non" | "negatif")) {
            let had = self.radio_queue.iter().any(|(_, s)| matches!(s, RadioStep::Say(_)));
            self.radio_queue.retain(|(_, s)| !matches!(s, RadioStep::Say(_)));
            self.pending_confirm = None;
            if had { log("COPILOTE", "(collationnement prévu annulé)"); }
        }
        // « préviens la cabine », « contacte la cabine » : annonce au PNC, qui répond
        // (« PNC », « hôtesse », le prénom de Hina… : c'est l'interphone cabine, jamais la radio — 17:41:37 le 6/12)
        let cabin_word = ["cabine", "pnc", "p.n.c", "hôtesse", "hotesse", "steward", "équipage commercial"].iter().any(|k| low.contains(k))
            || [&self.cabin_name, &self.cabin_name2].iter().any(|n| !n.is_empty() && low.contains(&n.to_lowercase()));
        if cabin_word && ["préviens", "prévenir", "contact", "appel", "annonce", "dis à", "dis-leur", "informe", "signale",
                          "rendre compte", "rendez compte", "rends compte", "demande", "information"].iter().any(|k| low.contains(k)) {
            self.copilot_say("J'appelle la cabine.");
            let on_ground = self.tracker.s.as_ref().is_none_or(|s| s.on_ground);
            self.pnc_say(match (self.tracker.been_airborne, on_ground) {
                (true, true) => "Bien reçu, commandant : on prépare le débarquement.",
                (true, false) => "Bien reçu, commandant : cabine parée pour l'atterrissage.",
                _ => "Bien reçu, commandant : cabine parée pour le décollage.",
            });
            return;
        }
        if self.checklist_command(text) { return; }
        let Some(raw) = self.last_raw.clone() else {
            self.copilot_say("Je n'ai pas encore les données de l'avion : X-Plane est-il connecté ?");
            return;
        };
        let station = resolve_station(&self.tracker, true).map(|s| station_label(&s.kind, &self.lang).to_string());
        let orders = self.active_orders();
        let prenom = Some(correct::copilot_name()).filter(|n| !n.is_empty());
        let extra = json!({ "indicatif": self.fp.callsign_spoken, "phase": format!("{:?}", self.tracker.phase),
            "station_ecoutee": station, "taches_confiees": self.duties.names(), "piste": self.current_rwy(),
            "autorisations_recues": serde_json::to_value(&self.tracker.clr).unwrap_or_default(),
            "etape_radio": sequence::next(&self.tracker).label(),
            "frequences": self.frequencies_for_copilot(), "meteo": self.meteo_info(),
            "position_reelle": self.position_word(),
            "en_clair": {
                "decollage_autorise": self.tracker.clr.takeoff, "alignement_autorise": self.tracker.clr.lineup,
                "approche_autorisee": self.tracker.clr.approach, "atterrissage_autorise": self.tracker.clr.landing,
                "altitude_autorisee_ft": self.tracker.clr.altitude_ft,
                "dernier_message_atc": self.last_atc.as_ref().map(|(k, t)| format!("{} : {t}", station_label(k, &self.lang))),
                "il_y_a_s": self.last_atc_at.map(|t| t.elapsed().as_secs()),
                "station_qui_a_l_avion": self.station_in_charge().map(|k| station_label(&k, &self.lang).to_string()),
                "clairance_ifr_recue": self.ifr_clearance,
                "ton_prenom": prenom,
                "ton_dernier_appel_radio": self.last_tx.as_ref().map(|(m, t)| format!("« {m} », il y a {} s", t.elapsed().as_secs()))
                    .unwrap_or_else(|| "aucun".into()),
                "sol": self.tracker.s.as_ref().filter(|s| s.on_ground).map(|s| json!({
                    "vitesse_kt": s.gs_kt.round(), "phase": format!("{:?}", self.tracker.phase),
                    "au_point_d_arret": self.holding_point_now().is_some(), "sur_la_piste": s.runway.is_some(),
                })),
                "vitesses_notees": { "v1": self.v1, "vr": self.coach.as_ref().and_then(|c| c.vr), "v2": self.coach.as_ref().and_then(|c| c.v2) },
                // la réponse du contrôle est déjà arrivée : ne jamais dire « j'attends leur réponse » après elle
                "derniere_reponse_du_controle": self.last_atc.as_ref().map(|(k, m)| format!("{} : « {m} »{}", station_label(k, &self.lang),
                    self.last_atc_at.map(|t| format!(", il y a {} s", t.elapsed().as_secs())).unwrap_or_default())),
                "transfert_en_attente": self.held_contact.as_ref().map(|(f, _)| format!("{f:.3}"))
                    .or_else(|| self.call_ask.as_ref().filter(|a| a.0.starts_with("contact")).map(|a| a.0.replace("contact ", ""))),
                "remise_de_gaz_recente": self.ga_at.is_some_and(|t| t.elapsed() < Duration::from_secs(600)),
            },
            "consignes_du_commandant": orders.iter().map(|(a, _)| a.clone()).collect::<Vec<_>>(),
            "liste_en_cours": self.checklists.as_ref().and_then(|c| c.current_item()),
        });
        web::set_thinking(true);
        let res = self.copilot.as_mut().map(|c| c.understand(text, &raw, extra));
        web::set_thinking(false);
        match res {
            Some(Ok(u)) => {
                // l'instructeur ne répond que s'il est nommé (règle du 25/12) ; si le copilote n'a rien dit,
                // il répond lui-même plutôt que de passer la main
                if u.to_instructor && u.say.is_empty() && u.actions.is_empty() && u.radio.is_none() {
                    self.copilot_say("Je ne sais pas, commandant : demande à l'instructeur en commençant par « Instructeur ».");
                    return;
                }
                // consigne du commandant : retenue, et respectée par la partie automatique
                if u.clear_orders { self.captain_orders.clear(); }
                // le commandant relit une clairance (« Descendons 6000 pieds pour WAKER ») : ce n'est pas une consigne
                let mut u = u;
                let first = low.trim_start().split(|c: char| !c.is_alphanumeric() && c != 'é').next().unwrap_or("");
                if matches!(first, "descendons" | "montons" | "maintenons" | "roulons" | "alignons" | "contactons" | "rappellerons") {
                    u.order = None;
                }
                // altitude affichée plus basse que l'autorisation : il ne l'affiche pas, il rappelle la clairance
                let cleared = self.tracker.clr.altitude_ft;
                let airborne = self.tracker.s.as_ref().is_some_and(|s| !s.on_ground);
                let mut below = None;
                u.actions.retain(|(a, v, _)| {
                    if a.id == "altitude_pa" && airborne {
                        if let (Some(c), Some(x)) = (cleared, v) {
                            if *x < c as f64 - 100.0 { below = Some((c, *x)); return false; }
                        }
                    }
                    true
                });
                if let Some((c, x)) = below {
                    u.order = None;
                    u.say = format!("Attention, l'autorisation est {c} pieds : je n'affiche pas {x:.0}. Je demande la descente au contrôle ?");
                    self.call_ask = None;
                }
                if let Some((resume, ask)) = u.order.clone() {
                    self.captain_orders.retain(|(r, _, _)| *r != resume);
                    self.captain_orders.push((resume.clone(), ask, Instant::now()));
                    log("Consigne", &resume);
                }
                for (d, on) in &u.duties {
                    self.duties.set(d, *on);
                    if d == "radio" && *on { self.copilot_said.clear(); self.copilot_call = None; }
                }
                // phrase trop courte et sans rapport avec la radio : on ne l'appelle pas au hasard
                let radio_words = ["appel", "demande", "contact", "radio", "tour", "sol", "départ", "approche", "prévol",
                    "clairance", "roulage", "décoll", "align", "atterr", "fréquence", "collation", "transmet", "dis-lui", "dis lui"];
                if u.radio.is_some() && words <= 4 && !radio_words.iter().any(|k| low.contains(k)) {
                    u.radio = None;
                    u.say = "Je n'ai pas compris : tu veux que j'appelle qui, et pour demander quoi ?".into();
                }
                // il annonce qu'il appelle (« je demande », « je contacte le Départ », « je passe sur l'Approche »)
                // sans l'avoir prévu : il le fait vraiment (jamais une promesse en l'air)
                let promise = regex::Regex::new(r"(?i)\b(je (re)?demande\b|je relance|je (le |la |l')?contacte|je (l'|le |la )?appelle|j'appelle|je passe sur|je lui demande|je prends la radio)").unwrap();
                if u.radio.is_none() && promise.is_match(&u.say) && !is_pilot_question(text) {
                    // seulement pour l'appel de l'étape en cours (transfert en attente, ou station de l'étape citée)
                    let step = sequence::next(&self.tracker);
                    let st = the_station(step.station(), &self.lang).to_lowercase();
                    let st_word = st.split_whitespace().last().unwrap_or("").to_string();
                    let pending = self.call_ask.is_some() || self.held_contact.is_some();
                    if pending || (!st_word.is_empty() && u.say.to_lowercase().contains(&st_word)) {
                        u.radio = Some(copilot::RadioReq::Next);
                    }
                }
                // appel impossible maintenant : pas d'annonce « j'appelle » suivie d'un refus
                if matches!(u.radio, Some(copilot::RadioReq::Next)) && self.step_not_possible(sequence::next(&self.tracker)).is_some() {
                    u.say.clear();
                }
                // une question du commandant (« qui demande le repoussage ? ») n'est pas un ordre d'appeler :
                // il répond et propose l'appel
                if self.ask_calls && matches!(u.radio, Some(copilot::RadioReq::Next)) && is_pilot_question(text) {
                    u.radio = None;
                    let step = sequence::next(&self.tracker);
                    let who = capitalize_first(&the_station(step.station(), &self.lang));
                    u.say = format!("{who} : tu veux que je le demande maintenant ?");
                    self.call_ask = Some(("next".into(), u.say.clone(), Instant::now()));
                }
                let mut refused = vec![];
                // il vient de prendre les feux (ou il les gère déjà) : c'est sa gestion automatique qui les règle,
                // pas une action ponctuelle qui la contredirait
                let lights_duty = self.duties.lights;
                for (a, v, n) in u.actions.into_iter().filter(|(a, _, _)| !(lights_duty && a.id.starts_with("feux_"))) {
                    match copilot::execute(&self.xp, &raw, a, v, n, &self.custom_cmds) {
                        Ok(p) => self.pending.push(p),
                        Err(e) => refused.push(e),
                    }
                }
                let silent = u.say.is_empty() && u.radio.is_none() && self.pending.is_empty();
                let msg = if refused.is_empty() { u.say } else { format!("Négatif, {}.", refused.join(" ; ")) };
                // il répond toujours au commandant, même d'un mot
                let msg = if msg.is_empty() && silent && u.order.is_none() { "Compris.".to_string() }
                          else if msg.is_empty() { u.order.as_ref().map(|(r, _)| format!("Compris : {r}.")).unwrap_or_default() }
                          else { msg };
                // demande à une autre station que celle qu'il a citée : une seule phrase, la bonne
                let mut redirect_said = false;
                let msg = match &u.radio {
                    Some(copilot::RadioReq::Request { station, .. }) => match self.request_target(station) {
                        Ok((_, Some(note))) => { redirect_said = true; note }
                        _ => msg,
                    },
                    _ => msg,
                };
                // réponse entière (une limite trop courte coupait ses phrases : « avant le déc… ») ; garde-fou large
                if !msg.is_empty() { self.copilot_say(&coach::brief(&msg, 400)); }
                // « demande le repoussage », « appelle la Tour », « suivant » : l'appel de l'étape EN COURS,
                // dans l'ordre (jamais une étape sautée), avec la bonne fréquence
                if let Some(p) = u.pushback.as_deref() { self.pushback(p == "start"); }
                match u.radio {
                    Some(copilot::RadioReq::Next) => {
                        let step = sequence::next(&self.tracker);
                        // même refus il y a moins d'une minute : on ne le répète pas
                        if self.step_not_possible(step).is_none() { self.copilot_call = None; }
                        self.copilot_call_step(step);
                    }
                    Some(copilot::RadioReq::Request { station, message }) => self.copilot_custom_call(&station, &message, !redirect_said),
                    None => {}
                }
            }
            Some(Err(e)) => log("Erreur IA", &e),
            None => {}
        }
    }

    /// Tâche « radio » : le copilote collationne, change de fréquence et appelle la station suivante.
    fn copilot_answer(&mut self, out: &Value) {
        // tâche radio confiée, ou réponse à un appel que le copilote vient de faire lui-même (il collationne et
        // suit le transfert : « contactez le Départ » après son appel à la Tour)
        // garde-fou contre une boucle avec le contrôleur : au plus 4 collationnements en 90 s. Un simple compteur
        // remis à zéro seulement quand le commandant parlait à la radio bloquait tout le reste du vol : transferts
        // jamais suivis (Contrôle 21:23:20, Tour 22:20:22, 19/12)
        while self.auto_exchanges.front().is_some_and(|t| t.elapsed() > Duration::from_secs(90)) { self.auto_exchanges.pop_front(); }
        if !(self.duties.radio || self.copilot_on_air) || self.auto_exchanges.len() >= 4 { return; }
        // le commandant vient de parler lui-même au contrôleur : c'est lui qui gère cet échange
        if self.pilot_spoke_at.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) { return; }
        let txt = |k: &str| out[k].as_str().map(str::trim).filter(|t| !t.is_empty() && *t != "null").map(String::from);
        let kind = out["type"].as_str().unwrap_or("info");
        let say_low = out["say"].as_str().unwrap_or("").to_lowercase();
        // ordre incohérent (remonter de plusieurs milliers de pieds en approche) : on ne le collationne pas ;
        // sauf après une remise de gaz (dix minutes) ou si l'ordre parle de remise de gaz : la montée est normale
        let after_ga = self.ga_at.is_some_and(|t| t.elapsed() < Duration::from_secs(600));
        if self.tracker.phase == tracker::Phase::Approach && say_low.contains("montez") && !after_ga && !say_low.contains("remise de gaz") {
            let now_alt = self.tracker.s.as_ref().map_or(0.0, |s| s.alt_ft);
            if let Some(a) = out["set"]["altitude_ft"].as_f64().filter(|a| *a > now_alt + 1500.0) {
                self.radio_queue.retain(|(_, s)| !matches!(s, RadioStep::Say(_)));
                self.copilot_say(&format!("Le contrôle nous demande de remonter à {a:.0} pieds alors qu'on est en approche à \
                    {:.0} : je ne collationne pas. Dis-moi ce que tu veux, ou demande-lui confirmation.", (now_alt / 100.0).round() * 100.0));
                return;
            }
        }
        let next_freq = out["set"]["next_frequency"].as_f64().filter(|f| (118.0..137.0).contains(f)).or_else(|| {
            // « contactez le Sol », « appelez la Tour »... sans fréquence notée : celle de l'aéroport
            if !["contactez", "appelez", "rappelez", "passez avec"].iter().any(|k| say_low.contains(k)) { return None; }
            let kind = [("prévol", "DEL"), ("sol", "GND"), ("tour", "TWR"), ("départ", "DEP"), ("approche", "APP")]
                .iter().find(|(w, _)| say_low.split(|c: char| !c.is_alphanumeric() && c != 'é').any(|t| t == *w))?.1;
            let apt = self.apt_for(kind);
            let f = apt.as_ref()?.freq_of(&[kind])?;
            let com1 = self.tracker.s.as_ref().map_or(0.0, |s| s.com1_mhz);
            ((f - com1).abs() > 0.004).then_some(f)
        });
        // transfert déjà donné par le contrôleur : le radar ne le redemande pas (Tour 2 fois le 6/12, 17:38:55 et 17:39:16)
        if let Some(f) = next_freq {
            let apt = if self.tracker.been_airborne { self.tracker.dest.as_ref() } else { self.tracker.origin.as_ref() };
            let keys: Vec<&str> = [("TWR", "handoff_twr"), ("APP", "handoff_app"), ("DEP", "handoff_dep"), ("GND", "handoff_gnd")]
                .into_iter().filter(|(kind, _)| apt.and_then(|a| a.freq_of(&[kind])).is_some_and(|g| (g - f).abs() < 0.004))
                .map(|(_, k)| k).collect();
            for k in keys { self.tracker.mark_fired(k); }
        }
        let due = Instant::now() + Duration::from_millis(1200);
        // seulement la réponse au DERNIER message du contrôleur : ce qui attendait encore est périmé,
        // sauf un changement de fréquence déjà demandé (« correct » après le collationnement ne l'annule pas)
        if next_freq.is_some() { self.radio_queue.clear(); }
        else { self.radio_queue.retain(|(_, s)| matches!(s, RadioStep::Freq(..) | RadioStep::Contact(..))); }
        // autorisation de décollage ou d'atterrissage glissée dans un « correct » : elle se collationne quand même
        // (« alignez-vous et attendez », « maintenez position » : instructions de piste, toujours collationnées)
        let clr_words = ["autorisé décollage", "autorisé au décollage", "autorisé à décoller", "autorisé atterrissage",
                         "autorisé à atterrir", "autorisé à l'atterrissage", "alignez-vous", "maintenez position",
                         "maintenez au point d'arrêt"];
        let forced = txt("reponse_attendue").is_none().then(|| {
            let say = out["say"].as_str().unwrap_or("");
            let low = say.to_lowercase();
            clr_words.iter().filter_map(|k| low.find(k)).min().map(|i| {
                let part = we_form(say[i..].trim().trim_end_matches(['.', ' ']));
                format!("{}, {}", capitalize_first(&part), self.fp.callsign_spoken)
            })
        }).flatten();
        // instructions chiffrées du message (altitude, cap) : toujours collationnées, même si l'IA les a oubliées
        let instr = readback_elements(out["say"].as_str().unwrap_or(""));
        let forced = forced.or_else(|| (!instr.is_empty() && txt("reponse_attendue").is_none()).then(|| self.fp.callsign_spoken.clone()));
        let kind = if forced.is_some() || (!instr.is_empty() && kind == "info") { "collationner" } else { kind };
        if matches!(kind, "collationner" | "correction" | "info") {
            if let Some(mut r) = txt("reponse_attendue").or(forced) {
                // « TN7 » seul pour « montez et maintenez 10000 pieds » : on ajoute ce qui manque
                let low0 = r.to_lowercase();
                let lacking: Vec<String> = instr.iter().filter(|(num, _)| !low0.contains(num.as_str())).map(|(_, p)| p.clone()).collect();
                if !lacking.is_empty() {
                    let cs = &self.fp.callsign_spoken;
                    let body = r.trim_end_matches(['.', ' ']).trim_end_matches(cs.as_str()).trim_end_matches([',', ' ']).to_string();
                    r = if body.is_empty() { format!("{}, {cs}", capitalize_first(&lacking.join(", "))) }
                        else { format!("{body}, {}, {cs}", lacking.join(", ")) };
                }
                // collationnement complet : on ajoute les éléments oubliés (altimètre, transpondeur...)
                let low = r.to_lowercase();
                let missing: Vec<String> = out["a_collationner"].as_array().into_iter().flatten()
                    .filter_map(|e| e.as_str()).filter(|e| !readback_has(&low, e)).map(String::from).collect();
                if !missing.is_empty() {
                    let cs = &self.fp.callsign_spoken;
                    let body = r.trim_end_matches(['.', ' ']).trim_end_matches(cs.as_str()).trim_end_matches([',', ' ']).to_string();
                    r = format!("{body}, {}, {cs}", missing.join(", "));
                }
                r = clean_readback(&r, out["say"].as_str().unwrap_or(""), &self.fp.callsign_spoken);
                // transfert : « Contactons le Départ 125.200, TN7 », jamais un premier appel sur l'ancienne fréquence
                // (« Départ, TN7, en montée » émis sur la Tour, 10/12 19:58:23)
                if let Some(f) = next_freq {
                    let who = airport::station_for_freq(f, &[self.tracker.origin.as_ref(), self.tracker.dest.as_ref()])
                        .map(|st| the_station(&st.kind, &self.lang))
                        .or_else(|| ((f - self.ctr_freq()).abs() < 0.004).then(|| the_station("CTR", &self.lang)))
                        .unwrap_or_else(|| "la fréquence".into());
                    let rl = r.to_lowercase();
                    let looks_call = ["prévol,", "sol,", "tour,", "départ,", "approche,", "contrôle,"].iter().any(|k| rl.starts_with(k));
                    if looks_call || !rl.contains(&format!("{f:.3}").replace('.', ".")) && !rl.contains("contact") {
                        r = format!("Contactons {who} {f:.3}, {}", self.fp.callsign_spoken);
                    }
                }
                r = nous_readback(&r, &self.fp.callsign_spoken);
                // « annoncez votre information ATIS » : on donne la lettre écoutée (le contrôleur la redemandait
                // sans fin, 01/01 17:43:17 et 17:49:11)
                if say_low.contains("information atis") || say_low.contains("annoncez votre information") {
                    if let Some(l) = self.known_atis_letter().filter(|l| !r.to_lowercase().contains(&l.to_lowercase())) {
                        let cs = &self.fp.callsign_spoken;
                        let body = r.trim_end_matches(['.', ' ']).trim_end_matches(cs.as_str()).trim_end_matches([',', ' ']).to_string();
                        r = if body.is_empty() { format!("Information {l}, {cs}") } else { format!("{body}, information {l}, {cs}") };
                    }
                }
                // le contrôleur répète ce qui vient d'être collationné (mot pour mot, ou seule la distance change :
                // « à 181 milles… », « à 178 milles… », 01/01 17:53) : on ne recollationne pas
                let norm = say_low.split_whitespace().map(|w| if w.chars().any(|c| c.is_ascii_digit()) && instr.is_empty() { "#" } else { w })
                    .collect::<Vec<_>>().join(" ");
                if self.last_readback.as_ref().is_some_and(|(n, t)| *n == norm && t.elapsed() < Duration::from_secs(120)) {
                    log("radio", "(le contrôle répète un message déjà collationné : pas de nouveau collationnement)");
                    return;
                }
                self.last_readback = Some((norm, Instant::now()));
                self.auto_exchanges.push_back(Instant::now());
                // le contrôle change l'altitude ou le cap alors que le commandant a donné une consigne : on lui demande
                let changes = out["set"]["altitude_ft"].as_f64().is_some() || say_low.contains("cap ")
                    || say_low.contains("descendez") || say_low.contains("montez");
                let orders = self.active_orders();
                let cur = resolve_station(&self.tracker, true).map(|s| s.kind);
                let negotiated = self.negotiated_at.take().is_some_and(|t| t.elapsed() < Duration::from_secs(120));
                // la consigne attendait justement cette clairance (« garder 10000 jusqu'à la clairance de descente »),
                // ou c'est la réponse à une demande que le commandant vient de faire faire : rien à négocier
                let fulfilled = orders.iter().any(|(a, _)| {
                    let a = a.to_lowercase();
                    a.contains("jusqu") && ((a.contains("descente") && say_low.contains("descendez"))
                        || (a.contains("approche") && say_low.contains("approche")) || (a.contains("montée") && say_low.contains("montez")))
                }) || self.captain_request_at.is_some_and(|t| t.elapsed() < Duration::from_secs(90));
                if fulfilled { self.captain_orders.clear(); }
                if changes && !orders.is_empty() && !negotiated && !fulfilled {
                    let (resume, ask) = orders.last().cloned().unwrap();
                    let who = cur.clone().map(|k| capitalize_first(&the_station(&k, &self.lang))).unwrap_or_else(|| "Le contrôle".into());
                    self.copilot_say(&format!("{who} demande : « {} ». Tu avais dit : {resume}. Je collationne, ou je négocie ?",
                        out["say"].as_str().unwrap_or("").trim()));
                    self.pending_confirm = Some((r, cur.unwrap_or_default(), if ask.is_empty() { format!("demandons {resume}") } else { ask },
                                                 Instant::now()));
                } else {
                    self.radio_queue.push_back((due, RadioStep::Say(r)));
                }
            }
        }
        if let Some(f) = next_freq {
            // le contrôle demande une nouvelle fréquence : la fréquence choisie par le pilote ne bloque plus
            self.pilot_tuned_at = None;
            let prev_deferred = self.deferred_contact.take();
            let kind = airport::station_for_freq(f, &[self.tracker.origin.as_ref(), self.tracker.dest.as_ref()]).map(|s| s.kind);
            match kind.as_deref().and_then(|k| self.contact_not_ready(k)) {
                // trop tôt (« rappelez la Tour au point d'arrêt », « contactez le Départ » au sol) : plus tard
                Some(when) => {
                    let k = kind.unwrap_or_default();
                    let again = prev_deferred.as_ref().is_some_and(|(x, g)| *x == k && (g - f).abs() < 0.004)
                        || (k == "TWR" && self.copilot_said.contains("noted_twr"));
                    if k == "TWR" { self.copilot_said.insert("noted_twr"); }
                    // la Tour au point d'arrêt : c'est l'appel normal de l'étape, fait automatiquement le moment venu
                    if k != "TWR" { self.deferred_contact = Some((k.clone(), f)); }
                    let label = station_label(&k, &self.lang);
                    if !again { self.copilot_say(&format!("Noté : {} sur {f:.3}, j'appellerai {when}.",
                        if k == "TWR" { "la Tour".to_string() } else { format!("le {label}").replace("le Approche", "l'Approche") })); }
                }
                None => self.radio_queue.push_back((due, RadioStep::Contact(f, txt("prochain_appel")))),
            }
        }
    }

    /// Une station qu'on ne peut pas encore appeler vu la position réelle : quand l'appeler (sinon None).
    fn contact_not_ready(&self, kind: &str) -> Option<&'static str> {
        let s = self.tracker.s.as_ref()?;
        let near_runway = self.holding_point_now().is_some() || s.runway.is_some();
        match kind {
            "TWR" if s.on_ground && !self.tracker.been_airborne && !near_runway => Some("une fois au point d'arrêt"),
            "DEP" | "APP" if s.on_ground => Some("après le décollage"),
            "DEP" if s.agl_ft < 400.0 => Some("en montée, passé 500 pieds"),
            "GND" if !s.on_ground => Some("après l'atterrissage"),
            _ => None,
        }
    }

    /// Premier appel sur une nouvelle fréquence, d'après la position réelle : l'appel de l'étape en cours si elle
    /// concerne cette station (« Départ, TN7, passant 1500 pieds pour 10000 pieds »), sinon le texte prévu.
    fn first_call(&mut self, f: f64, fallback: Option<String>) -> String {
        let kind = airport::station_for_freq(f, &[self.tracker.origin.as_ref(), self.tracker.dest.as_ref()]).map(|s| s.kind)
            .or_else(|| ((f - self.ctr_freq()).abs() < 0.004).then(|| "CTR".to_string()));
        let step = sequence::next(&self.tracker);
        if kind.as_deref() == Some(step.station()) && self.step_not_possible(step).is_none() {
            if let Some((m, _)) = self.step_call(step) { return m; }
        }
        let alt = self.tracker.s.as_ref().filter(|s| !s.on_ground).map(|s| format!(", {:.0} pieds", (s.alt_ft / 100.0).round() * 100.0));
        fallback.unwrap_or_else(|| {
            let label = kind.as_deref().map(|k| station_label(k, &self.lang).to_string()).unwrap_or_default();
            format!("{label}, {}{}", self.fp.callsign_spoken, alt.unwrap_or_else(|| ", bonjour".into())).trim_start_matches([',', ' ']).to_string()
        })
    }

    /// Appel radio prévu pour une étape (phraséologie standard), et la fréquence à régler.
    fn step_call(&mut self, step: sequence::Step) -> Option<(String, Option<f64>)> {
        let cs = self.fp.callsign_spoken.clone();
        let apt = self.apt_for(step.station());
        let freq = apt.as_ref().and_then(|a| a.freq_of(&[step.station()]));
        let label = station_label(step.station(), &self.lang);
        // lettre annoncée seulement si l'ATIS de cet aéroport a été écouté (« information November » sans ATIS, 19/12 20:44:37)
        let heard = apt.as_ref().is_some_and(|a| self.atis_heard.contains(&a.icao));
        let info = apt.as_ref().filter(|_| heard).map(|a| self.atis_info(a)).and_then(|v| v["lettre"].as_str().map(String::from))
            .map(|l| format!(", information {l}")).unwrap_or_default();
        let rwy = self.planned_runway().unwrap_or_else(|| "?".into());
        let alt = self.tracker.s.as_ref().map(|s| (s.alt_ft / 100.0).round() * 100.0).unwrap_or(0.0);
        let msg = match step {
            sequence::Step::Clearance => format!("{label}, {cs}, au parking{info}, demande clairance IFR pour {}", self.fp.destination),
            sequence::Step::Pushback => format!("{label}, {cs}, au parking, demande repoussage et mise en route"),
            sequence::Step::Taxi => format!("{label}, {cs}, prêt à rouler"),
            sequence::Step::Takeoff if self.tracker.clr.lineup => format!("{label}, {cs}, aligné piste {rwy}, prêt au décollage"),
            sequence::Step::Takeoff => format!("{label}, {cs}, au point d'arrêt piste {rwy}, prêt au départ"),
            // déjà à l'altitude autorisée : « 10000 pieds », pas « passant 10000 pour 10000 »
            sequence::Step::Departure => match self.tracker.clr.altitude_ft {
                Some(a) if (a as f64 - alt).abs() < 300.0 => format!("{label}, {cs}, {a} pieds"),
                Some(a) => format!("{label}, {cs}, passant {:.0} pieds pour {a} pieds", (alt / 100.0).round() * 100.0),
                None => format!("{label}, {cs}, passant {:.0} pieds", (alt / 100.0).round() * 100.0),
            },
            sequence::Step::Approach => format!("{label}, {cs}, {alt:.0} pieds{info}"),
            // « établi » seulement LOC capté ; sinon « en approche », avec la distance
            sequence::Step::Landing => {
                let loc = self.last_raw.as_ref().is_some_and(|r| r.g("appr_status") > 1.5);
                let d = self.tracker.s.as_ref().and_then(|s| s.dist_dest_nm).map(|d| format!(", {d:.0} nautiques")).unwrap_or_default();
                if loc { format!("{label}, {cs}, établi ILS piste {rwy}") } else { format!("{label}, {cs}, en approche piste {rwy}{d}") }
            }
            sequence::Step::TaxiIn => format!("{label}, {cs}, piste dégagée, demande roulage vers le parking"),
            sequence::Step::Done => return None,
        };
        Some((msg, freq))
    }

    /// « On attend », « tu ne demandes rien », « attends » : le copilote suspend ses appels ;
    /// « vas-y », « tu peux appeler », « reprends la radio » : il reprend.
    fn radio_hold_command(&mut self, text: &str) -> bool {
        let low = text.to_lowercase();
        if low.contains("checklist") || low.contains("check-list") { return false; }
        let hold = ["on attend", "tu attends", "attends", "ne demande rien", "demandes rien", "pas encore", "stop radio",
                    "tu demandes pas", "ne demande pas", "tu ne demandes pas", "demande pas le", "pas pour le moment", "pas maintenant"]
            .iter().any(|k| low.contains(k));
        let go = ["vas-y", "vas y", "tu peux appeler", "reprends la radio", "continue la radio", "on y va"].iter().any(|k| low.contains(k));
        if hold && !go {
            self.radio_hold = true;
            log("INTERPHONE", &format!("Copilote : {text}"));
            self.copilot_say("Compris, j'attends. Je réponds au contrôle mais je ne demande rien ; dis « vas-y » pour reprendre.");
            return true;
        }
        if go && (self.radio_hold || self.pilot_tuned_at.is_some() || self.copilot_quiet) {
            self.radio_hold = false;
            self.copilot_quiet = false;
            self.pilot_tuned_at = None;
            self.copilot_call = None;
            log("INTERPHONE", &format!("Copilote : {text}"));
            self.copilot_say("Je reprends la radio.");
            return true;
        }
        false
    }

    /// Où est l'avion, en un mot, pour le contrôleur (il ne doit rien autoriser qui ne corresponde pas).
    fn position_word(&self) -> &'static str {
        let Some(s) = self.tracker.s.as_ref() else { return "inconnue" };
        if !s.on_ground { return "en vol"; }
        if s.runway.is_some() { return "sur la piste"; }
        if self.holding_point_now().is_some() { return "au point d'arrêt"; }
        if s.gs_kt > 2.0 { return "en roulage"; }
        if self.tracker.been_airborne { "au sol après l'atterrissage" } else { "au parking ou à l'arrêt sur un taxiway" }
    }

    /// Un appel radio impossible vu la position de l'avion : la raison, dite par le copilote.
    fn step_not_possible(&self, step: sequence::Step) -> Option<String> {
        let s = self.tracker.s.as_ref()?;
        let near_runway = self.holding_point_now().is_some() || s.runway.is_some();
        match step {
            sequence::Step::Clearance | sequence::Step::Pushback | sequence::Step::Taxi if !s.on_ground =>
                Some("On est en vol : pas d'appel au sol.".into()),
            sequence::Step::Clearance | sequence::Step::Pushback | sequence::Step::Taxi if s.runway.is_some() || s.gs_kt > 30.0 =>
                Some("Pas maintenant : on est sur la piste.".into()),
            sequence::Step::Takeoff if !s.on_ground => None,
            sequence::Step::Takeoff if !near_runway =>
                Some("Pas encore : on n'est pas au point d'arrêt. J'appellerai la Tour une fois arrêté au point d'arrêt.".into()),
            sequence::Step::Departure | sequence::Step::Approach if s.on_ground =>
                Some("On est encore au sol : le Départ, ce sera après le décollage.".into()),
            sequence::Step::Landing if s.on_ground => Some("On est au sol : pas d'appel pour l'atterrissage.".into()),
            sequence::Step::TaxiIn if !s.on_ground => Some("On est encore en vol : le Sol, ce sera après l'atterrissage.".into()),
            _ => None,
        }
    }

    /// Météo de l'aéroport en cours (départ au sol, destination en vol) : ce que dit l'ATIS.
    /// Pour le copilote (« écoute l'ATIS ») et l'instructeur (« confirme le QNH »).
    fn meteo_info(&mut self) -> Value {
        let apt = if self.tracker.been_airborne { self.tracker.dest.clone() } else { self.tracker.origin.clone() };
        let Some(a) = apt else { return Value::Null };
        let metar = self.metars.get(&a.icao);
        let wind = metar.as_deref().and_then(|m| regex::Regex::new(r"\b(\d{3}|VRB)(\d{2,3})(?:G(\d{2,3}))?KT\b").ok()?
            .captures(m).map(|c| format!("{}° {} kt{}", &c[1], &c[2], c.get(3).map(|g| format!(", rafales {}", g.as_str())).unwrap_or_default())));
        let xp_qnh = self.last_raw.as_ref().map(|r| r.g("qnh_inhg")).filter(|q| *q > 25.0)
            .map(|q| format!("{:.2} inHg ({:.0} hPa)", q, q * 33.8639));
        let letter = self.atis_info(&a)["lettre"].clone();
        json!({ "aeroport": a.icao, "atis_lettre": letter, "qnh": metar.as_deref().and_then(briefing::parse_qnh),
                "qnh_x_plane": xp_qnh, "vent": wind, "piste_en_service": self.active_runway_for(&a), "metar": metar })
    }

    /// Fréquences de l'aéroport en cours (pour que le copilote ne confonde pas la Tour et l'Approche).
    fn frequencies_for_copilot(&self) -> Value {
        let mut m = serde_json::Map::new();
        for (k, name) in [("DEL", "Prévol"), ("GND", "Sol"), ("TWR", "Tour"), ("DEP", "Départ"), ("APP", "Approche"), ("ATIS", "ATIS")] {
            if let Some(f) = self.apt_for(k).and_then(|a| a.freq_of(&[k])) { m.insert(name.into(), json!(format!("{f:.3}"))); }
        }
        Value::Object(m)
    }

    /// Station qui recevra une demande du commandant : celle qu'il a nommée, sauf transfert en cours (la nouvelle
    /// station) ou station qui ne peut pas répondre (celle qui a l'avion). Avec, dans ce cas, la phrase qui le dit.
    fn request_target(&self, station: &str) -> Result<(String, Option<String>), String> {
        let apt = if self.tracker.been_airborne { self.tracker.dest.clone() } else { self.tracker.origin.clone() };
        let current = resolve_station(&self.tracker, true).filter(|s| s.kind != "ATIS");
        let mut kind = match station {
            "DEL" | "GND" | "TWR" | "DEP" | "APP" => station.to_string(),
            _ => match current.as_ref() { Some(s) => s.kind.clone(), None => {
                return Err("Je ne suis sur aucune fréquence de contrôle : dis-moi qui appeler.".into());
            } },
        };
        let mut note = None;
        // un transfert est en cours (« contactez l'Approche 124.05 ») : la demande va à la nouvelle station, pas à
        // celle qui vient de nous transférer
        let com1_now = self.tracker.s.as_ref().map_or(0.0, |s| s.com1_mhz);
        if let (Some(nf), Some(a)) = (self.tracker.clr.next_frequency, apt.as_ref()) {
            let next_kind = ["DEL", "GND", "TWR", "DEP", "APP"].iter()
                .find(|k| a.freq_of(&[**k]).is_some_and(|f| (f - nf).abs() < 0.004)).map(|k| k.to_string());
            let on_current = current.as_ref().is_some_and(|c| c.kind == kind) || station.is_empty();
            // transfert vraiment en attente (question posée ou appel retenu), pas une vieille fréquence notée
            let pending = self.held_contact.is_some() || self.call_ask.as_ref().is_some_and(|a| a.0.starts_with("contact"));
            // en vol, un transfert au Sol ne vaut rien (touch-and-go, remise de gaz)
            let airborne = self.tracker.s.as_ref().is_some_and(|s| !s.on_ground);
            if let Some(nk) = next_kind.filter(|nk| *nk != kind && (nf - com1_now).abs() > 0.004 && on_current && pending
                && !(airborne && *nk == "GND")) {
                note = Some(format!("On vient d'être transférés : je passe sur {} et je lui demande.", the_station(&nk, &self.lang)));
                kind = nk;
            }
        }
        // la station demandée ne peut pas répondre (la Tour en montée, la Tour au parking) : celle qui a l'avion
        let wrong = self.contact_not_ready(&kind).is_some()
            || (kind == "TWR" && self.tracker.s.as_ref().is_some_and(|s| !s.on_ground) && self.station_in_charge().as_deref() != Some("TWR"));
        if wrong {
            if let Some(k) = self.station_in_charge().filter(|k| *k != kind && apt.as_ref().is_some_and(|a| a.freq_of(&[k.as_str()]).is_some())) {
                let asked = if station.is_empty() { kind.clone() } else { station.to_string() };
                note = Some(if asked == k { format!("Je demande à {}.", the_station(&k, &self.lang)) }
                            else { format!("Ce n'est pas {} qu'il faut appeler maintenant : c'est {}, je lui demande.",
                                           the_station(&asked, &self.lang), the_station(&k, &self.lang)) });
                kind = k;
            }
        }
        Ok((kind, note))
    }

    /// Demande particulière transmise par le copilote (« demande montée 6000 pour WAKER ») à la bonne station.
    /// `announce` : dire soi-même le changement de station (sinon la réponse du copilote l'a déjà dit).
    fn copilot_custom_call(&mut self, station: &str, message: &str, announce: bool) {
        // une demande pour la cabine préparée par l'IA ne part jamais à la radio
        let ml = message.to_lowercase();
        if ["information cabine", "info cabine", "pnc", "chef de cabine", "hôtesse"].iter().any(|k| ml.contains(k)) {
            self.copilot_say("C'est pour la cabine : je passe par l'interphone.");
            let airborne = self.tracker.s.as_ref().is_some_and(|s| !s.on_ground);
            self.pnc_say(if airborne { "Bien reçu, commandant : cabine parée pour l'atterrissage." }
                         else { "Bien reçu, commandant : cabine parée." });
            return;
        }
        self.captain_request_at = Some(Instant::now());
        // appel demandé par le commandant : les questions d'étape en attente ne valent plus
        if self.call_ask.as_ref().is_some_and(|a| !a.0.starts_with("contact")) { self.call_ask = None; }
        self.call_ok = None;
        let apt = if self.tracker.been_airborne { self.tracker.dest.clone() } else { self.tracker.origin.clone() };
        let (kind, note) = match self.request_target(station) {
            Ok(x) => x,
            Err(e) => { self.copilot_say(&e); return; }
        };
        let apt = self.apt_for(&kind).or(apt);
        if let (Some(n), true) = (note, announce) {
            // il vient déjà de le dire : pas deux fois
            let just_said = self.last_copilot.borrow().as_ref().is_some_and(|(m, t)| t.elapsed() < Duration::from_secs(6) && *m == n);
            if !just_said { self.copilot_say(&n); }
        }
        // décollage déjà autorisé : on ne le redemande pas
        let low = message.to_lowercase();
        if self.tracker.clr.takeoff && !self.tracker.been_airborne && (low.contains("décoll") || low.contains("align")) {
            let rwy = self.tracker.clr.runway.clone().unwrap_or_default();
            self.copilot_say(&format!("On est déjà autorisés à s'aligner et décoller piste {rwy} : pas besoin de redemander."));
            return;
        }
        // « établi » seulement LOC capté : sinon il le dit au commandant et rappelle dès la capture
        let loc = self.last_raw.as_ref().is_some_and(|r| r.g("appr_status") > 1.5);
        let airborne = self.tracker.s.as_ref().is_some_and(|s| !s.on_ground);
        if airborne && !loc && low.contains("établi") && !low.contains("pas établi") && !low.contains("non établi") {
            self.copilot_say("Pas encore établi : le LOC n'est pas capté. J'appelle dès qu'il l'est.");
            self.established_call = Some((station.to_string(), message.to_string(), Instant::now()));
            return;
        }
        // « au point d'arrêt » seulement une fois arrivé (annoncé 9 s après un nouveau chemin via Q4, QB7…, 11/12 20:34:14)
        let on_ground = self.tracker.s.as_ref().is_some_and(|s| s.on_ground);
        let on_rwy = self.tracker.s.as_ref().is_some_and(|s| s.runway.is_some());
        if on_ground && !self.tracker.been_airborne && low.contains("point d'arrêt") && self.holding_point_now().is_none() && !on_rwy
            && self.taxi_follow.as_ref().is_some_and(|f| !f.inbound) {
            self.copilot_say("On n'est pas encore au point d'arrêt : j'appelle la Tour en y arrivant.");
            self.holding_call = Some((station.to_string(), message.to_string(), Instant::now()));
            return;
        }
        let label = station_label(&kind, &self.lang);
        // le message préparé peut déjà commencer par la station et l'indicatif : on ne les répète pas
        let mut msg = format!("{label}, {}, {}", self.fp.callsign_spoken, strip_call_header(message, label, &self.fp.callsign_spoken));
        let freq = apt.as_ref().and_then(|a| a.freq_of(&[kind.as_str()]));
        let com1 = self.tracker.s.as_ref().map_or(0.0, |s| s.com1_mhz);
        // simple prise de contact après un transfert (« demandons contact ») : le premier appel réglementaire
        // (« Départ, TN7, passant 2300 pieds pour 10000 pieds »)
        let just_contact = ["demandons contact", "demande contact", "premier contact", "contact radio", "prise de contact"]
            .iter().any(|k| low.contains(k)) || low.trim().trim_end_matches('.') == "contact";
        if let (true, Some(f)) = (just_contact, freq) { msg = self.first_call(f, Some(msg)); }
        self.radio_queue.clear();
        // l'appel se fait sur la station du transfert : ce transfert est fait, plus de question en attente
        if let Some(f) = freq { self.transfer_done(f); }
        let now = Instant::now();
        match freq {
            Some(f) if (f - com1).abs() > 0.004 => self.radio_queue.push_back((now, RadioStep::Freq(f, Some(msg)))),
            _ => self.radio_queue.push_back((now, RadioStep::Say(msg))),
        }
    }

    /// Un appel part sur la fréquence `f` : un transfert en attente vers elle est fait (plus de question, plus de
    /// premier appel à refaire).
    fn transfer_done(&mut self, f: f64) {
        self.called_on = Some(f);
        if self.held_contact.as_ref().is_some_and(|(h, _)| (h - f).abs() < 0.004) { self.held_contact = None; }
        if self.call_ask.as_ref().is_some_and(|a| a.0 == format!("contact {f:.3}")) { self.call_ask = None; }
        self.radio_queue.retain(|(_, st)| !matches!(st, RadioStep::Contact(c, _) if (c - f).abs() < 0.004));
    }

    /// Le copilote lance l'appel de l'étape en cours (après avoir réglé la bonne fréquence).
    fn copilot_call_step(&mut self, step: sequence::Step) {
        // l'appel se fait (accord donné, ou demandé par le commandant lui-même) : plus de question en attente
        self.call_ask = None;
        // l'appel doit correspondre à la position réelle de l'avion
        if let Some(why) = self.step_not_possible(step) {
            if self.copilot_call.is_none_or(|(s, t, _)| s != step || t.elapsed() > Duration::from_secs(60)) {
                self.copilot_call = Some((step, Instant::now(), 0));
                self.copilot_say(&why);
            }
            return;
        }
        if self.radio_hold {
            self.copilot_say("La radio est en attente : dis « vas-y » quand tu veux que j'appelle.");
            return;
        }
        let tries = match self.copilot_call {
            Some((s, t, _)) if s == step && t.elapsed() < Duration::from_secs(25) => return,
            Some((s, _, n)) if s == step => n,
            _ => 0,
        };
        if tries >= 2 {
            // déjà appelé deux fois sans obtenir l'autorisation : on ne boucle pas, le commandant décide
            if self.copilot_call.is_some_and(|(_, _, n)| n == 2) {
                self.copilot_call = Some((step, Instant::now(), 3));
                self.copilot_say("Je n'obtiens pas de réponse claire, je te laisse la radio pour cet appel.");
            }
            return;
        }
        let Some((msg, freq)) = self.step_call(step) else { return };
        self.copilot_call = Some((step, Instant::now(), tries + 1));
        self.radio_queue.clear();
        let now = Instant::now();
        let com1 = self.tracker.s.as_ref().map_or(0.0, |s| s.com1_mhz);
        match freq {
            Some(f) if (f - com1).abs() > 0.004 => self.radio_queue.push_back((now, RadioStep::Freq(f, Some(msg)))),
            _ => self.radio_queue.push_back((now, RadioStep::Say(msg))),
        }
    }

    /// Transpondeur de la clairance : le copilote l'affiche tout de suite, qu'il ait la radio ou non.
    fn squawk_tick(&mut self) {
        if self.copilot.is_none() { return; }
        let (Some(sq), Some(s)) = (self.tracker.clr.squawk.clone(), self.tracker.s.as_ref()) else { return };
        if s.xpdr == sq || self.squawk_set.as_deref() == Some(sq.as_str()) { return; }
        let Ok(v) = sq.trim().parse::<f32>() else { return };
        self.xp.set_dataref("sim/cockpit/radios/transponder_code", v);
        self.squawk_set = Some(sq.clone());
        self.copilot_say(&format!("Transpondeur {sq} affiché."));
    }

    /// Tâche radio confiée : le copilote appelle lui-même, dans l'ordre, et règle le transpondeur.
    fn copilot_radio_tick(&mut self) {
        // sans la tâche radio, le copilote termine quand même un transfert qu'il a lui-même lancé
        // (« Je passe dessus et je l'appelle ? » → « affirmatif » : l'appel partait jamais, 11/12 20:39:03)
        let duty = self.duties.radio;
        if !duty && self.held_contact.is_none() && self.deferred_contact.is_none() { return; }
        let Some(s) = self.tracker.s.clone() else { return };
        // le pilote change lui-même de fréquence (bouton de la page ou cockpit) : on le note
        if (s.com1_mhz - self.last_com1).abs() > 0.004 {
            if self.last_com1 > 0.0 && self.copilot_tuned_at.is_none_or(|t| t.elapsed() > Duration::from_secs(6)) {
                self.pilot_tuned_at = Some(Instant::now());
            }
            self.last_com1 = s.com1_mhz;
        }
        if self.radio_hold || !self.radio_queue.is_empty() || web::is_thinking() { return; }
        // le copilote attend la décision du commandant (collationner ou négocier) : rien d'autre à la radio
        if self.pending_confirm.as_ref().is_some_and(|p| p.3.elapsed() < Duration::from_secs(120)) { return; }
        // le pilote écoute une autre fréquence (l'ATIS…) : on le laisse finir
        // (sauf s'il vient d'afficher la fréquence du transfert en attente : c'est son accord, on appelle)
        let tuned_to_held = self.held_contact.as_ref().is_some_and(|(f, _)| (f - s.com1_mhz).abs() < 0.004);
        if self.pilot_tuned_at.is_some_and(|t| t.elapsed() < Duration::from_secs(90)) && !tuned_to_held { return; }
        if tuned_to_held {
            if let Some((f, call)) = self.held_contact.take() {
                self.call_ask = None;
                self.radio_queue.push_back((Instant::now(), RadioStep::Contact(f, call)));
                return;
            }
        }
        // transfert en attente d'accord : refait dès que le commandant a dit oui (ou reproposé plus tard)
        if let Some((f, call)) = self.held_contact.take() {
            let key = format!("contact {f:.3}");
            // au parking, moteurs coupés ou frein serré : le transfert n'a plus lieu d'être
            let parked = self.tracker.been_airborne && s.on_ground && s.gs_kt < 1.0
                && self.last_raw.as_ref().is_some_and(|r| r.g("park_brake") > 0.5);
            if parked {
                if self.call_ask.as_ref().is_some_and(|a| a.0 == key) { self.call_ask = None; }
                log("radio", &format!("(transfert {f:.3} abandonné : avion au parking)"));
                return;
            }
            // sans réponse en vol : la question est reposée (15 s en approche, 20 s sinon)
            let again = if s.on_ground { if self.tracker.been_airborne { 30 } else { 120 } }
                        else if self.tracker.phase == tracker::Phase::Approach { 15 } else { 20 };
            let unanswered = self.call_ask.as_ref().is_some_and(|a| a.0 == key && a.2.elapsed() >= Duration::from_secs(again));
            if self.call_ok.as_ref().is_some_and(|(k, _)| *k == key) || self.call_ask.as_ref().is_none_or(|a| a.0 != key) || unanswered {
                self.radio_queue.push_back((Instant::now(), RadioStep::Contact(f, call)));
            } else { self.held_contact = Some((f, call)); }
            return;
        }
        // changement de fréquence reporté (« contactez le Départ » reçu au sol) : maintenant, si c'est possible
        if let Some((k, f)) = self.deferred_contact.clone() {
            if self.contact_not_ready(&k).is_none() {
                self.deferred_contact = None;
                self.radio_queue.push_back((Instant::now(), RadioStep::Contact(f, None)));
                return;
            }
        }
        if !duty { return; }
        // le commandant parle lui-même au contrôleur : le copilote n'appelle pas à sa place
        if self.pilot_spoke_at.is_some_and(|t| t.elapsed() < Duration::from_secs(45)) { return; }
        let step = sequence::next(&self.tracker);
        // depuis quand en est-on à cette étape ?
        if self.step_since.is_none_or(|(st, _)| st != step) {
            // nouvelle étape : une question ou un accord de l'étape précédente ne vaut plus
            if self.call_ask.as_ref().is_some_and(|a| !a.0.starts_with("contact")) { self.call_ask = None; }
            if self.call_ok.as_ref().is_some_and(|a| !a.0.starts_with("contact")) { self.call_ok = None; }
            self.call_refused = None;
            self.step_since = Some((step, Instant::now()));
            self.push_moved = false;
            self.push_origin = None;
            self.stopped_since = None;
        }
        let since = self.step_since.map(|(_, t)| t).unwrap_or_else(Instant::now);
        match step {
            // clairance : tout de suite
            sequence::Step::Clearance if s.on_ground => {
                if self.call_allowed("clearance", "J'appelle le Prévol pour la clairance ?") { self.copilot_call_step(step); }
            }
            // repoussage : quelques secondes après la clairance (transpondeur affiché)
            sequence::Step::Pushback if s.on_ground && since.elapsed() > Duration::from_secs(8) => {
                if self.call_allowed("pushback", "Je demande le repoussage et la mise en route au Sol ?") {
                    if !self.ask_calls && self.copilot_said.insert("info_push") { self.copilot_say("Je demande le repoussage et la mise en route."); }
                    self.copilot_call_step(step);
                }
            }
            // roulage : une fois le repoussage terminé (l'avion a reculé puis s'est arrêté), ou sans repoussage après 2 minutes
            sequence::Step::Taxi if s.on_ground => {
                // reculé pour de vrai : plus de 15 m depuis la position du début de l'étape (pas un simple frémissement
                // de la vitesse au parking : « Repoussage terminé » sans repoussage le 6/12, 17:07:56)
                let pos = self.last_raw.as_ref().map(|r| (r.g("lat"), r.g("lon")));
                if self.push_origin.is_none() { self.push_origin = pos; }
                let moved = match (self.push_origin, pos) {
                    (Some((a, b)), Some((c, d))) => airport::haversine_m(a, b, c, d) > 15.0,
                    _ => false,
                };
                if s.gs_kt > 1.0 { if moved { self.push_moved = true; } self.stopped_since = None; }
                else if self.push_moved || moved { self.push_moved = true; self.stopped_since.get_or_insert_with(Instant::now); }
                let pushed = self.stopped_since.is_some_and(|t| t.elapsed() > Duration::from_secs(5));
                // repoussage approuvé : on attend qu'il soit fait (le pilote peut dire « demande le roulage » avant)
                if pushed || (!self.tracker.clr.pushback && since.elapsed() > Duration::from_secs(120)) {
                    let q = if pushed { "Repoussage terminé. Je demande le roulage ?" } else { "Je demande le roulage au Sol ?" };
                    if self.call_allowed("taxi", q) {
                        if !self.ask_calls && self.copilot_said.insert("info_taxi") {
                            self.copilot_say(if pushed { "Repoussage terminé, je demande le roulage." } else { "Je demande le roulage." });
                        }
                        self.copilot_call_step(step);
                    }
                }
            }
            // au point d'arrêt, arrêté : la Tour (une fois « alignez-vous » reçu, on attend le décollage :
            // on ne rappelle la Tour qu'après une minute aligné sans nouvelles)
            sequence::Step::Takeoff if s.on_ground && s.gs_kt < 2.0 && !self.tracker.clr.lineup
                && self.holding_point_now().is_some() && !self.tower_said_hold() => {
                if self.call_allowed("ready", "On est au point d'arrêt. J'annonce prêt au départ à la Tour ?") { self.copilot_call_step(step); }
            }
            sequence::Step::Takeoff if s.on_ground && self.tracker.clr.lineup && s.runway.is_some() => {
                if s.gs_kt > 2.0 { self.stopped_since = None; } else {
                    let t = *self.stopped_since.get_or_insert_with(Instant::now);
                    if t.elapsed() > Duration::from_secs(60)
                        && self.call_allowed("lined_up", "Toujours alignés sans nouvelles de la Tour. Je la rappelle ?") { self.copilot_call_step(step); }
                }
            }
            // piste dégagée après l'atterrissage, si personne ne nous a transférés au Sol
            sequence::Step::TaxiIn if s.on_ground && s.runway.is_none() && s.gs_kt < 30.0 => {
                // déjà au poste (ou garé, frein de parc serré) : plus rien à demander au Sol
                let parked = s.gs_kt < 0.5 && self.last_raw.as_ref().is_some_and(|r| r.g("park_brake") > 0.5);
                if parked || self.gate_here().is_some() || self.dock_said.contains("stop") {
                    if self.call_ask.as_ref().is_some_and(|a| a.0 == "taxi_in") { self.call_ask = None; }
                    return;
                }
                let since = *self.vacated_since.get_or_insert_with(Instant::now);
                if since.elapsed() > Duration::from_secs(8)
                    && self.call_allowed("taxi_in", "Piste dégagée. J'appelle le Sol pour le roulage ?") { self.copilot_call_step(step); }
            }
            _ => {}
        }
    }

    /// Le copilote peut-il faire cet appel ? Avec le mode « accord », il pose d'abord la question au commandant
    /// et n'appelle qu'après « oui » / « vas-y » ; « non » / « attends » reporte (question reposée 1 min plus tard),
    /// sans réponse il ne fait rien (question reposée au bout de 2 min).
    fn call_allowed(&mut self, key: &str, question: &str) -> bool {
        if !self.ask_calls { return true; }
        // radio confiée au copilote : en vol, un transfert se fait aussitôt, sans question (comme un vrai PM)
        let in_flight = self.tracker.s.as_ref().is_some_and(|s| !s.on_ground);
        if self.duties.radio && in_flight && key.starts_with("contact") { return true; }
        if self.call_ok.as_ref().is_some_and(|(k, t)| k == key && t.elapsed() < Duration::from_secs(30)) {
            self.call_ok = None;
            return true;
        }
        let airborne = self.tracker.s.as_ref().is_some_and(|s| !s.on_ground);
        // après un « négatif » : un transfert en vol est reproposé au bout d'une minute ; le reste (clairance,
        // repoussage, roulage…) seulement au bout de 5 minutes (question chaque minute le 10/12, 19:25–19:28)
        let refused_for = if airborne && key.starts_with("contact") { 60 } else { 300 };
        if self.call_refused.as_ref().is_some_and(|(k, t)| k == key && t.elapsed() < Duration::from_secs(refused_for)) { return false; }
        // au sol, pendant une check-list, on ne l'interrompt pas avec une question (en vol, un transfert ne peut pas attendre)
        // (sauf le passage au Sol après l'atterrissage : on roule, il faut l'autorisation de roulage)
        let to_ground_after_landing = key.starts_with("contact") && self.tracker.been_airborne;
        if !airborne && !to_ground_after_landing && self.checklists.as_ref().is_some_and(|c| c.run.as_ref().is_some_and(|r| !r.paused)) { return false; }
        // en vol, un transfert : question reposée après 20 s (15 s en approche)
        let approach = self.tracker.phase == tracker::Phase::Approach;
        let again = Duration::from_secs(if airborne && key.starts_with("contact") { if approach { 15 } else { 20 } }
                                        else if to_ground_after_landing { 30 } else { 120 });
        let same = self.call_ask.as_ref().is_some_and(|(k, _, _)| k == key);
        // simulation en pause, ou le commandant a dit « arrête de répéter » : on attend sans rien dire
        if same && (self.last_raw.as_ref().is_some_and(|r| r.paused > 0.5) || self.call_muted.as_deref() == Some(key)) { return false; }
        // au plus 2 relances rapprochées, puis un rappel toutes les 2 minutes, 5 fois au total, puis plus rien
        let again = if same && self.call_repeats >= 2 { Duration::from_secs(120) } else { again };
        if same && self.call_repeats >= 5 { return false; }
        let mut repeat = false;
        if let Some((k, _, t)) = &self.call_ask {
            // la même question, ou une autre, attend encore sa réponse
            if t.elapsed() < again { return false; }
            repeat = k == key;
        }
        self.call_repeats = if repeat { self.call_repeats + 1 } else { 0 };
        if !repeat { self.call_muted = None; }
        // sans réponse en approche : le copilote insiste clairement (on ne reste pas sur l'Approche en finale)
        let said = if repeat && airborne && key.starts_with("contact") {
            let d = self.tracker.s.as_ref().and_then(|s| s.dist_dest_nm).filter(|_| approach);
            match d {
                Some(d) => format!("Commandant, on est à {d:.0} nautiques et toujours pas sur la nouvelle fréquence. {question}"),
                None => format!("Commandant, toujours pas changé de fréquence. {question}"),
            }
        } else { question.to_string() };
        self.call_ask = Some((key.to_string(), question.to_string(), Instant::now()));
        self.copilot_say(&said);
        false
    }

    /// Réponse du commandant à « Je demande le roulage ? ».
    fn call_answer(&mut self, text: &str) -> bool {
        // « vas-y » plus tard, après un « non » : l'appel refusé est fait
        let pending = self.call_ask.clone().or_else(|| self.call_refused.clone()
            .filter(|(_, t)| t.elapsed() < Duration::from_secs(600)).map(|(k, t)| (k, String::new(), t)));
        let Some((key, _, at)) = pending else { return false };
        if at.elapsed() > Duration::from_secs(300) && self.call_ask.is_some() { self.call_ask = None; return false; }
        // transfert déjà fait (COM1 déjà sur la fréquence et la station appelée) : la question ne vaut plus
        if let Some(f) = key.strip_prefix("contact ").and_then(|f| f.parse::<f64>().ok()) {
            let on_it = self.tracker.s.as_ref().is_some_and(|s| (s.com1_mhz - f).abs() < 0.004);
            if on_it && self.called_on.is_some_and(|c| (c - f).abs() < 0.004) {
                self.call_ask = None;
                self.call_refused = None;
                return false;
            }
        }
        let asked = self.call_ask.is_some();
        // une check-list proposée après la question : la réponse est pour elle
        if self.checklists.as_ref().and_then(|c| c.proposed.as_ref()).is_some_and(|(_, t)| *t > at) { return false; }
        let body = correct::addressee(text).filter(|(w, _)| *w == "copilote").map(|(_, r)| r).unwrap_or_else(|| text.to_string());
        let low = body.to_lowercase().replace('’', "'");
        let low = low.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
        // « arrête de répéter », « j'ai entendu » : plus de relance, la question reste en attente
        if asked && (low.contains("répét") || low.contains("repet") || low.contains("j'ai entendu") || low.contains("je sais")) && !low.starts_with("oui") {
            log("INTERPHONE", &format!("Copilote : {body}"));
            self.call_muted = Some(key);
            self.copilot_say("D'accord, je ne répète plus. Dis-moi quand je passe dessus.");
            return true;
        }
        let first = low.split(|c: char| !c.is_alphanumeric() && c != '-').next().unwrap_or("");
        // une longue phrase ne compte que si elle commence par oui / ok / affirmatif (« oui j'ai entendu, j'étais… »)
        let starts_yes = ["oui", "ok", "okay", "affirmatif", "ouais", "vas-y"].contains(&first);
        if low.split_whitespace().count() > 6 && !starts_yes { return false; }
        let yes = ["oui", "ok", "okay", "affirmatif", "d'accord", "go", "vas-y", "appelle", "ouais", "volontiers", "allez"].contains(&first)
            || ["vas-y", "vas y", "tu peux", "c'est bon", "fais-le", "fais le", "d'accord"].iter().any(|k| low.contains(k));
        let no = ["non", "négatif", "attends", "stop", "pas"].contains(&first)
            || ["pas encore", "pas maintenant", "pas tout de suite", "on attend", "attends"].iter().any(|k| low.contains(k));
        if !(yes || no) || (!asked && no) { return false; }
        log("INTERPHONE", &format!("Copilote : {body}"));
        self.call_ask = None;
        self.call_repeats = 0;
        self.call_muted = None;
        if no {
            self.call_refused = Some((key, Instant::now()));
            self.copilot_say("D'accord, j'attends. Dis-moi quand.");
        } else {
            if key == "next" {
                // « tu veux que je le demande ? » après une question du commandant : l'appel de l'étape en cours
                self.copilot_say("J'appelle.");
                let step = sequence::next(&self.tracker);
                self.copilot_call = None;
                self.copilot_call_step(step);
                return true;
            }
            self.call_ok = Some((key, Instant::now()));
            self.call_refused = None;
            self.radio_hold = false;
            self.copilot_quiet = false;
            self.pilot_spoke_at = None;
            self.pilot_tuned_at = None;
            self.copilot_say("J'appelle.");
        }
        true
    }

    /// La Tour vient de dire « maintenez position » (ou « attendez ») : on attend qu'elle rappelle.
    fn tower_said_hold(&self) -> bool {
        self.last_atc.as_ref().is_some_and(|(k, t)| {
            let t = t.to_lowercase();
            k == "TWR" && (t.contains("maintenez position") || t.contains("maintenez au point") || t.contains("attendez"))
        }) && self.last_atc_at.is_some_and(|t| t.elapsed() < Duration::from_secs(240))
    }

    /// Position de contrôle qui a l'avion en charge, d'après sa position réelle.
    fn station_in_charge(&self) -> Option<String> {
        let s = self.tracker.s.as_ref()?;
        Some(if s.on_ground {
            if self.holding_point_now().is_some() || s.runway.is_some() { "TWR" } else { "GND" }
        } else if self.tracker.clr.landing || self.tracker.has_fired("handoff_twr")
            || (self.tracker.phase == tracker::Phase::Approach && s.agl_ft < 2500.0) {
            "TWR"
        } else if self.tracker.phase == tracker::Phase::Departure { "DEP" } else { "APP" }.to_string())
    }

    /// Rappels de l'instructeur quand le pilote oublie un appel (une fois chacun, une phrase).
    fn sequence_hints(&mut self) {
        if self.duties.radio || self.coach.is_none() { return; }
        let Some(s) = self.tracker.s.clone() else { return };
        let com1 = s.com1_mhz;
        let station = resolve_station(&self.tracker, true).map(|st| st.kind);
        let step = sequence::next(&self.tracker);
        let apt = if self.tracker.been_airborne { self.tracker.dest.clone() } else { self.tracker.origin.clone() };
        let freq = |k: &str| apt.as_ref().and_then(|a| a.freq_of(&[k])).map(|f| format!(" ({f:.3})")).unwrap_or_default();
        // pas de clairance, et la radio réglée sur le Sol ou la Tour
        if step == sequence::Step::Clearance && s.on_ground && matches!(station.as_deref(), Some("GND" | "TWR"))
            && self.hints.insert("clr_first") {
            self.instructor_say(&format!("D'abord la clairance : Prévol{}.", freq("DEL")));
        }
        // arrêté au point d'arrêt sans avoir appelé la Tour
        if step == sequence::Step::Takeoff && s.on_ground && s.gs_kt < 1.0 && self.holding_point_now().is_some() {
            let since = *self.hold_since.get_or_insert_with(Instant::now);
            if since.elapsed() > Duration::from_secs(25) && self.hints.insert("call_twr") {
                self.instructor_say(&format!("Appelle la Tour{} : prêt au départ.", freq("TWR")));
            }
        } else { self.hold_since = None; }
        // piste dégagée, toujours pas sur le Sol
        if step == sequence::Step::TaxiIn && s.on_ground && s.runway.is_none() && station.as_deref() != Some("GND") {
            let since = *self.vacated_since.get_or_insert_with(Instant::now);
            if since.elapsed() > Duration::from_secs(30) && self.hints.insert("call_gnd") {
                self.instructor_say(&format!("Piste dégagée : contacte le Sol{}.", freq("GND")));
            }
        }
        let _ = com1;
    }

    /// Exécute les étapes radio du copilote quand personne ne parle.
    fn radio_tick(&mut self) {
        // bandeau X-Plane : la fréquence suivante disparaît une fois réglée
        if let (Some(f), Some(s)) = (self.tracker.clr.next_frequency, self.tracker.s.as_ref()) {
            if (f - s.com1_mhz).abs() < 0.004 { self.banner.freq_done(); }
        }
        let busy = web::is_thinking() || mic::STATE.load(std::sync::atomic::Ordering::SeqCst) != 0
            || self.voices.as_ref().is_some_and(|v| v.busy.load(std::sync::atomic::Ordering::SeqCst));
        if busy { return; }
        let Some((due, _)) = self.radio_queue.front() else { return };
        if Instant::now() < *due { return; }
        let Some((_, step)) = self.radio_queue.pop_front() else { return };
        match step {
            RadioStep::Say(m) => {
                // le copilote parle sur COM1 : cette station est contactée
                if let Some(f) = self.tracker.s.as_ref().map(|s| s.com1_mhz) { self.transfer_done(f); }
                self.last_tx = Some((m.clone(), Instant::now()));
                if let Some(v) = &self.voices {
                    v.say(voice::Utterance { text: m.clone(), voice: self.plan.copilot.clone(), radio: true, gain: 1.0 });
                }
                self.pilot(&format!("{COPILOT_RADIO}{m}"));
            }
            step @ (RadioStep::Freq(..) | RadioStep::Contact(..)) if self.pilot_tuned_at.is_some_and(|t| t.elapsed() < Duration::from_secs(90))
                && !matches!(step, RadioStep::Contact(f, _) if self.tracker.s.as_ref().is_some_and(|s| (s.com1_mhz - f).abs() < 0.004)) => {
                // le pilote vient de régler une fréquence lui-même : on attend qu'il ait fini
                if !self.copilot_said.contains("wait_pilot_freq") {
                    self.copilot_said.insert("wait_pilot_freq");
                    self.copilot_say("Tu as changé de fréquence : je reprends la radio dans une minute, ou dis « vas-y ».");
                }
                self.radio_queue.push_front((Instant::now() + Duration::from_secs(15), step));
            }
            RadioStep::Contact(f, call) if self.tracker.s.as_ref().is_some_and(|s| (s.com1_mhz - f).abs() < 0.004) => {
                // le commandant a réglé lui-même la fréquence du transfert : c'est son accord, le copilote appelle
                // (sauf si l'appel sur cette fréquence est déjà fait : le contrôleur a seulement répété « contactez »)
                // le commandant a déjà parlé lui-même sur la fréquence : son appel compte
                // (seulement une émission radio faite APRÈS le réglage de cette fréquence)
                let tuned_at = self.pilot_tuned_at.unwrap_or_else(Instant::now);
                if self.pilot_tx_at.is_some_and(|t| t > tuned_at && t.elapsed() < Duration::from_secs(60)) { self.called_on = Some(f); }
                if self.called_on.is_none_or(|c| (c - f).abs() > 0.004) {
                    self.call_ask = None;
                    self.held_contact = None;
                    self.called_on = Some(f);
                    let call = self.first_call(f, call);
                    log("radio", &format!("COM1 réglé sur {f:.3} par le commandant : le copilote appelle"));
                    self.radio_queue.push_front((Instant::now() + Duration::from_secs(2), RadioStep::Say(call)));
                } else {
                    log("radio", &format!("COM1 déjà sur {f:.3} : pas de nouvel appel"));
                }
            }
            RadioStep::Contact(f, call) => {
                // changement de fréquence et premier appel : avec l'accord du commandant
                let key = format!("contact {f:.3}");
                let who = airport::station_for_freq(f, &[self.tracker.origin.as_ref(), self.tracker.dest.as_ref()])
                    .map(|st| the_station(&st.kind, &self.lang)).unwrap_or_else(|| "la fréquence".into());
                if !self.call_allowed(&key, &format!("Transfert vers {who}, {f:.3}. Je passe dessus et je l'appelle ?")) {
                    self.held_contact = Some((f, call));
                    return;
                }
                let call = self.first_call(f, call);
                self.tune(f, call);
            }
            RadioStep::Freq(f, call) => {
                let call = call.unwrap_or_else(|| format!("{}, bonjour", self.fp.callsign_spoken));
                self.tune(f, call);
            }
        }
    }

    /// COM2 réglé par le copilote (l'ATIS, sans quitter le contrôle sur COM1).
    fn set_com2(&mut self, f: f64) {
        self.xp.set_dataref(COM2_DATAREF, (f * 1000.0).round() as f32);
        log("radio", &format!("COM2 -> {f:.3} (copilote)"));
    }

    /// COM1 réglé sans appel (le commandant a demandé l'ATIS sur COM1).
    fn tune_com1_only(&mut self, f: f64) {
        self.copilot_tuned_at = Some(Instant::now());
        self.last_com1 = f;
        self.xp.set_dataref(COM1_DATAREF, (f * 1000.0).round() as f32);
        log("radio", &format!("COM1 -> {f:.3} (copilote)"));
    }

    /// ATIS écouté sur COM2 : diffusé dès que COM2 est sur la fréquence ATIS du départ ou de la destination,
    /// pendant que COM1 reste sur le contrôle (comme en vrai : l'ATIS de destination en croisière).
    fn watch_atis_com2(&mut self) {
        let Some(r) = self.last_raw.as_ref() else { return };
        let f = (r.g("com2_khz")).round() / 1000.0;
        let key = (f * 1000.0) as i64;
        if key == self.last_com2 { return; }
        self.last_com2 = key;
        if !self.atis_ia || f < 108.0 { return; }
        let apt = [self.tracker.origin.as_ref(), self.tracker.dest.as_ref()].into_iter().flatten()
            .find(|a| a.freq_of(&["ATIS"]).is_some_and(|g| (g - f).abs() < 0.004)).cloned();
        let Some(a) = apt else { return };
        // la même fréquence sur COM1 : l'ATIS est déjà diffusé par la voie normale
        if self.tracker.s.as_ref().is_some_and(|s| (s.com1_mhz - f).abs() < 0.004) { return; }
        log("radio", &format!("COM2 sur l'ATIS de {} ({f:.3})", a.icao));
        self.atis_heard.insert(a.icao.clone());
        let st = airport::Station { kind: "ATIS".into(), icao: a.icao.clone(), mhz: f };
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let (h, m) = ((secs / 3600) % 24, (secs / 60) % 60 / 10 * 10);
        self.ask(&st, None, Some(&format!("Le pilote écoute l'ATIS de {} sur COM2. Diffuse le message ATIS complet de {} \
            (lettre d'information, heure d'observation écrite exactement « observation de {h} heures {m:02} UTC », piste en service, \
            vent, visibilité, nuages, température, QNH), sans indicatif d'avion. Termine par « Annoncez à votre premier contact \
            que vous avez l'information … ».", a.icao, a.icao)));
    }

    /// Le copilote règle COM1 puis fait le premier appel sur la nouvelle fréquence.
    fn tune(&mut self, f: f64, call: String) {
        self.copilot_said.remove("wait_pilot_freq");
        self.transfer_done(f);
        self.copilot_tuned_at = Some(Instant::now());
        self.last_com1 = f;
        self.xp.set_dataref(COM1_DATAREF, (f * 1000.0).round() as f32);
        log("radio", &format!("COM1 -> {f:.3} (copilote)"));
        let who = airport::station_for_freq(f, &[self.tracker.origin.as_ref(), self.tracker.dest.as_ref()])
            .map(|st| station_label(&st.kind, &self.lang).to_string())
            // la fréquence du Contrôle n'appartient à aucun aéroport (« Je passe sur la fréquence », 27/12)
            .or_else(|| ((f - self.ctr_freq()).abs() < 0.004 || self.tracker.s.as_ref().is_some_and(|s| !s.on_ground
                && s.dist_dest_nm.is_none_or(|d| d > 100.0) && s.dist_origin_nm.is_none_or(|d| d > 80.0)))
                .then(|| station_label("CTR", &self.lang).to_string()));
        self.copilot_say(&format!("Je passe sur {}, {f:.3}.", who.map(|w| format!("le {w}").replace("le Tour", "la Tour")
            .replace("le Approche", "l'Approche")).unwrap_or_else(|| "la fréquence".into())));
        // premier contact une fois la nouvelle fréquence prise en compte
        self.radio_queue.push_front((Instant::now() + Duration::from_secs(3), RadioStep::Say(call)));
    }

    /// Arrivée : position par rapport à l'axe de la piste prévue et conseil de guidage pour le contrôleur
    /// (cap d'interception, altitude, autorisation d'approche, transfert à la Tour).
    fn arrival_situation(&mut self) -> Option<Value> {
        if !self.tracker.been_airborne || self.tracker.phase != tracker::Phase::Approach { return None; }
        let s = self.tracker.s.clone()?;
        if s.on_ground { return None; }
        let raw = self.last_raw.clone()?;
        let rwy = self.planned_runway()?;
        let apt = self.tracker.dest.clone()?;
        let (e, thr) = apt.runway_ends().into_iter().find(|e| e.name == rwy).map(|e| (e.brg, (e.thr.lat, e.thr.lon)))?;
        let (along_m, right_m) = apt.position_vs_runway(&rwy, raw.lat, raw.lon)?;
        let (along, right) = (along_m / 1852.0, right_m / 1852.0);
        let var = raw.hdg_true - raw.hdg_mag;
        let course = (e - var).rem_euclid(360.0);
        let rnd = |h: f64| ((h.rem_euclid(360.0) / 10.0).round() * 10.0).rem_euclid(360.0) as i64;
        let gs_alt = |nm: f64| ((apt.elev_ft + nm * 318.0) / 100.0).floor() * 100.0;
        let off_course = airport::angle_diff(raw.hdg_true, e);
        // STAR en cours : l'avion n'a pas encore passé le dernier point contraint de l'arrivée
        let star = self.current_procedure();
        let star_end = star.as_ref().and_then(|x| x.3.iter().rev().find_map(|k| {
            let (lat, lon) = k.pos?;
            let (a, _) = apt.position_vs_runway(&rwy, lat, lon)?;
            Some((k.fix.clone(), a / 1852.0, airport::haversine_m(raw.lat, raw.lon, lat, lon) * airport::M_TO_NM))
        }));
        // STAR en cours tant que son dernier point contraint n'est pas passé (contrôle au passage), ou que l'avion est
        // encore plus loin de la piste que ce point
        // (sans exiger d'être « dans l'axe » : un dernier point latéral, comme GUPPI, est souvent à côté de l'axe)
        let on_star = star_end.as_ref().is_some_and(|(fix, _, d)| {
            let moving_away = self.fix_track.get(fix).is_some_and(|(min_d, _, _)| *min_d < 5.0 && *d > min_d + 2.0);
            !self.fix_checked.contains(fix) && !moving_away
        });
        let _ = along;
        // prochain point de l'arrivée encore contraint plus haut que l'altitude d'un vecteur (6000 ft à WAKER) : pas de
        // cap radar ni de descente sous ce point tant qu'il n'est pas passé
        let floor = self.arrival_floor();
        let on_star = on_star || floor.as_ref().and_then(|a| a.first())
            .is_some_and(|(_, alt)| *alt as f64 > gs_alt(along.min(14.0)) + 300.0)
            // carte stricte : tant qu'il reste des points avant le dernier, l'avion suit l'arrivée
            || (self.strict_charts && floor.as_ref().is_some_and(|a| a.iter().any(|(f, _)| star.as_ref().is_some_and(|x| x.3.iter().any(|c| c.fix == *f)))));
        let star_end = star_end.or_else(|| floor.as_ref().and_then(|a| a.first()).map(|(f, _)| (f.clone(), 0.0, 0.0)));
        let c = &self.tracker.clr;
        let advice = if on_star && !c.approach && !c.landing {
            let (fix, _, d) = star_end.clone().unwrap_or_default();
            let fix = if d > 0.0 { format!("{fix} ({d:.0} NM)") } else { fix };
            let named = star.as_ref().is_some_and(|x| x.2);
            let name = star.as_ref().filter(|x| x.2).map(|x| x.0.name.clone()).unwrap_or_default();
            let next = floor.as_ref().and_then(|a| a.first().cloned());
            if !named {
                // route faite de points (FIM ZUUMA WAKER KILIE) : descente point par point, jamais « via l'arrivée »
                match next {
                    Some((nf, na)) if c.altitude_ft.is_none_or(|x| (x - na).abs() > 50) =>
                        format!("Il suit les points de son plan de vol : donne « descendez {na} pieds pour {nf} » (altitude de la carte) ; \
                                 ne dis pas « via l'arrivée » ; pas de cap radar avant {fix}."),
                    _ => format!("Il suit les points de son plan de vol, altitude de la carte déjà donnée : pas de cap radar avant {fix} ; laisse-le faire."),
                }
            } else if c.via_star {
                format!("Il suit l'arrivée {name} (descente via la STAR déjà autorisée) : pas de cap radar avant {fix} ; laisse-le faire.")
            } else {
                format!("Il suit l'arrivée {name} : donne « descendez via l'arrivée {name} » (via_star) et « prévoyez ILS piste {rwy} » ; \
                         pas de cap radar avant {fix}, sauf s'il le demande.")
            }
        } else if c.landing {
            "Autorisé à atterrir : rien à faire.".to_string()
        } else if c.approach {
            if along < 12.0 { "Autorisé approche : transfère-le à la Tour maintenant.".into() } else { "Autorisé approche : laisse-le s'établir.".into() }
        } else if along > 6.0 && along < 22.0 && right.abs() < 2.0 && off_course < 45.0 {
            match floor.as_ref().and_then(|a| a.first().cloned()).filter(|_| self.strict_charts) {
                Some((nf, na)) => format!("Il intercepte l'axe : donne « autorisé approche ILS piste {rwy}, {na} pieds jusqu'à {nf} » (carte de l'approche)."),
                None => format!("Il intercepte l'axe : donne « autorisé approche ILS piste {rwy} » (maintenir {} ft jusqu'à l'établissement).",
                    gs_alt(along.min(12.0)).max(apt.elev_ft + 1500.0)),
            }
        } else if along > 25.0 {
            // loin : cap direct vers un point à 12 NM dans l'axe
            let back = (e + 180.0).to_radians();
            let (dlat, dlon) = (12.0 / 60.0 * back.cos(), 12.0 / 60.0 * back.sin() / thr.0.to_radians().cos());
            let brg = airport::bearing_deg(raw.lat, raw.lon, thr.0 + dlat, thr.1 + dlon);
            match floor.as_ref().and_then(|a| a.first().cloned()).filter(|_| self.strict_charts) {
                Some((nf, na)) => format!("Loin de l'axe : cap {:03} vers l'interception (12 NM dans l'axe de la {rwy}), descendez {na} pieds pour {nf} (altitude de la carte, jamais une autre).", rnd(brg - var)),
                None => format!("Loin de l'axe : cap {:03} vers l'interception (12 NM dans l'axe de la {rwy}), descendez {} ft.",
                    rnd(brg - var), gs_alt(14.0).max(apt.elev_ft + 3000.0)),
            }
        } else if along < 8.0 {
            // trop près ou derrière la piste : on l'éloigne en vent arrière
            format!("Trop près pour intercepter : vecteur vent arrière cap {:03}, {} ft, puis demi-tour vers l'axe vers 12 NM.",
                    rnd(course + 180.0), (gs_alt(10.0)).max(apt.elev_ft + 2500.0))
        } else {
            // côté de l'axe : interception à 30° vers l'axe (à droite de l'axe -> tourner à gauche)
            let hdg = if right > 0.0 { course - 30.0 } else { course + 30.0 };
            match floor.as_ref().and_then(|a| a.first().cloned()).filter(|_| self.strict_charts) {
                Some((nf, na)) => format!("Vecteur d'interception : cap {:03}, descendez {na} pieds pour {nf} (altitude de la carte, jamais une autre), « rappelez établi » ; ILS piste {rwy} (axe {:03}).", rnd(hdg), rnd(course)),
                None => format!("Vecteur d'interception : cap {:03}, descendez {} ft, « rappelez établi » ; ILS piste {rwy} (axe {:03}).",
                    rnd(hdg), gs_alt(along.min(14.0)).max(apt.elev_ft + 2000.0), rnd(course)),
            }
        };
        Some(json!({
            "piste": rwy, "axe_magnetique": rnd(course), "distance_seuil_nm": (along * 10.0).round() / 10.0,
            "ecart_axe_nm": (right * 10.0).round() / 10.0, "cote_axe": if right > 0.0 { "droite" } else { "gauche" },
            "hauteur_ft": s.agl_ft.round(), "autorise_approche": c.approach, "descente_via_star": c.via_star,
            "conseil_radar": advice,
        }))
    }

    /// Approche active : si l'avion est en arrivée sur la fréquence Approche et que personne n'a parlé
    /// depuis un moment, le contrôleur donne lui-même le guidage suivant (cap, altitude, autorisation, Tour).
    fn approach_tick(&mut self) {
        if !self.tracker.been_airborne || self.tracker.phase != tracker::Phase::Approach || self.tracker.clr.landing { return; }
        if web::is_thinking() || !self.radio_queue.is_empty() { return; }
        let Some(st) = resolve_station(&self.tracker, true).filter(|s| s.kind == "APP") else { return };
        let quiet = |t: Option<Instant>, secs| t.is_none_or(|t| t.elapsed() > Duration::from_secs(secs));
        if !quiet(self.last_atc_at, 45) || !quiet(self.last_pilot.as_ref().map(|p| p.1), 20) || !quiet(self.last_vector, 75) { return; }
        let Some(sit) = self.arrival_situation() else { return };
        let advice = sit["conseil_radar"].as_str().unwrap_or("").to_string();
        if advice.contains("rien à faire") || advice.contains("laisse-le") || advice.contains("laisse-le faire") { return; }
        // « via la STAR » : une seule fois
        if advice.contains("descendez via") && !self.hints.insert("via_star_given") { return; }
        // transfert à la Tour déjà donné il y a peu : on ne le répète pas
        let told_twr = self.last_atc.as_ref().is_some_and(|(_, t)| { let t = t.to_lowercase(); t.contains("tour") && t.contains("contactez") });
        if advice.contains("transfère-le à la Tour") && told_twr && !quiet(self.last_atc_at, 90) { return; }
        // transfert à la Tour déjà donné (le copilote attend l'accord du commandant) : pas un nouveau message
        if advice.contains("transfère-le à la Tour") && self.tracker.has_fired("handoff_twr") { return; }
        self.last_vector = Some(Instant::now());
        let ev = format!("Guidage radar (tu parles le premier, l'avion attend tes instructions) : {advice} \
            Donne UNE instruction courte, en phraséologie, à collationner.");
        log("radar", &ev);
        self.ask(&st, None, Some(&ev));
    }

    /// Aéroport dont dépend une position de contrôle : le Départ est toujours celui de l'aéroport de départ ;
    /// en vol, les autres positions suivent l'aéroport le plus proche (après un rechargement de la configuration en
    /// montée, le copilote passait sur la fréquence de Brest au lieu du Départ de Paris, 11/12 20:41:34).
    fn apt_for(&self, kind: &str) -> Option<airport::Airport> {
        let (o, d) = (self.tracker.origin.clone(), self.tracker.dest.clone());
        let s = self.tracker.s.as_ref();
        let in_flight = s.is_some_and(|s| !s.on_ground);
        // en vol loin du départ, le Départ de l'aéroport de départ n'existe plus : c'est le Contrôle
        // (« Départ Paris, radar contact » au-dessus de la Californie, 01/01 17:46:08)
        if kind == "DEP" && in_flight && s.and_then(|s| s.dist_origin_nm).is_some_and(|x| x > 80.0) { return None; }
        if !self.tracker.been_airborne || kind == "DEP" { return o.or(d); }
        let near_origin = self.tracker.s.as_ref().is_some_and(|s| match (s.dist_origin_nm, s.dist_dest_nm) {
            (Some(a), Some(b)) => a < b && a < 60.0,
            _ => false,
        }) && self.tracker.phase == tracker::Phase::Departure;
        if near_origin { o.or(d) } else { d.or(o) }
    }

    fn push_tail(&mut self, m: String) {
        self.radio_tail.push_back(m);
        while self.radio_tail.len() > 12 { self.radio_tail.pop_front(); }
    }

    fn history_tail(&self, n: usize) -> Vec<String> {
        self.radio_tail.iter().rev().take(n).rev().cloned().collect()
    }

    /// Vent pour la Tour : « vent calme » ou « vent 250 degrés 8 nœuds ».
    fn wind_phrase(&self) -> String {
        let Some(r) = self.last_raw.as_ref() else { return "vent calme".into() };
        let (d, k) = (r.g("wind_dir_mag"), r.g("wind_kt"));
        if k < 3.0 { "vent calme".into() } else { format!("vent {:03.0} degrés {:.0} nœuds", if d.round() == 0.0 { 360.0 } else { d.round() }, k) }
    }

    /// Aligné sur la piste et arrêté, sans trafic : la Tour donne d'elle-même le décollage après 20 s
    /// (sans attendre que l'équipage relance).
    fn lineup_takeoff_tick(&mut self) {
        let Some(s) = self.tracker.s.clone() else { return };
        let c = &self.tracker.clr;
        if !s.on_ground || self.tracker.been_airborne || !c.lineup || c.takeoff || s.runway.is_none() || s.gs_kt > 30.0 {
            self.hints.remove("auto_takeoff");
            self.lined_up_since = None;
            return;
        }
        // aligné depuis 10 s (arrêté ou en train de finir l'alignement)
        let since = *self.lined_up_since.get_or_insert_with(Instant::now);
        if since.elapsed() < Duration::from_secs(10) { return; }
        if web::is_thinking() || !self.radio_queue.is_empty() || self.hints.contains("auto_takeoff") { return; }
        if self.last_atc_at.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) { return; }
        if self.traffic.as_ref().is_some_and(|tr| tr.runway_busy(60)) { return; }
        let Some(st) = resolve_station(&self.tracker, true).filter(|x| x.kind == "TWR") else { return };
        self.hints.insert("auto_takeoff");
        let ev = "L'avion est aligné sur la piste et attend, sans trafic : autorise-le au décollage (piste, vent, « autorisé décollage »).";
        log("radar", ev);
        self.ask(&st, None, Some(ev));
    }

    /// Appel « au point d'arrêt » demandé trop tôt : il part à l'arrivée au point d'arrêt (10 min au plus).
    fn holding_tick(&mut self) {
        let Some((_, _, since)) = self.holding_call.as_ref() else { return };
        if self.tracker.been_airborne || since.elapsed() > Duration::from_secs(600) { self.holding_call = None; return; }
        let arrived = self.holding_point_now().is_some() || self.tracker.s.as_ref().is_some_and(|s| s.runway.is_some());
        if !arrived { return; }
        let (station, message, _) = self.holding_call.take().unwrap();
        self.copilot_say("Point d'arrêt : j'appelle la Tour.");
        self.copilot_custom_call(&station, &message, false);
    }

    /// « Rappelez établi » en attente : l'appel part dès que le LOC est capté (10 min au plus, en vol).
    fn established_tick(&mut self) {
        let Some((_, _, since)) = self.established_call.as_ref() else { return };
        let on_ground = self.tracker.s.as_ref().is_none_or(|s| s.on_ground);
        if on_ground || since.elapsed() > Duration::from_secs(600) { self.established_call = None; return; }
        if !self.last_raw.as_ref().is_some_and(|r| r.g("appr_status") > 1.5) { return; }
        let (station, message, _) = self.established_call.take().unwrap();
        self.copilot_say("LOC capté : j'annonce établi.");
        self.copilot_custom_call(&station, &message, false);
    }

    /// Fréquence du Contrôle en route (les fichiers d'X-Plane n'ont pas celles des centres) : une fréquence fixe
    /// par destination, au pas de 8,33 kHz, entre 125 et 135 MHz.
    /// Position appelée en tête d'un message du pilote (« Sol, TN7… » → GND).
    fn kind_called(m: &str) -> Option<&'static str> {
        let first = m.trim().split([',', ' ']).next().unwrap_or("").to_lowercase();
        match first.as_str() {
            "prévol" | "prevol" | "délivrance" => Some("DEL"),
            "sol" => Some("GND"),
            "tour" => Some("TWR"),
            "départ" | "depart" => Some("DEP"),
            "approche" => Some("APP"),
            "contrôle" | "controle" => Some("CTR"),
            _ => None,
        }
    }

    /// Position nommée dans une phrase du contrôle (« contactez le Sol… » → GND).
    fn kind_named(text: &str) -> Option<&'static str> {
        let l = text.to_lowercase();
        let i = ["contactez", "appelez", "rappelez", "passez"].iter().filter_map(|w| l.find(w)).min()?;
        let rest = &l[i..];
        [("prévol", "DEL"), ("sol", "GND"), ("tour", "TWR"), ("départ", "DEP"), ("approche", "APP"), ("contrôle", "CTR"), ("atis", "ATIS")]
            .iter().filter_map(|(w, k)| rest.find(w).map(|p| (p, *k))).min_by_key(|(p, _)| *p).map(|(_, k)| k)
    }

    /// Fréquence connue : celle d'un poste des aéroports du vol, ou la fréquence (fictive) du Contrôle.
    fn freq_known(&self, f: f64) -> bool {
        (f - self.ctr_freq()).abs() < 0.004
            || self.airports().iter().any(|a| a.freqs.values().flatten().any(|x| (x.mhz - f).abs() < 0.004))
    }

    /// Fréquence juste de la position, pour l'aéroport qui convient au moment du vol.
    fn freq_of(&self, kind: &str) -> Option<f64> {
        if kind == "CTR" { return Some(self.ctr_freq()); }
        let a = self.apt_for(kind)?;
        a.freqs.get(kind).and_then(|v| v.first()).map(|f| f.mhz)
    }

    /// Remplace une fréquence inventée ou d'un autre aéroport, dans le texte et dans les données.
    fn fix_frequency(&self, out: &mut Value) {
        let Some(f) = out["set"]["next_frequency"].as_f64() else { return };
        let mut say = out["say"].as_str().unwrap_or("").to_string();
        let mut kind = Self::kind_named(&say);
        // « contactez le Départ » loin de l'aéroport de départ : c'est le Contrôle (01/01 17:45:08)
        if kind == Some("DEP") && self.apt_for("DEP").is_none() {
            kind = Some("CTR");
            say = say.replace("le Départ", "le Contrôle").replace("Départ", "Contrôle");
            out["say"] = json!(say.clone());
        }
        let good = kind.and_then(|k| self.freq_of(k));
        // fréquence connue mais d'un autre aéroport (Approche de Paris donnée à Brest) : aussi corrigée ;
        // le Contrôle garde toujours sa fréquence
        let wrong_place = good.is_some_and(|g| (g - f).abs() > 0.004)
            && (kind == Some("CTR") || self.airports().len() > 1);
        if self.freq_known(f) && !wrong_place { return; }
        let Some(g) = good else {
            log("radar", &format!("(fréquence {f:.3} inconnue dans les données, sans poste reconnu : laissée)"));
            return;
        };
        let txt = |x: f64| { let t = format!("{x:.3}"); if t.ends_with('0') { t[..t.len() - 1].to_string() } else { t } };
        let mut new_say = say.clone();
        for old in [format!("{f:.3}"), txt(f), format!("{f:.3}").replace('.', ",")] {
            if new_say.contains(&old) { new_say = new_say.replace(&old, &format!("{g:.3}")); break; }
        }
        log("radar", &format!("(fréquence {f:.3} remplacée par {g:.3}, la vraie fréquence de ce poste)"));
        out["say"] = json!(new_say);
        out["set"]["next_frequency"] = json!(g);
    }

    fn ctr_freq(&self) -> f64 {
        let icao = self.tracker.dest.as_ref().map(|a| a.icao.clone()).unwrap_or_default();
        let h = icao.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
        let ch = (h % 1200) as f64; // 1200 canaux de 8,33 kHz
        ((125.0 + ch * 0.008_333) * 1000.0 / 5.0).round() * 5.0 / 1000.0
    }

    /// Le Départ ne garde pas l'avion indéfiniment. Loin de la destination, il le transfère au Contrôle en route
    /// (palier sans échange) ; près de la destination (moins de 80 NM) ou en arrivée, à l'Approche, qui proposera
    /// la descente. Le Contrôle, à son tour, transfère à l'Approche à 80 NM (Approche de Brest au niveau 340
    /// loin de Brest le 11/12, 20:58:04).
    fn departure_handoff_tick(&mut self) {
        if !self.tracker.been_airborne || web::is_thinking() || !self.radio_queue.is_empty() { return; }
        let Some(s) = self.tracker.s.clone() else { return };
        if s.on_ground { return; }
        let Some(st) = resolve_station(&self.tracker, true).filter(|x| x.kind == "DEP" || x.kind == "CTR") else { return };
        let Some(app) = self.tracker.dest.as_ref().and_then(|a| a.freq_of(&["APP"])) else { return };
        if (app - st.mhz).abs() < 0.004 { return; }
        let quiet = |secs| self.last_atc_at.is_none_or(|t| t.elapsed() > Duration::from_secs(secs));
        let far = s.dist_dest_nm.is_some_and(|d| d > 80.0);
        let level_long = s.vs_fpm.abs() < 300.0 && quiet(300);
        let arriving = (self.tracker.phase == tracker::Phase::Approach || !far) && quiet(45);
        if st.kind == "DEP" && far && level_long && !self.hints.contains("dep_to_ctr") {
            self.hints.insert("dep_to_ctr");
            let f = self.ctr_freq();
            let ev = format!("L'avion est en palier, loin de la destination : transfère-le au Contrôle en route sur {f:.3} \
                (« contactez le Contrôle {f:.3} »).");
            log("radar", &ev);
            self.ask(&st, None, Some(&ev));
            return;
        }
        if self.hints.contains("dep_to_app") || !arriving { return; }
        self.hints.insert("dep_to_app");
        let ev = format!("L'avion est {} : transfère-le à l'Approche sur {app:.3} pour l'arrivée (« contactez l'Approche \
            {app:.3} »).", "en arrivée, à moins de 80 nautiques de la destination");
        log("radar", &ev);
        self.ask(&st, None, Some(&ev));
    }

    /// Alerte relief de TerrainRadar (si installé) : 1 = 60 s, 2 = 30 s avant la collision. Le copilote l'annonce,
    /// le contrôleur fait monter à l'altitude minimale, l'instructeur explique ; noté pour le débriefing.
    fn terrain_tick(&mut self) {
        let (Some(s), Some(r)) = (self.tracker.s.clone(), self.last_raw.clone()) else { return };
        let state = r.g("tr_state").round() as i64;
        if s.on_ground || r.paused > 0.5 || state <= 0 {
            if state <= 0 { self.terrain_level = 0; }
            return;
        }
        if state <= self.terrain_level { return; }
        self.terrain_level = state;
        let floor = self.relief_floor().unwrap_or(((s.alt_ft + 2000.0) / 100.0).ceil() as i64 * 100);
        if state >= 2 {
            self.copilot_say("Terrain, pull up ! Pull up !");
            self.instructor_say(&format!("Alerte relief à 30 secondes : pleine puissance, monte franchement (assiette 15°), \
                ailes à plat, jusqu'à {floor} ft au moins."));
        } else {
            self.copilot_say("Caution terrain ! Relief devant.");
            self.instructor_say(&format!("Relief à environ une minute : arrête la descente et remonte vers {floor} ft."));
        }
        self.tracker.note_incident("alerte_relief", format!("alerte relief {} s à {:.0} ft", if state >= 2 { 30 } else { 60 }, s.alt_ft));
        if let Some(st) = resolve_station(&self.tracker, true).filter(|x| x.kind != "ATIS" && x.kind != "GND" && x.kind != "DEL") {
            let ev = format!("ALERTE RELIEF : l'avion ({:.0} ft) va vers le relief. Donne immédiatement « alerte relief, \
                montez immédiatement {floor} pieds » (et un cap qui s'éloigne du relief si besoin).", s.alt_ft);
            log("radar", &ev);
            self.ask(&st, None, Some(&ev));
        }
    }

    /// Alertes d'attitude : « Bank angle » au-delà de 35° d'inclinaison, taux de descente extrême. Annoncées par le
    /// copilote et expliquées par l'instructeur (inclinaison de −100° et −28 000 ft/min sans un mot, 11/12 21:20).
    fn attitude_tick(&mut self) {
        let (Some(s), Some(r)) = (self.tracker.s.clone(), self.last_raw.clone()) else { return };
        if s.on_ground || r.paused > 0.5 || s.agl_ft < 50.0 { return; }
        let bank = r.g("bank");
        let vs = s.vs_fpm;
        let quiet = self.attitude_alert_at.is_none_or(|t| t.elapsed() > Duration::from_secs(8));
        if bank.abs() > 35.0 && quiet {
            self.attitude_alert_at = Some(Instant::now());
            self.copilot_say("Bank angle, bank angle !");
            if self.hints.insert("bank_coach") || bank.abs() > 60.0 {
                self.instructor_say(&format!("Inclinaison {:.0}° {} : remets les ailes à plat{}.", bank.abs(),
                    if bank < 0.0 { "à gauche" } else { "à droite" },
                    if r.g("ap_on") > 0.5 { ". Le pilote automatique ne dépasse jamais 30° : vérifie que rien n'agit sur le manche" } else { "" }));
            }
        } else if (vs < -6000.0 || (vs < -4000.0 && s.agl_ft < 10000.0)) && quiet {
            self.attitude_alert_at = Some(Instant::now());
            self.copilot_say("Sink rate ! Taux de descente !");
            self.instructor_say(&format!("Vario {vs:.0} ft/min : réduis la descente, remonte doucement le nez."));
        }
        if bank.abs() < 20.0 && vs > -2000.0 { self.hints.remove("bank_coach"); }
    }

    /// Descente gérée par l'Approche (ou le Contrôle) : l'avion trop haut pour sa distance (plan de 3°, + 3000 ft)
    /// reçoit une nouvelle descente par paliers (laissé au niveau 170 pendant 16 minutes, 15 000 ft à 18 NM le 11/12).
    fn descent_tick(&mut self) {
        if !self.tracker.been_airborne || web::is_thinking() || !self.radio_queue.is_empty() { return; }
        let Some(s) = self.tracker.s.clone() else { return };
        if s.on_ground || self.tracker.clr.approach || self.tracker.clr.via_star { return; }
        let Some(d) = s.dist_dest_nm.filter(|d| *d < 120.0) else { return };
        let Some(st) = resolve_station(&self.tracker, true).filter(|x| x.kind == "APP" || x.kind == "CTR") else { return };
        if self.descent_hint_at.is_some_and(|t| t.elapsed() < Duration::from_secs(150)) { return; }
        if self.last_atc_at.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) { return; }
        let field = self.tracker.dest.as_ref().map_or(0.0, |a| a.elev_ft);
        let profile = field + d * 318.0;
        // déjà autorisé à descendre assez bas : rien à faire
        let cleared = self.tracker.clr.altitude_ft.map(|a| a as f64).unwrap_or(s.alt_ft);
        if s.alt_ft < profile + 4000.0 || cleared < profile + 3000.0 { return; }
        let target = (((profile + 2000.0) / 1000.0).floor() * 1000.0).max(field + 3000.0).max(3000.0);
        // au-dessus de 10 000 ft : un niveau de vol ; en dessous : une altitude
        let say = if target >= 10000.0 {
            format!("niveau {:03}", (target / 100.0) as i64)
        } else { format!("{target:.0} pieds") };
        self.descent_hint_at = Some(Instant::now());
        let ev = format!("L'avion est haut pour sa distance ({d:.0} NM de la destination, {:.0} ft, autorisé {cleared:.0} ft). \
            Donne-lui une descente maintenant : « descendez {say} » (respecte les altitudes publiées de la STAR si elle est suivie).",
            s.alt_ft);
        log("radar", &ev);
        self.ask(&st, None, Some(&ev));
    }

    /// Remise de gaz : l'avion était bas en approche et remonte franchement. Le contrôleur donne les consignes,
    /// le copilote l'annonce, les autorisations d'approche et d'atterrissage sont annulées.
    fn go_around_tick(&mut self) {
        let (Some(s), Some(r)) = (self.tracker.s.clone(), self.last_raw.clone()) else { return };
        if s.on_ground || !self.tracker.been_airborne || self.tracker.phase != tracker::Phase::Approach {
            if s.on_ground { self.ga_low = None; self.ga_done = false; }
            return;
        }
        if s.agl_ft < 1500.0 && self.ga_low.is_none_or(|(a, t)| s.agl_ft < a || t.elapsed() > Duration::from_secs(120)) {
            self.ga_low = Some((s.agl_ft, Instant::now()));
        }
        if s.agl_ft > 3000.0 && self.ga_done { self.ga_done = false; self.ga_low = None; }
        let Some((low, t)) = self.ga_low else { return };
        if self.ga_done || t.elapsed() > Duration::from_secs(120) { return; }
        if !(s.vs_fpm > 800.0 && s.agl_ft > low + 250.0 && r.g("throttle") > 0.6) { return; }
        self.ga_done = true;
        self.ga_at = Some(Instant::now());
        self.tracker.go_around();
        // transfert au Sol reçu au toucher (touch-and-go) : on ne va pas sur le Sol en vol
        if let Some(g) = self.tracker.dest.as_ref().and_then(|a| a.freq_of(&["GND"])) {
            if self.held_contact.as_ref().is_some_and(|(h, _)| (h - g).abs() < 0.004) { self.held_contact = None; }
            if self.call_ask.as_ref().is_some_and(|a| a.0 == format!("contact {g:.3}")) { self.call_ask = None; }
            self.radio_queue.retain(|(_, st)| !matches!(st, RadioStep::Contact(c, _) | RadioStep::Freq(c, _) if (c - g).abs() < 0.004));
        }
        // les points de l'arrivée et de l'approche se repassent à la nouvelle approche
        self.fix_checked.clear();
        if self.copilot.is_some() { self.copilot_say("Remise de gaz !"); }
        let Some(st) = resolve_station(&self.tracker, true).filter(|x| x.kind != "ATIS") else { return };
        let rwy = self.planned_runway().unwrap_or_default();
        let ev = format!("REMISE DE GAZ : l'avion remonte ({:.0} ft sol, {:+.0} ft/min) après une approche piste {rwy}. \
            Accuse réception : « remise de gaz, montez et maintenez 3000 pieds, cap piste » (ou la procédure publiée) ; \
            si tu es la Tour, transfère-le ensuite à l'Approche pour une nouvelle approche.", s.agl_ft, s.vs_fpm);
        log("radar", &ev);
        self.ask(&st, None, Some(&ev));
    }

    /// Mots de la route du plan de vol, sans DCT, sans les aéroports ni les pistes (« KLAX 06R FIM ZUUMA… 06R KLAX »).
    fn route_words(&self) -> Vec<String> {
        let rwy = regex::Regex::new(r"^(?:RW)?\d{1,2}[LRCB]?$").unwrap();
        let (o, d) = (self.fp.origin.to_uppercase(), self.fp.destination.to_uppercase());
        self.fp.route.clone().unwrap_or_default().split(|c: char| c.is_whitespace() || c == ',')
            .map(|w| w.trim().to_uppercase()).filter(|w| !w.is_empty())
            .filter(|w| w != "DCT" && *w != o && *w != d && !rwy.is_match(w)).collect()
    }

    /// Procédure retenue (SID au départ, STAR à l'arrivée) : (procédure, transition, citée par son nom dans la route,
    /// contraintes de la seule branche volée). Une SID n'est retenue que si la route la nomme : sans SID, le pilote
    /// part directement vers son premier point. Une STAR que la route ne nomme pas ne sert qu'à connaître
    /// l'altitude de la carte des points de la route (WAKER 6000, KILIE 5600) : les autres points sont ignorés.
    fn chosen_procedure(&self, sid: bool, rwy: &str) -> Option<(procedures::Procedure, Option<String>, bool, Vec<procedures::Constraint>)> {
        let route = self.route_words();
        let list = if sid { &self.procs_origin.as_ref()?.sids } else { &self.procs_dest.as_ref()?.stars };
        let (p, t) = procedures::choose(list, rwy, &route, !sid).0?;
        let named = route.iter().any(|w| w.eq_ignore_ascii_case(&p.name));
        // SID non nommée par le plan : celle qui rejoint la route, donnée par le Prévol (ses contraintes s'appliquent)
        let mut cons = p.branch_constraints(rwy, t.as_deref());
        if !named && !sid { cons.retain(|c| route.iter().any(|w| w.eq_ignore_ascii_case(&c.fix))); }
        Some((p.clone(), t, named, cons))
    }

    /// Procédure en cours (SID avant le décollage, STAR ensuite) pour la piste prévue.
    fn current_procedure(&mut self) -> Option<(procedures::Procedure, Option<String>, bool, Vec<procedures::Constraint>)> {
        let airborne = self.tracker.been_airborne;
        let rwy = if airborne { self.planned_runway()? } else { self.tracker.clr.runway.clone().or_else(|| self.planned_runway())? };
        self.chosen_procedure(!airborne, &rwy)
    }

    /// Contraintes en vigueur : SID après le décollage (tant qu'on est en départ), STAR et approche à l'arrivée.
    fn active_constraints(&mut self) -> Vec<procedures::Constraint> {
        let mut out = vec![];
        let rwy = self.planned_runway();
        // la SID ne vaut que pour la montée initiale (un quart d'heure au plus) ; ensuite, l'arrivée
        let in_sid = self.tracker.phase == tracker::Phase::Departure
            && self.tracker.flown().is_none_or(|d| d < Duration::from_secs(15 * 60));
        if in_sid {
            let dep_rwy = self.tracker.clr.runway.clone().or(rwy.clone());
            if let Some((_, _, _, c)) = dep_rwy.as_deref().and_then(|r| self.chosen_procedure(true, r)) { out.extend(c); }
        } else if let Some(r) = rwy.as_deref() {
            if let Some((_, _, _, c)) = self.chosen_procedure(false, r) { out.extend(c); }
            if let Some(a) = self.procs_dest.as_ref().and_then(|p| procedures::approach_for(&p.approaches, r)) {
                // seulement la transition de l'approche prise par la route (FIM), jamais les autres (EXERT, KRSPI)
                for c in procedures::approach_constraints(a, &self.route_words()) {
                    if !out.iter().any(|x| x.fix == c.fix) { out.push(c); }
                }
            }
        }
        out.retain(|c| c.pos.is_some());
        out
    }

    /// Contraintes des points : rappel bref avant un point si l'avion est trop haut ou trop vite,
    /// contrôle au passage (noté pour le débriefing), prochaine contrainte dans le bandeau X-Plane.
    fn constraint_tick(&mut self, raw: &xplane::Raw) {
        if !self.tracker.been_airborne || raw.on_ground > 0.5 { return; }
        if self.last_constraint_check.is_some_and(|t| t.elapsed().as_millis() < 2000) { return; }
        self.last_constraint_check = Some(Instant::now());
        let list = self.active_constraints();
        let mut next: Option<(f64, String)> = None;
        for c in &list {
            let Some((lat, lon)) = c.pos else { continue };
            let d_nm = airport::haversine_m(raw.lat, raw.lon, lat, lon) * airport::M_TO_NM;
            let off = airport::angle_diff(airport::bearing_deg(raw.lat, raw.lon, lat, lon), raw.hdg_true);
            // passage : distance minimale sous 2,5 NM, puis on s'éloigne
            if !self.fix_checked.contains(&c.fix) {
                let e = self.fix_track.entry(c.fix.clone()).or_insert((f64::MAX, 0.0, 0.0));
                if d_nm < e.0 { *e = (d_nm, raw.alt_ft, raw.ias); }
                let (min_d, alt, ias) = *e;
                if min_d < 2.5 && d_nm > min_d + 0.6 {
                    self.fix_checked.insert(c.fix.clone());
                    let alt_ok = match (c.alt_type, c.alt_ft, c.alt2_ft) {
                        (_, None, _) => true,
                        // carte stricte : « 6000 ou plus » se passe à 6000 (±300 ft)
                        (Some("au-dessus"), Some(a), _) if self.strict_charts => alt >= a as f64 - 100.0 && alt <= a as f64 + 300.0,
                        (Some("au-dessus"), Some(a), _) => alt >= a as f64 - 100.0,
                        (Some("au-dessous"), Some(a), _) => alt <= a as f64 + 100.0,
                        (Some("entre"), Some(a), Some(b)) => alt >= a.min(b) as f64 - 100.0 && alt <= a.max(b) as f64 + 100.0,
                        (_, Some(a), _) => (alt - a as f64).abs() <= 300.0,
                    };
                    let spd_ok = c.speed_kt.is_none_or(|v| ias <= v as f64 + 10.0);
                    let seen = format!("passé à {:.0} ft, {:.0} kt", (alt / 10.0).round() * 10.0, ias);
                    // le contrôle avait donné une altitude plus basse ou des caps radar : contrainte annulée par l'ATC,
                    // pas une faute du pilote
                    let clr = &self.tracker.clr;
                    let atc_cancelled = !alt_ok && !clr.via_star && clr.altitude_ft.is_some_and(|a| c.alt_ft.is_some_and(|k| a < k));
                    let mut res = json!({ "point": c.fix, "demande": c.text(), "passage": seen, "respecte": alt_ok && spd_ok });
                    if atc_cancelled {
                        res["respecte"] = json!(spd_ok);
                        res["note"] = json!("altitude annulée par le contrôleur (altitude plus basse donnée) : ne pas la reprocher au pilote");
                    }
                    self.fix_results.push(res);
                    if !(alt_ok && spd_ok) && !(atc_cancelled && spd_ok) && self.coach.is_some() {
                        self.instructor_say(&format!("{} : {} demandé, {seen}.", c.fix, c.text().split_once(" : ").map(|x| x.1).unwrap_or("")));
                    }
                    continue;
                }
            }
            if self.fix_checked.contains(&c.fix) || off > 70.0 || d_nm > 40.0 { continue; }
            if next.as_ref().is_none_or(|(d, _)| d_nm < *d) { next = Some((d_nm, c.text())); }
            // rappel avant le point (entre 12 et 2 NM, en route vers lui)
            if self.coach.is_some() && (2.0..=12.0).contains(&d_nm) && off <= 60.0 && self.constraint_hinted.insert(c.fix.clone()) {
                let too_high = c.alt_ft.is_some_and(|a| c.alt_type != Some("au-dessus") && raw.alt_ft > a as f64 + 800.0);
                let too_low = c.alt_ft.is_some_and(|a| c.alt_type == Some("au-dessus") && raw.alt_ft < a as f64 - 300.0);
                let too_fast = c.speed_kt.is_some_and(|v| raw.ias > v as f64 + 10.0);
                if too_high || too_low || too_fast {
                    self.instructor_say(&format!("{} dans {:.0} NM : {}.", c.fix, d_nm, c.text().split_once(" : ").map(|x| x.1).unwrap_or("")));
                }
            }
        }
        self.banner.constraint(next.map(|(d, t)| format!("{t} ({d:.0} NM)")));
    }

    /// « Copilote, before takeoff checklist », « reprends la checklist », « stop checklist ».
    fn checklist_command(&mut self, text: &str) -> bool {
        let Some(raw) = self.last_raw.clone() else { return false };
        let squawk = self.tracker.clr.squawk.clone();
        let Some(c) = self.checklists.as_mut() else { return false };
        let low = text.to_lowercase();
        if checklist::is_no_checklist(text) {
            c.disabled = true;
            c.stop();
            self.copilot_say("Compris, pas de check-lists pour ce vol. Dis « Copilote, before start checklist » si tu changes d'avis.");
            return true;
        }
        let control = ["repren", "resume", "continue", "stop", "annule", "cancel", "attente", "standby", "pause", "attends"];
        if c.run.is_some() && control.iter().any(|k| low.contains(k)) {
            if let Some(outs) = c.answer(text, &raw, squawk.as_deref()) { self.checklist_out(outs); return true; }
        }
        // « on l'annule », « on la fait pas » juste après l'avoir reportée : elle est annulée
        if c.run.is_none() && ["annule", "la fait pas", "la fais pas", "on la saute", "pas la peine"].iter().any(|k| low.contains(k)) {
            if let Some((id, t)) = c.postponed.clone().filter(|(_, t)| t.elapsed() < Duration::from_secs(300)) {
                let _ = t;
                c.postponed = None;
                if !c.done.contains(&id) && !c.forgotten.contains(&id) { c.forgotten.push(id.clone()); }
                let name = c.lists.iter().find(|l| l.id == id).map(|l| checklist::title(&l.name)).unwrap_or(id);
                self.copilot_say(&format!("D'accord, {name} checklist annulée."));
                return true;
            }
        }
        if !checklist::is_checklist_word(&low) { return false; }
        let on_ground_now = self.tracker.s.as_ref().is_some_and(|s| s.on_ground);
        // « je t'ai pas demandé de lancer la checklist » : la liste en cours s'arrête et sera proposée plus tard
        if ["pas demandé", "t'ai pas", "lance pas", "lancer pas", "ne la lance", "on la fait pas", "on ne la fait pas", "pas maintenant",
            "pas encore", "pas tout de suite", "arrête la", "arrête cette"].iter().any(|k| low.contains(k)) {
            let target = c.run.as_ref().map(|r| r.list.id.clone()).or_else(|| c.find_named(text).map(|i| c.lists[i].id.clone()));
            if let Some(id) = target {
                if c.run.as_ref().is_some_and(|r| r.list.id == id) { c.run = None; }
                c.remind_later(&id);
                let name = c.lists.iter().find(|l| l.id == id).map(|l| checklist::title(&l.name)).unwrap_or_default();
                self.copilot_say(&format!("D'accord, j'arrête : je te proposerai la {name} checklist au bon moment."));
                return true;
            }
            self.copilot_say("D'accord, je ne lance rien.");
            return true;
        }
        // « la before takeoff, on la fera au point d'arrêt » : proposée seulement au point d'arrêt
        if ["point d'arrêt", "point d'arret", "point d'attente", "holding"].iter().any(|k| low.contains(k)) && c.run.is_none() {
            if let Some(i) = c.find_named(text).or_else(|| c.next_for_phase(self.tracker.been_airborne, on_ground_now)) {
                let (id, name) = (c.lists[i].id.clone(), checklist::title(&c.lists[i].name));
                if !c.at_holding.contains(&id) { c.at_holding.push(id.clone()); }
                c.remind_later(&id);
                log("Consigne", &format!("{name} checklist au point d'arrêt"));
                self.copilot_say(&format!("Compris, je te proposerai la {name} checklist au point d'arrêt."));
                return true;
            }
        }
        // « préviens-moi quand il sera temps de faire la checklist de descente » : proposée le moment venu
        if ["préviens", "prévenir", "rappelle-moi", "rappelle moi", "quand il sera temps", "dis-moi quand", "dis moi quand", "le moment venu",
            "appelle-moi", "appelle moi", "avertis", "avertir", "tu m'avertiras", "signale-moi", "quand on devra", "quand ce sera le moment",
            "au bon moment", "quand il faudra"]
            .iter().any(|k| low.contains(k)) {
            if let Some(i) = c.find_named(text).or_else(|| c.next_for_phase(self.tracker.been_airborne, self.tracker.s.as_ref().is_some_and(|s| s.on_ground))) {
                let (id, name) = (c.lists[i].id.clone(), checklist::title(&c.lists[i].name));
                c.remind_later(&id);
                self.copilot_say(&format!("D'accord, je te proposerai la {name} checklist au bon moment."));
                return true;
            }
        }
        // une longue phrase qui parle d'une check-list n'est pas un ordre de la lancer
        let words = low.split_whitespace().count();
        let order = ["on fait", "on va faire", "lance", "commence", "fais la", "faisons", "démarre", "on peut faire", "on passe"]
            .iter().any(|k| low.contains(k));
        if words > 10 && !order { return false; }
        let on_ground = self.tracker.s.as_ref().is_some_and(|s| s.on_ground);
        // nommée ; sinon (« la suivante », « continue la checklist »), la prochaine de la phase en cours
        let Some(i) = c.find_named(text).or_else(|| c.next_for_phase(self.tracker.been_airborne, on_ground)) else { return false };
        // une liste d'avant le décollage, une fois en l'air : elle n'a plus lieu d'être
        let id = c.lists[i].id.clone();
        // et une liste d'après le décollage, au sol avant le vol : pas encore
        if !self.tracker.been_airborne && on_ground_now
            && matches!(id.as_str(), "after_takeoff" | "descent" | "approach" | "landing" | "after_landing" | "parking" | "securing") {
            let name = checklist::title(&c.lists[i].name);
            self.copilot_say(&format!("On n'a pas encore décollé : la {name} checklist viendra plus tard."));
            return true;
        }
        // posés : les listes d'avant l'atterrissage n'ont plus lieu d'être (Landing lue au sol le 6/12, 17:43:33)
        if self.tracker.been_airborne && on_ground && matches!(id.as_str(), "descent" | "approach" | "landing") {
            let name = checklist::title(&c.lists[i].name);
            if !c.done.contains(&id) && !c.forgotten.contains(&id) { c.forgotten.push(id); }
            if c.lists.iter().any(|l| l.id == "after_landing") && !c.done.iter().any(|d| d == "after_landing") {
                c.proposed = Some(("after_landing".into(), Instant::now()));
            }
            self.copilot_say(&format!("On est posés : la {name} checklist n'a plus lieu d'être, je la compte comme oubliée. On fait l'After landing ?"));
            return true;
        }
        if self.tracker.been_airborne && matches!(id.as_str(), "preflight" | "before_start" | "before_takeoff") {
            let name = checklist::title(&c.lists[i].name);
            if !c.done.contains(&id) && !c.forgotten.contains(&id) { c.forgotten.push(id); }
            let when = if on_ground { "Le vol est fait" } else { "On est en vol" };
            self.copilot_say(&format!("{when} : la {name} checklist n'a plus lieu d'être, je la compte comme oubliée."));
            return true;
        }
        c.disabled = false;
        let outs = c.start(i, &raw, squawk.as_deref());
        self.checklist_out(outs);
        true
    }

    /// Réponse du pilote à l'élément lu (« ON », « checked », « flaps fifteen »...).
    fn checklist_answer(&mut self, text: &str) -> bool {
        let Some(raw) = self.last_raw.clone() else { return false };
        let squawk = self.tracker.clr.squawk.clone();
        let cs = self.fp.callsign_spoken.to_lowercase();
        let Some(c) = self.checklists.as_mut() else { return false };
        let waiting = c.run.as_ref().is_some_and(|r| r.asked.is_some() || r.paused);
        // la même réponse redite juste après (« Recall checked » dit deux fois, la 2e partait au copilote :
        // « Je n'ai pas compris recall checken », 01/01 18:02:24) : ignorée
        if !waiting && c.run.is_some() && text.split_whitespace().count() <= 4
            && self.last_cl_answer.is_some_and(|t| t.elapsed() < Duration::from_secs(8)) {
            log("PILOTE", &format!("(check-list, réponse répétée) {text}"));
            return true;
        }
        // une réponse peut être longue (« PFD V2 160, LNAV VNAV active, altitude 4000 ») ; pas un appel radio
        let low_t = text.to_lowercase();
        let radio_call = ["sol,", "tour,", "départ,", "approche,", "prévol,", "sol ", "tour ", "prévol "].iter().any(|k| low_t.starts_with(k));
        // une réponse qui commence par le nom de l'élément (« PFD V2 164, heading 071, altitude 10 000, Flight Director
        // armé, LNAV VNAV armés ») peut être longue (partie à l'interphone le 10/12, 19:35:46)
        let item_first = c.run.as_ref().and_then(|r| r.list.items.get(r.idx)).and_then(|it| it.first())
            .and_then(|n| n.split_whitespace().next()).map(|w| w.to_lowercase()).unwrap_or_default();
        let starts_item = !item_first.is_empty() && low_t.trim_start().starts_with(&item_first);
        let short = (text.split_whitespace().count() <= 14 || (starts_item && text.split_whitespace().count() <= 30)) && !radio_call;
        let low = text.to_lowercase();
        // une demande au copilote (« Copilote, donne-moi le code transpondeur », « tu me donnes le squawk ») n'est pas
        // une réponse : la liste attend
        let request = correct::addressee(text).is_some_and(|(_, r)| r.split_whitespace().count() > 3)
            || ["donne-moi", "donne moi", "dis-moi", "dis moi", "tu me ", "tu peux", "s'il te pla", "occupe-toi", "appelle",
                "contacte", "demande", "autorisation"]
                .iter().any(|k| low.replace('’', "'").contains(k));
        // « pas de checklist », « reprends la checklist » : une commande, pas une réponse
        if !waiting || !short || request || is_question(text) || checklist::is_checklist_word(text)
            || (!cs.is_empty() && low.contains(&cs)) || !c.looks_like_answer(text) { return false; }
        // PFD / MCP : « V2 164 » compris « 8264 » (10/12 19:38:17)
        let fixed_v2;
        let text = if ["pfd", "mcp"].contains(&item_first.as_str()) {
            fixed_v2 = regex::Regex::new(r"\b82(\d{2})\b").map(|re| re.replace_all(text, "V2 1$1").into_owned()).unwrap_or_else(|_| text.to_string());
            fixed_v2.as_str()
        } else { text };
        match c.answer(text, &raw, squawk.as_deref()) {
            Some(outs) => {
                log("PILOTE", &format!("(check-list) {text}"));
                self.last_cl_answer = Some(Instant::now());
                self.checklist_out(outs);
                true
            }
            None => false,
        }
    }

    fn checklist_out(&mut self, outs: Vec<checklist::Out>) {
        for o in outs {
            match o {
                checklist::Out::Say(m) => self.copilot_say(&m),
                checklist::Out::Flow(ids) => self.checklist_flow(&ids),
            }
        }
    }

    /// « Flow » : ce que le copilote règle lui-même avant de lire la liste.
    fn checklist_flow(&mut self, ids: &[String]) {
        let Some(raw) = self.last_raw.clone() else { return };
        let mut done = vec![];
        for id in ids {
            // les feux sont confiés au copilote : c'est sa tâche « feux » qui les gère (pas de conflit avec le flow)
            if self.duties.lights && id.starts_with("feux_") { continue; }
            let Some(a) = copilot::ACTIONS.iter().find(|a| a.id == id.as_str()) else { continue };
            // commande déjà refusée par cet avion pendant la session : il ne la retente pas, il la rappelle
            if self.copilot_tests.get(a.id) == Some(&false) {
                self.copilot_say(&format!("« {} » : à faire toi-même, l'avion n'accepte pas ma commande.", a.label));
                continue;
            }
            let v = if a.id == "transpondeur" {
                match self.tracker.clr.squawk.as_deref().and_then(|s| s.trim().parse::<f64>().ok()) { Some(v) => Some(v), None => continue }
            } else { None };
            if let Ok(p) = copilot::execute(&self.xp, &raw, a, v, None, &self.custom_cmds) {
                done.push(p.label.clone());
                self.pending.push(p);
            }
        }
        if !done.is_empty() { log("COPILOTE", &format!("flow : {}", done.join(", "))); }
    }

    /// Lecture en cours et rappels des listes oubliées.
    fn checklist_tick(&mut self, raw: &xplane::Raw) {
        let busy = self.voices.as_ref().is_some_and(|v| v.busy.load(std::sync::atomic::Ordering::SeqCst));
        let squawk = self.tracker.clr.squawk.clone();
        // point d'arrêt de LA piste de départ (pas celui d'une piste qu'on traverse en roulant)
        let dep_rwy = self.tracker.clr.runway.clone();
        let at_holding = self.holding_point_now().is_some_and(|r| dep_rwy.as_deref().is_none_or(|d| d == r));
        // valeurs réelles pour les blancs ___ des réponses (cap, calage, carburant, vitesses notées…)
        let ab = raw.g("autobrake").round() as i64;
        let fill = checklist::Fill {
            hdg: Some(raw.hdg_mag), baro_inhg: Some(raw.g("baro_inhg")), hpa: self.lang == "fr", fuel_kg: Some(raw.g("fuel_kg")),
            mcp_alt: Some(raw.g("ap_alt_dial")),
            autobrake: Some(match ab { 0 => "RTO".to_string(), 1 => "OFF".to_string(), n if n >= 6 => "MAX".to_string(), n => format!("{}", n - 1) }),
            v1: self.v1, vr: self.coach.as_ref().and_then(|c| c.vr), v2: self.coach.as_ref().and_then(|c| c.v2),
        };
        let Some(c) = self.checklists.as_mut() else { return };
        c.fill = fill;
        let mut outs = c.tick(raw, squawk.as_deref(), busy);
        if self.last_reminder_check.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.last_reminder_check = Some(Instant::now());
            let cleared = self.tracker.clr.lineup || self.tracker.clr.takeoff;
            outs.extend(c.reminders(&self.tracker, raw, cleared, at_holding));
        }
        // élément en cours et réponse attendue sur le bandeau X-Plane
        let item = c.banner_item();
        self.banner.checklist(item);
        self.checklist_out(outs);
    }

    /// Lance ou arrête le repoussage avec l'addon choisi (BetterPushback, X-Plane...).
    fn pushback(&mut self, start: bool) {
        let cmd = if start { self.pushback_cmd.clone() } else { self.pushback_stop_cmd.clone() };
        if cmd.is_empty() || !config::valid_xp_path(&cmd) {
            self.copilot_say(if start { "Aucun système de repoussage choisi : voir Configuration, Copilote." }
                             else { "Je n'ai pas de commande pour arrêter le repoussage : arrête-le toi-même." });
            return;
        }
        self.xp.command(&cmd);
        if start { self.pushback_sent = true; }
        self.copilot_say(if start { "Repoussage lancé : desserre le frein de parking." } else { "Repoussage arrêté : serre le frein de parking." });
    }

    /// Repoussage automatique dès que le Sol l'approuve (si un système est choisi).
    fn pushback_tick(&mut self) {
        if self.pushback_sent || self.pushback_cmd.is_empty() || self.tracker.been_airborne || !self.tracker.clr.pushback || self.tracker.clr.taxi { return; }
        if self.tracker.s.as_ref().is_some_and(|s| s.on_ground && s.gs_kt < 1.0) && self.radio_queue.is_empty() && !web::is_thinking() {
            self.pushback(true);
        }
    }

    /// Test d'une action depuis la page (Configuration → Copilote).
    fn copilot_test(&mut self, id: &str) {
        // un test à la fois : sinon « allumé » est jugé après « éteint » et paraît raté
        if self.pending.iter().any(|p| p.label.starts_with("TEST ")) {
            if self.test_queue.len() < 40 { self.test_queue.push_back(id.to_string()); }
            return;
        }
        let (Some(a), Some(raw)) = (copilot::find(id), self.last_raw.clone()) else {
            log("COPILOTE", "test impossible : X-Plane n'est pas connecté");
            return;
        };
        // valeurs d'essai pour les réglages ; elles changent le réglage de l'avion
        let v = match a.id {
            "com1" => Some(122.8), "nav1" => Some(110.3), "nav1_course" => Some(90.0), "transpondeur" => Some(1234.0),
            "altitude_pa" => Some(5000.0), "cap_pa" => Some(90.0), "vitesse_pa" => Some(200.0), "volets_position" => Some(5.0), _ => None,
        };
        match copilot::execute(&self.xp, &raw, a, v, Some(1), &self.custom_cmds) {
            Ok(mut p) => { p.label = format!("TEST {}", p.label); self.pending.push(p); log("COPILOTE", &format!("test : {}…", a.label)); }
            Err(e) => { log("COPILOTE", &format!("test « {} » : {e}", a.label)); }
        }
    }

    /// Vérifie que l'avion a bien réagi aux actions du copilote.
    fn check_pending(&mut self, raw: &xplane::Raw) {
        let (due, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending).into_iter().partition(|p| p.due());
        self.pending = keep;
        for p in due {
            let ok = p.ok(raw);
            self.copilot_tests.insert(p.id.to_string(), ok);
            if p.label.starts_with("TEST ") {
                log("COPILOTE", &format!("{} {}", if ok { "✓" } else { "✗" }, p.label.trim_start_matches("TEST ")));
                // test d'un réglage : on remet la valeur d'avant (fréquence, code, pilote automatique)
                if let Some((path, v)) = p.restore { self.xp.set_dataref(path, v as f32); }
                if let Some(next) = self.test_queue.pop_front() { self.copilot_test(&next); }
            } else if !ok {
                self.copilot_say(&format!("Attention, « {} » n'a pas pris : fais-le toi-même.", p.label));
                log("COPILOTE", "(cet avion n'accepte peut-être pas cette commande : teste-la dans Configuration → Copilote)");
            }
        }
    }

    /// Réponse courte « oui » à la dernière question du copilote (moins d'une minute) : la question, sans « ? ».
    fn yes_to_copilot_question(&self, text: &str) -> Option<String> {
        let low = text.to_lowercase();
        let toks: Vec<&str> = low.split(|c: char| !c.is_alphanumeric() && c != 'é').filter(|t| !t.is_empty()).collect();
        let yes = ["oui", "ok", "okay", "affirmatif", "confirmatif", "ouais", "vas-y", "vas", "y", "d'accord", "accord", "fais", "le",
                   "volontiers", "allez", "go", "l", "positif"];
        if toks.is_empty() || toks.len() > 4 || !toks.iter().all(|t| yes.contains(t)) { return None; }
        let last = self.last_copilot.borrow();
        let (m, t) = last.as_ref()?;
        if t.elapsed() > Duration::from_secs(60) || !m.trim_end().ends_with('?') || m.to_lowercase().contains("checklist") { return None; }
        // la question seule (dernière phrase), sans le point d'interrogation
        let q = m.trim_end().trim_end_matches('?').trim();
        let q = q.rsplit(['.', ';', ':']).next().unwrap_or(q).trim();
        Some(q.to_string())
    }

    fn copilot_say(&self, msg: &str) {
        if self.copilot_quiet {
            log("COPILOTE", &format!("(en silence) {msg}"));
            return;
        }
        // la même phrase il y a quelques secondes : pas de doublon
        if self.last_copilot.borrow().as_ref().is_some_and(|(m, t)| m == msg && t.elapsed() < Duration::from_secs(8)) { return; }
        *self.last_copilot.borrow_mut() = Some((msg.to_string(), Instant::now()));
        log("COPILOTE", msg);
        if let Some(v) = &self.voices {
            v.say(voice::Utterance { text: msg.into(), voice: self.plan.copilot.clone(), radio: false, gain: 1.0 });
        }
    }

    /// Le chef de cabine répond (annonce demandée par le commandant).
    /// Le commandant parle directement à la cabine (bouton « Cabine ») : Hina répond selon le moment du vol.
    fn cabin_talk(&mut self, text: &str) {
        if text.is_empty() { return; }
        log("INTERPHONE", &format!("Cabine : {text}"));
        let low = text.to_lowercase();
        let on_ground = self.tracker.s.as_ref().is_none_or(|s| s.on_ground);
        let question = low.contains('?') || ["état", "prête", "prêt", "information", "où en", "c'est bon", "tout va"].iter().any(|k| low.contains(k));
        let reply = if question {
            match (self.tracker.been_airborne, on_ground) {
                (false, true) => "Commandant, cabine prête : portes fermées, toboggans armés, passagers attachés.",
                (true, false) => "Commandant, cabine parée pour l'atterrissage, tout le monde est attaché.",
                (true, true) => "Commandant, on prépare le débarquement, tout va bien en cabine.",
                (false, false) => "Commandant, tout va bien en cabine.",
            }
        } else if low.contains("décollage") || low.contains("décoller") {
            "Bien reçu, commandant : PNC assis pour le décollage."
        } else if low.contains("atterrissage") || low.contains("atterrir") {
            "Bien reçu, commandant : cabine préparée pour l'atterrissage."
        } else if low.contains("turbulence") {
            "Bien reçu, commandant : service arrêté, tout le monde s'attache."
        } else if low.contains("porte") || low.contains("désarm") || low.contains("armez") {
            "Bien reçu, commandant, c'est fait pour les portes."
        } else { "Bien reçu, commandant, c'est fait." };
        self.pnc_say(reply);
    }

    fn pnc_say(&self, msg: &str) {
        log("PNC", &format!("{} : {msg}", self.cabin_name));
        if let Some(v) = &self.voices {
            v.say(voice::Utterance { text: msg.into(), voice: self.plan.cabin.clone(), radio: false, gain: 1.0 });
        }
    }

    /// Consignes du commandant encore valables (10 minutes, ou jusqu'à ce qu'il en change).
    fn active_orders(&mut self) -> Vec<(String, String)> {
        self.captain_orders.retain(|(_, _, t)| t.elapsed() < Duration::from_secs(600));
        self.captain_orders.iter().map(|(a, b, _)| (a.clone(), b.clone())).collect()
    }

    /// Réponse du commandant quand le contrôle contredit sa consigne : « collationne » ou « négocie ».
    fn confirm_reply(&mut self, text: &str) -> bool {
        let Some((readback, kind, ask, at)) = self.pending_confirm.clone() else { return false };
        if at.elapsed() > Duration::from_secs(120) { self.pending_confirm = None; return false; }
        let low = text.to_lowercase();
        let toks: Vec<&str> = low.split(|c: char| !c.is_alphanumeric() && c != 'é').filter(|t| !t.is_empty()).collect();
        let has = |w: &[&str]| toks.iter().any(|t| w.iter().any(|k| t.starts_with(k)));
        if has(&["collationn", "accept", "oui", "ok", "accord", "affirm"]) && !has(&["négoci", "non", "négatif", "refus"]) {
            self.pending_confirm = None;
            self.captain_orders.clear();
            log("INTERPHONE", &format!("Copilote : {text}"));
            self.copilot_say("Je collationne.");
            self.radio_queue.push_back((Instant::now(), RadioStep::Say(readback)));
            return true;
        }
        if has(&["négoci", "non", "négatif", "refus", "demande", "garde"]) {
            self.pending_confirm = None;
            log("INTERPHONE", &format!("Copilote : {text}"));
            self.copilot_say("Je demande au contrôle.");
            self.negotiated_at = Some(Instant::now());
            self.copilot_custom_call(&kind, &ask, true);
            return true;
        }
        false
    }

    /// Annonces du chef de cabine et trafic fictif.
    fn crew_tick(&mut self, raw: &xplane::Raw) {
        if let Some(c) = self.cabin.as_mut() {
            // au poste : arrêté, frein de parc serré ou moteurs coupés
            let parked = self.tracker.s.as_ref().is_some_and(|s| s.on_ground && s.gs_kt < 0.5 && (raw.g("park_brake") > 0.5 || !s.engines));
            if let Some(msg) = c.update(&self.tracker, raw.g("gear_down") > 0.5, parked) {
                // deux PNC : le second (fond de cabine) annonce « cabine parée » ; Hina, chef de cabine, le reste
                let second = msg.contains("cabine parée");
                let (name, spec) = if second { (self.cabin_name2.clone(), self.plan.cabin2.clone()) }
                                   else { (self.cabin_name.clone(), self.plan.cabin.clone()) };
                log("PNC", &format!("{name} : {msg}"));
                if let Some(v) = &self.voices {
                    v.say(voice::Utterance { text: msg.into(), voice: spec, radio: false, gain: 1.0 });
                }
            }
        }
        let Some(st) = resolve_station(&self.tracker, true).filter(|s| s.kind != "ATIS") else { return };
        let quiet = mic::STATE.load(std::sync::atomic::Ordering::SeqCst) != 0 || web::is_thinking()
            || self.voices.as_ref().is_some_and(|v| v.busy.load(std::sync::atomic::Ordering::SeqCst));
        let us = st.icao.starts_with('K') || st.icao.starts_with('P');
        let rwy = self.tracker.clr.runway.clone().or_else(|| self.airport_for(&st)
            .and_then(|a| a.preferred_runway(None, self.fp.origin_rwy.as_deref())));
        // le pilote occupe la piste : en finale, aligné, au décollage ou à l'atterrissage
        let runway_busy = self.tracker.s.as_ref().is_some_and(|s| {
            matches!(self.tracker.phase, tracker::Phase::TakeoffRoll | tracker::Phase::LandingRoll)
                || (s.on_ground && s.runway.is_some())
                || (self.tracker.phase == tracker::Phase::Approach && s.dist_dest_nm.is_some_and(|d| d < 15.0))
                || self.tracker.clr.lineup && !self.tracker.been_airborne
        });
        let Some(t) = self.traffic.as_mut() else { return };
        let Some(c) = t.update(&st.kind, us, rwy.as_deref(), quiet, runway_busy) else { return };
        log("TRAFIC", &format!("{} → {}", station_label(&st.kind, &self.lang), c.atc));
        log("TRAFIC", &c.pilot);
        if let Some(v) = &self.voices {
            let atc_voice = self.plan.for_station(&st.kind);
            let pv = self.plan.pilot_voice(&atc_voice, &c.callsign);
            let g = self.atc_gain();
            v.say(voice::Utterance { text: c.atc, voice: atc_voice, radio: true, gain: g });
            v.say(voice::Utterance { text: c.pilot, voice: pv, radio: true, gain: g });
        }
    }

    fn instructor_question(&mut self, q: &str) {
        self.instructor_question_as(q, q);
    }

    /// `shown` : ce qui s'affiche ; `q` : ce qui est envoyé à l'instructeur (avec précisions éventuelles).
    fn instructor_question_as(&mut self, shown: &str, q: &str) {
        log("QUESTION", shown);
        // pause / reprise à la voix : « Instructeur, tais-toi », « reprends »
        let low = q.to_lowercase();
        let short = low.split_whitespace().count() <= 4;
        let pause = ["tais-toi", "tais toi", "arrête de parler", "arrête-toi de parler", "silence", "chut"].iter().any(|k| low.contains(k))
            || (short && ["pause", "stop"].iter().any(|k| low.contains(k)));
        let resume = ["reprends", "reprise", "tu peux parler", "tu peux reprendre", "reviens"].iter().any(|k| low.contains(k));
        if pause && !resume { self.set_coach_pause(true); return; }
        if resume && low.split_whitespace().count() <= 6 { self.set_coach_pause(false); return; }
        let hint = self.planned_runway();
        let step = sequence::next(&self.tracker);
        let station_freq = self.apt_for(step.station()).and_then(|a| a.freq_of(&[step.station()]));
        let cl = self.checklists.as_ref().map(|c| c.for_coach());
        let meteo = self.meteo_info();
        // contraintes en vigueur (SID, STAR, approche) et résultats au passage des points
        let active = self.active_constraints();
        let proc_c = self.current_procedure().map(|x| x.0.name).or_else(|| (!active.is_empty()).then(String::new)).map(|name| {
            let mut t = format!("{name} : {}", active.iter().map(|k| k.text()).collect::<Vec<_>>().join(" ; "));
            if !self.fix_results.is_empty() { t += &format!(" — passages : {}", serde_json::to_string(&self.fix_results).unwrap_or_default()); }
            t
        });
        // où en est la radio (pour ne pas renvoyer le pilote vers un contrôleur qu'il a déjà)
        let st = resolve_station(&self.tracker, true);
        let contact = st.as_ref().is_some_and(|s| self.last_atc.as_ref().is_some_and(|(k, _)| *k == s.kind)
            && self.last_atc_at.is_some_and(|t| t.elapsed() < Duration::from_secs(1200)));
        let radio_now = json!({
            "station_ecoutee": st.as_ref().map(|s| format!("{} {:.3}", station_label(&s.kind, &self.lang), s.mhz)),
            "contact_etabli_avec_cette_station": contact,
            "dernier_message_atc": self.last_atc.as_ref().map(|(k, t)| format!("{} : {t}", station_label(k, &self.lang))),
            "il_y_a_s": self.last_atc_at.map(|t| t.elapsed().as_secs()),
            "copilote_a_la_radio": self.duties.radio || self.copilot_on_air,
            // autorisations en cours : un « alignez-vous et attendez » suivi d'un « autorisé décollage » est normal
            "autorisations_en_cours": {
                "alignement": self.tracker.clr.lineup, "decollage": self.tracker.clr.takeoff,
                "approche": self.tracker.clr.approach, "atterrissage": self.tracker.clr.landing,
                "altitude_ft": self.tracker.clr.altitude_ft, "piste": self.current_rwy(),
            },
            "derniers_messages": self.history_tail(6),
        });
        let icao = if self.tracker.been_airborne { self.fp.destination.clone() } else { self.fp.origin.clone() };
        if let Some(c) = self.coach.as_mut() {
            c.radio_now = radio_now;
            c.transition_ft = transition_alt(&icao);
            c.procedure = proc_c;
            c.checklists = cl;
            c.meteo = Some(meteo);
            c.runway_hint = hint;
            c.next_step = Some(format!("{}{}", step.label(), station_freq.map(|f| format!(" ({f:.3})")).unwrap_or_default()));
        }
        let (Some(c), Some(r)) = (self.coach.as_mut(), self.last_raw.as_ref()) else {
            log("INSTRUCTEUR", "(indisponible : instructeur désactivé ou X-Plane pas encore connecté)");
            return;
        };
        web::set_thinking(true);
        let res = c.ask(q, r, &self.tracker);
        web::set_thinking(false);
        match res {
            Ok(a) => { log("INSTRUCTEUR", &a); self.instructor_voice(&a); }
            Err(e) => log("Erreur IA", &e),
        }
    }

    fn set_coach_pause(&mut self, on: bool) {
        self.coach_paused = on;
        let msg = if on { "En pause. Je garde mes remarques pour le débriefing." } else { "Je reprends." };
        log("INSTRUCTEUR", msg);
        self.instructor_voice(msg);
    }

    /// Piste autorisée par l'ATC, sinon piste en service de l'aéroport où l'on va.
    /// Piste autorisée si elle est sur l'aéroport où l'on va (départ au sol, destination une fois en l'air).
    fn current_rwy(&self) -> Option<String> {
        let a = if self.tracker.been_airborne { self.tracker.dest.as_ref() } else { self.tracker.origin.as_ref() }?;
        self.tracker.clr.runway.clone().filter(|r| a.runway_ends().iter().any(|e| e.name == *r))
    }

    fn planned_runway(&mut self) -> Option<String> {
        let a = if self.tracker.been_airborne { self.tracker.dest.clone() } else { self.tracker.origin.clone() }?;
        // piste autorisée, seulement si elle est bien sur cet aéroport : la piste du décollage ne sert pas à
        // l'arrivée (« établi ILS piste 25L » à Paris, 19/12 22:24:23)
        if let Some(r) = self.tracker.clr.runway.clone().filter(|r| a.runway_ends().iter().any(|e| e.name == *r)) {
            return Some(r);
        }
        self.active_runway_for(&a)
    }

    /// Piste en service : piste prévue imposée, sinon la mieux placée face au vent.
    fn active_runway_for(&mut self, a: &Airport) -> Option<String> {
        let metar = self.metars.get(&a.icao);
        let planned = if Some(&a.icao) == self.tracker.dest.as_ref().map(|d| &d.icao) {
            self.fp.destination_rwy.clone() } else { self.fp.origin_rwy.clone() };
        let wind = metar.as_deref().and_then(briefing::parse_wind);
        let planned_rwy = planned.as_deref().filter(|p| !p.is_empty());
        let forced = planned_rwy.filter(|p| self.force_rwy && a.runway_ends().iter().any(|e| e.name == *p));
        forced.map(String::from).or_else(|| a.preferred_runway(wind, planned_rwy))
    }

    /// L'instructeur parle (voix claire), si l'option est cochée et que COM1 n'est pas sur l'ATIS.
    fn instructor_voice(&self, msg: &str) {
        if self.coach_speaks && !self.on_atis() {
            if let Some(v) = &self.voices {
                v.say(voice::Utterance { text: msg.into(), voice: self.plan.instructor.clone(), radio: false, gain: 1.0 });
            }
        }
    }

    /// Message spontané de l'instructeur. En pause : seuls les messages de sécurité s'affichent (sans voix).
    fn instructor_say(&mut self, msg: &str) {
        let critical = msg.contains("NON stabilisé") || msg.contains("REMISE DE GAZ") || msg.contains("LOC capté mais") || msg.contains("NAV1 reçoit");
        if self.coach_paused {
            if critical { log("INSTRUCTEUR", msg); }
            return;
        }
        log("INSTRUCTEUR", msg);
        if self.coach_speaks && !self.on_atis() {
            if let Some(v) = &self.voices {
                v.say(voice::Utterance { text: msg.into(), voice: self.plan.instructor.clone(), radio: false, gain: 1.0 });
            }
        }
    }

    fn command(&mut self, text: &str) -> bool {
        let mut it = text.split_whitespace();
        match (it.next().unwrap_or(""), it.next()) {
            ("/q" | "/quit", _) => return false,
            ("/reload", _) => { self.reload = true; return false; }
            ("/marquage", _) => { self.dock_calibrate(true); }
            ("/nouveau-vol", _) => { self.new_flight = true; return false; }
            ("/etat", _) => {
                println!("{}", serde_json::to_string_pretty(&self.tracker.summary()).unwrap());
                println!("{}", serde_json::to_string_pretty(&self.tracker.clr).unwrap());
            }
            ("/freq", Some(f)) => match f.replace(',', ".").parse::<f64>() {
                Ok(mhz) => {
                    self.xp.set_dataref(COM1_DATAREF, (mhz * 1000.0).round() as f32);
                    log("radio", &format!("COM1 -> {mhz:.3}"));
                    if self.duties.radio { self.pilot_tuned_at = Some(Instant::now()); self.last_com1 = mhz; }
                }
                Err(_) => println!("Fréquence invalide"),
            },
            ("/copilote-test", Some(id)) => { let id = id.to_string(); self.copilot_test(&id); }
            ("/repoussage-test", _) => { self.pushback(true); }
            ("/checklist", Some(id)) => {
                let name = id.replace('_', " ");
                // visible dans le journal : une liste lancée d'un bouton de la page (pas par le copilote)
                log("PILOTE", &format!("(bouton de la page) {name} checklist"));
                self.checklist_command(&format!("{name} checklist"));
            }
            ("/plan-roulage", _) => { self.banner.toggle_map(); }
            ("/checklist-coche", _) => {
                if let Some(n) = self.checklists.as_mut().and_then(|c| c.tick_item()) { log("PILOTE", &format!("(check-list, bouton ✓ Coché) {n}")); }
            }
            ("/checklist-stop", _) => { if let Some(c) = self.checklists.as_mut() { c.stop(); } }
            ("/checklist-reprise", _) => { self.checklist_command("reprends la checklist"); }
            ("/bandeau-installer", _) => {
                match banner::install_script(&self.xplane_path) {
                    Ok(p) => log("Bandeau", &format!("script installé : {}. Dans X-Plane : Plugins → FlyWithLua → Reload all Lua script files, puis FlyWithLua Macros → « ATC IA : bandeau ».", p.display())),
                    Err(e) => log("Bandeau", &e),
                }
                // le script de liaison va avec : il sert dès que la liaison FlyWithLua est choisie
                if let Ok(true) = xplane::install_link_script(&self.xplane_path) {
                    log("X-Plane", "script de liaison FlyWithLua installé (atc_ia_liaison.lua).");
                }
            }
            ("/repoussage-stop", _) => { self.pushback(false); }
            ("/instructeur-pause", _) => self.set_coach_pause(true),
            ("/instructeur-reprise", _) => self.set_coach_pause(false),
            ("/instructeur-voix", Some(v)) => {
                self.coach_speaks = v == "on";
                log("INSTRUCTEUR", if self.coach_speaks { "Je parle à voix haute." } else { "Je t'écris seulement." });
            }
            ("/repeter", _) => match self.last_atc.clone() {
                Some((kind, say)) => {
                    log("radio", &format!("🔁 {} : {say}", station_label(&kind, &self.lang)));
                    self.speak_atc(&kind, &say);
                }
                None => log("radio", "(aucun message ATC à répéter)"),
            },
            ("/vapp", Some(v)) => match (v.parse::<f64>(), self.coach.as_mut()) {
                (Ok(v), Some(c)) => { c.vapp = Some(v); log("INSTRUCTEUR", &format!("Vapp {v:.0} kt notée.")); }
                _ => println!("Usage : /vapp 150"),
            },
            ("/debrief", _) => {
                // un débriefing existe déjà pour ce vol : on le réaffiche (pas un deuxième, avec une autre note)
                if let Some(d) = self.last_debrief.clone() {
                    log("DÉBRIEFING", &format!("(rappel du débriefing du vol)\n{d}"));
                    return true;
                }
                let res = match (self.coach.as_mut(), self.last_raw.as_ref()) {
                    (Some(c), Some(r)) => Some(c.debrief(r, &self.tracker)),
                    _ => None,
                };
                match res {
                    Some(Ok(d)) => { log("DÉBRIEFING", &d); self.instructor_voice(&d); self.last_debrief = Some(d); }
                    Some(Err(e)) => log("Erreur IA", &e),
                    None => println!("Instructeur indisponible"),
                }
            }
            ("/instructeur", _) => if let Some(c) = &self.coach { println!("{}", c.summary_line()) },
            _ => println!("Commandes :\n  ? ta question     poser une question à l'instructeur (ex. ? pourquoi je quitte l'ILS)\n  \
                /vapp 150        indiquer ta vitesse d'approche\n  /debrief         débriefing de la dernière approche\n  \
                /etat            état du vol\n  /freq 121.800    régler COM1\n  /q               quitter"),
        }
        true
    }

    /// État du vol pour la page web.
    fn status(&self, connected: bool) -> Value {
        let s = self.tracker.s.as_ref();
        let st = if s.is_some() { resolve_station(&self.tracker, self.strict) } else { None };
        // 3.6.8 : comme en vrai, on ne montre que les fréquences utiles là où est l'avion ("real": true) ;
        // la page peut quand même tout afficher (case « Toutes »).
        let mut freqs = vec![];
        let ph = self.tracker.phase;
        let dep_icao = self.tracker.origin.as_ref().map(|a| a.icao.clone());
        let dest_icao = self.tracker.dest.as_ref().map(|a| a.icao.clone());
        let com1 = s.map(|s| s.com1_mhz).unwrap_or(0.0);
        let next_f = self.tracker.clr.next_frequency;
        let same = |a: f64, b: f64| (a - b).abs() < 0.004;
        for a in self.airports() {
            let is_dest = dest_icao.as_deref() == Some(a.icao.as_str());
            let is_dep = dep_icao.as_deref() == Some(a.icao.as_str());
            let dist = s.and_then(|s| if is_dep { s.dist_origin_nm } else if is_dest { s.dist_dest_nm } else { None });
            let mut seen: Vec<f64> = vec![];
            // la Tour avant le Sol et le Prévol : à Brest, ils partagent 120.100 et c'est la Tour qui s'affiche
            for kind in ["ATIS", "TWR", "GND", "DEL", "DEP", "APP"] {
                if let Some(f) = a.freqs.get(kind).and_then(|v| v.first()) {
                    if seen.iter().any(|x| (x - f.mhz).abs() < 0.004) { continue; }
                    seen.push(f.mhz);
                    let real = match s {
                        None => true,
                        Some(st) if st.on_ground => {
                            // au sol : l'aéroport où l'on est réellement (le plus proche, à moins de 10 NM)
                            let other = if is_dep { st.dist_dest_nm } else { st.dist_origin_nm };
                            dist.is_some_and(|d| d < 10.0 && other.is_none_or(|o| d <= o))
                        }
                        Some(_) => {
                            same(f.mhz, com1) || next_f.is_some_and(|n| same(f.mhz, n))
                                || (is_dep && kind == "DEP" && matches!(ph, tracker::Phase::Departure) && dist.is_some_and(|d| d < 60.0))
                                || (is_dest && ["ATIS", "APP", "TWR"].contains(&kind)
                                    && (matches!(ph, tracker::Phase::Approach) || dist.is_some_and(|d| d < 50.0)))
                        }
                    };
                    freqs.push(json!({ "icao": a.icao, "kind": kind, "label": station_label(kind, &self.lang), "mhz": f.mhz, "real": real }));
                }
            }
        }
        // en route : le Contrôle (fréquence fictive) quand on y est ou qu'on vient de nous la donner
        if let (Some(st), Some(d)) = (s, &dest_icao) {
            let ctr = self.ctr_freq();
            if !st.on_ground && (same(com1, ctr) || next_f.is_some_and(|n| same(n, ctr))) {
                freqs.push(json!({ "icao": d, "kind": "CTR", "label": station_label("CTR", &self.lang), "mhz": ctr, "real": true }));
            }
        }
        // avion qui n'est pas à l'aéroport de départ du plan (ex. posé à la destination)
        let plan_warning = s.filter(|st| st.on_ground && !self.tracker.been_airborne).and_then(|st| {
            let o = st.dist_origin_nm?;
            if o < 10.0 { return None; }
            let at_dest = st.dist_dest_nm.is_some_and(|d| d < 10.0);
            Some(if at_dest {
                format!("L'avion est à {} : c'est la destination du plan. Inverse départ et destination, ou importe le nouveau plan SimBrief.",
                    dest_icao.clone().unwrap_or_default())
            } else {
                format!("L'avion est à {o:.0} NM de {} (départ du plan) : vérifie le plan de vol ou importe-le depuis SimBrief.",
                    dep_icao.clone().unwrap_or_default())
            })
        });
        json!({
            "session": true,
            "connected": connected,
            "callsign": self.fp.callsign_spoken,
            "callsign_icao": self.fp.callsign_icao,
            "aircraft": self.fp.aircraft,
            "origin": self.fp.origin, "destination": self.fp.destination,
            "origin_found": self.tracker.origin.is_some(), "destination_found": self.tracker.dest.is_some(),
            "provider": self.provider,
            "lang": self.lang,
            "com1": s.map(|s| s.com1_mhz),
            "station": st.map(|st| json!({ "kind": st.kind, "icao": st.icao, "label": station_label(&st.kind, &self.lang) })),
            "xpdr": s.map(|s| s.xpdr.clone()),
            "phase": format!("{:?}", self.tracker.phase),
            "flight": self.tracker.summary(),
            "clearances": serde_json::to_value(&self.tracker.clr).unwrap_or_default(),
            "incidents": self.tracker.open_incidents(),
            "freqs": freqs,
            "plan_warning": plan_warning,
            "vapp": self.coach.as_ref().and_then(|c| c.vapp),
            "instructor": self.coach.is_some(),
            "coach": self.coach.as_ref().map(|c| c.summary_line()),
            "radio": self.radio.summary(),
            "cost": stats::cost(&self.model),
            "usage": stats::usage(),
            "history": self.history.iter().rev().take(8).collect::<Vec<_>>(),
            "prompter_mode": self.prompter_mode,
            "taxi": self.taxi_status,
            "copilot": self.copilot.is_some(),
            "coach_paused": self.coach_paused,
            "duties": self.duties.names(),
            "checklists": self.checklists.as_ref().map(|c| c.status()),
            "coach_speaks": self.coach_speaks,
            "copilot_tests": self.copilot_tests,
        })
    }

    /// État du vol à garder quand la configuration est enregistrée en cours de vol.
    fn carry(&mut self) -> Carry {
        Carry {
            origin: self.fp.origin.clone(), destination: self.fp.destination.clone(),
            tracker: std::mem::replace(&mut self.tracker, tracker::Tracker::new(None, None)),
            radio: self.radio.clone(), flight_saved: self.flight_saved, last_atc: self.last_atc.clone(),
            last_atc_kind: self.last_atc_kind.clone(), atis_letter: self.atis_letter.clone(),
            coach_paused: self.coach_paused, squawk: self.squawk.clone(),
            duties: self.duties.names().iter().map(|d| d.to_string()).collect(),
            vapp: self.coach.as_ref().and_then(|c| c.vapp), cabin: self.cabin.take(), pushback_sent: self.pushback_sent,
            checklists: self.checklists.take(),
        }
    }

    /// Reprend l'état du vol précédent si c'est le même trajet (même départ et même destination).
    fn restore_from(&mut self, old: Carry) {
        if old.origin != self.fp.origin || old.destination != self.fp.destination { return; }
        self.tracker.take_state(&old.tracker);
        self.radio = old.radio;
        self.flight_saved = old.flight_saved;
        self.last_atc = old.last_atc;
        self.last_atc_kind = old.last_atc_kind;
        self.atis_letter = old.atis_letter;
        self.coach_paused = old.coach_paused;
        self.squawk = old.squawk;
        for d in &old.duties { self.duties.set(d, true); }
        if self.cabin.is_some() && old.cabin.is_some() { self.cabin = old.cabin; }
        self.pushback_sent = old.pushback_sent;
        // check-lists : on garde ce qui est fait, avec les listes (éventuellement modifiées) relues
        if let (Some(new), Some(mut o)) = (self.checklists.as_mut(), old.checklists) {
            o.lists = std::mem::take(&mut new.lists);
            o.read_all = new.read_all;
            *new = o;
        }
        if let Some(c) = self.coach.as_mut() { if c.vapp.is_none() { c.vapp = old.vapp; } }
        log("Configuration", "vol en cours conservé (autorisations, incidents, note radio)");
    }

    /// Enregistre le bilan du vol (une seule fois, s'il y a eu des échanges radio).
    fn save_flight(&mut self) {
        if self.flight_saved || self.radio.messages == 0 { return; }
        self.flight_saved = true;
        let f = stats::Flight {
            date: stats::today(), trajet: format!("{} → {}", self.fp.origin, self.fp.destination),
            radio: self.radio.clone(), incidents: self.tracker.incidents.len(), cout: stats::cost(&self.model),
        };
        match stats::save_flight(f.clone()) {
            Ok(()) => { self.history.push(f); }
            Err(e) => log("Bilan", &format!("historique non enregistré : {e}")),
        }
    }

    /// Diffuse l'ATIS quand le pilote règle la fréquence ATIS.
    fn watch_atis(&mut self) {
        let st = resolve_station(&self.tracker, true);
        let key = st.as_ref().map(|s| (s.kind.clone(), (s.mhz * 1000.0) as i64));
        if key == self.last_station { return; }
        self.last_station = key;
        if let Some(st) = st.filter(|s| s.kind == "ATIS" && self.atis_ia) {
            self.atis_heard.insert(st.icao.clone());
            // heure d'observation lisible (« observation de 19 heures 50 UTC »), pas un nombre que l'IA déforme
            let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let (h, m) = ((secs / 3600) % 24, (secs / 60) % 60 / 10 * 10);
            self.ask(&st, None, Some(&format!("Le pilote vient de régler la fréquence ATIS. Diffuse le message ATIS complet \
                (lettre d'information \"atis.lettre\" du contexte, heure d'observation écrite exactement « observation de {h} heures {m:02} UTC », \
                piste en service, vent, visibilité, nuages, température, QNH), \
                sans indicatif d'avion. Termine par « Annoncez à votre premier contact que vous avez l'information … »."))); 
        }
    }
}

enum Outcome { Quit, Reload, NewFlight }

/// Prépare une session à partir de la configuration.
fn build_app(cfg: &config::Config) -> Result<App, String> {
    let mut fp = cfg.flight.clone();
    if cfg.simbrief.auto_load && !cfg.simbrief.username.is_empty() {
        match briefing::apply_simbrief(&mut fp, &cfg.simbrief.username) {
            Ok(()) => log("SimBrief", &format!("plan chargé : {} -> {}", fp.origin, fp.destination)),
            Err(e) => log("SimBrief", &format!("échec ({e}), plan de la configuration utilisé")),
        }
    }
    if fp.callsign_spoken.trim().is_empty() || fp.origin.is_empty() || fp.destination.is_empty() {
        return Err("indicatif, départ ou destination manquant : remplis l'onglet Configuration".into());
    }
    if cfg.xplane.path.trim().is_empty() {
        return Err("dossier X-Plane non renseigné : remplis l'onglet Configuration".into());
    }

    log("Indicatif", &format!("« {} » à la radio (ATC, copilote, trafic, phrases rapides){}", fp.callsign_spoken.trim(),
        fp.callsign_icao.as_deref().filter(|c| !c.trim().is_empty()).map(|c| format!(" · code OACI {c} (plan de vol)")).unwrap_or_default()));
    if std::path::Path::new(&cfg.xplane.path).join("Resources/plugins/FlyWithLua").is_dir() && !banner::script_installed(&cfg.xplane.path) {
        log("Bandeau", "FlyWithLua est installé : Configuration → X-Plane → « Installer le bandeau dans X-Plane » pour voir les messages ATC dans le simulateur.");
    }
    log("Aéroports", "lecture des données X-Plane (la première fois peut prendre une minute)...");
    let mut origin = airport::load_airport(&fp.origin, &cfg.xplane.path, &data::path("cache").to_string_lossy());
    let mut dest = airport::load_airport(&fp.destination, &cfg.xplane.path, &data::path("cache").to_string_lossy());
    let mut shared = vec![];
    for a in [origin.as_mut(), dest.as_mut()].into_iter().flatten() {
        let added = airport::fill_missing_roles(a);
        if !added.is_empty() { shared.push(format!("{} : {}", a.icao, added.join(", "))); }
    }
    let same = fp.origin == fp.destination;
    for (icao, a) in [(&fp.origin, &origin), (&fp.destination, &dest)].into_iter().take(if same { 1 } else { 2 }) {
        match a {
            Some(a) => {
                let fq: Vec<String> = a.freqs.iter().filter_map(|(k, v)| v.first().map(|f| format!("{k} {:.3}", f.mhz))).collect();
                log("Aéroports", &format!("{icao} {} : {} piste(s) ; {}", a.name, a.runways.len(),
                    if fq.is_empty() { "aucune fréquence".into() } else { fq.join(", ") }));
            }
            None => log("Aéroports", &format!("{icao} introuvable dans apt.dat — vérifie le dossier X-Plane")),
        }
    }
    if !shared.is_empty() {
        log("Aéroports", &format!("positions sans fréquence propre, assurées par un autre poste du même aéroport : {}", shared.join(" ; ")));
    }

    let brain = Brain::new(cfg.llm.clone(), &fp.callsign_spoken, &cfg.atc.language)?;
    let xp = match xplane::link_mode(&cfg.xplane.link) {
        "flywithlua" => {
            match xplane::install_link_script(&cfg.xplane.path) {
                Ok(true) => log("X-Plane", "script de liaison FlyWithLua installé ou mis à jour. Si X-Plane est déjà lancé : Plugins → FlyWithLua → Reload all Lua script files."),
                Ok(false) => {}
                Err(e) => log("X-Plane", &format!("{e}. Installe FlyWithLua NG, ou choisis la liaison « UDP » dans Configuration → X-Plane.")),
            }
            log("X-Plane", &format!("X-Plane {} ({}) — liaison par FlyWithLua (fichiers du dossier Output d'X-Plane), sans le réseau UDP",
                airport::xplane_version(std::path::Path::new(&cfg.xplane.path)), cfg.xplane.path));
            xplane::XPlane::new_lua(&cfg.xplane.path).map_err(|e| format!("liaison FlyWithLua : {e}"))?
        }
        _ => {
            log("X-Plane", &format!("liaison réseau UDP ({}:{})", cfg.xplane.host, cfg.xplane.port));
            xplane::XPlane::new(&cfg.xplane.host, cfg.xplane.port).map_err(|e| format!("réseau : {e}"))?
        }
    };
    let mut plan = voice::VoicePlan::build(&cfg.voice, &cfg.atc.language, &voice::options(&web::windows_voices()));
    voice::set_radio_noise(cfg.voice.radio_noise);
    if cfg.voice.tts_enabled && cfg.voice.engine.trim().eq_ignore_ascii_case("voicestudio") {
        // VoiceStudio fermé : ATC IA le lance et attend qu'il soit prêt (3.6.5)
        if let Err(e) = voicestudio::ensure_running(&cfg.voice.voicestudio, log) { log("Voix", &e); }
        match voicestudio::connect(&cfg.voice.voicestudio) {
            Ok(n) => {
                // le modèle se charge sur la carte graphique à la première phrase : on la fait tout de suite
                voicestudio::warm_up(log);
                let us = [&cfg.flight.origin, &cfg.flight.destination].iter().any(|a| a.starts_with('K') || a.starts_with('P'));
                let missing = plan.apply_voicestudio(&cfg.voice.voicestudio, &cfg.atc.language, us, &voicestudio::has);
                log("Voix", &format!("VoiceStudio OK ({n} voix) : Prévol {}, Sol {}, Tour {}, Approche {}, copilote {}, PNC {} et {}",
                    plan.for_station("DEL").name, plan.for_station("GND").name, plan.for_station("TWR").name,
                    plan.for_station("APP").name, plan.copilot.name, plan.cabin.name, plan.cabin2.name));
                if !missing.is_empty() {
                    log("Voix", &format!("absentes de VoiceStudio (Piper à leur place) : {}", missing.join(", ")));
                }
            }
            Err(e) => log("Voix", &format!("VoiceStudio absent → Piper ({e})")),
        }
    }
    // voix Piper de l'instructeur introuvable : on le dit tout de suite (instructeur muet, 01/01)
    if cfg.voice.tts_enabled && plan.instructor.engine == "piper" {
        if !piper::engine_installed() {
            log("Voix", &format!("Piper absent ({}) : l'instructeur ne pourra pas parler. Réinstalle Piper (Réglages → Voix) \
                ou donne-lui une voix VoiceStudio (voice → voicestudio → instructor dans config.yaml).", piper::exe_path().display()));
        } else if piper::model_path(&plan.instructor.name).is_none() {
            log("Voix", &format!("voix Piper « {} » de l'instructeur introuvable : installe-la (Réglages → Voix) \
                ou donne-lui une voix VoiceStudio (voice → voicestudio → instructor).", plan.instructor.name));
        }
    }
    if cfg.voice.tts_enabled {
        log("Voix", &format!("ATC : {} (Sol : {}, Tour : {}) · instructeur : {}{}",
            plan.for_station("DEL").key(), plan.for_station("GND").key(), plan.for_station("TWR").key(), plan.instructor.key(),
            if cfg.voice.radio_effect { " · effet radio" } else { "" }));
    }

    let coach = if cfg.instructor.enabled {
        let mut ils = vec![];
        for a in [&origin, &dest].into_iter().flatten() {
            if ils.iter().any(|(i, _): &(String, Vec<airport::Ils>)| *i == a.icao) { continue; }
            let v = airport::load_ils(&a.icao, &cfg.xplane.path, &data::path("cache").to_string_lossy());
            log("Instructeur", &format!("{} : {} ILS trouvé(s){}", a.icao, v.len(),
                if v.is_empty() { String::new() } else {
                    format!(" ({})", v.iter().map(|i| format!("{} {:.2}", i.runway, i.mhz)).collect::<Vec<_>>().join(", ")) }));
            ils.push((a.icao.clone(), v));
        }
        match coach::Coach::new(cfg.llm.clone(), ils, cfg.instructor.vapp_kt) {
            Ok(mut c) => {
                c.flap_limits = config::parse_flap_limits(&cfg.instructor.flap_limits);
                c.callsign = fp.callsign_spoken.clone();
                Some(c)
            }
            Err(e) => { log("Instructeur", &format!("désactivé : {e}")); None }
        }
    } else { None };

    let copilot = if cfg.crew.copilot {
        match copilot::Copilot::new(cfg.llm.clone()) {
            Ok(c) => Some(c),
            Err(e) => { log("Copilote", &format!("désactivé : {e}")); None }
        }
    } else { None };

    // micro : réglages et vocabulaire attendu (aide Whisper à bien reconnaître)
    {
        let ptt = mic::PttCfg { key: cfg.mic.ptt_key,
            joystick: cfg.mic.joystick.zip(cfg.mic.joystick_button) };
        let ptt_instr = mic::PttCfg { key: cfg.mic.instr_key,
            joystick: cfg.mic.instr_joystick.zip(cfg.mic.instr_joystick_button) };
        let lang = if cfg.atc.language == "fr" { "fr" } else { "auto" };
        // clé DeepSeek : celle de l'IA si l'IA est DeepSeek
        let deepseek = cfg.llm.provider == "openai" && cfg.llm.base_url.contains("deepseek");
        let cloud_key = if deepseek {
            if !cfg.llm.api_key.trim().is_empty() { cfg.llm.api_key.trim().to_string() }
            else { std::env::var(&cfg.llm.api_key_env).unwrap_or_default() }
        } else { String::new() };
        let engine = if cfg.mic.engine == "local" { "local" } else { "deepseek" };
        if cfg.mic.enabled && engine == "deepseek" && cloud_key.is_empty() {
            log("Micro", "reconnaissance DeepSeek choisie, mais l'IA n'utilise pas de clé DeepSeek : choisis DeepSeek \
                         dans « Intelligence artificielle », ou le moteur « Whisper local »");
        }
        if let Some(m) = web::mic_cfg() {
            *m.lock().unwrap() = mic::MicRuntime { ptt, ptt_instr, enabled: cfg.mic.enabled, engine: engine.into(),
                model: cfg.mic.model.clone(), lang: lang.to_string(), cloud_url: cfg.llm.base_url.clone(), cloud_key };
        }
        let mut words: Vec<String> = vec![fp.callsign_spoken.clone(), "Instructeur".into()];
        for a in [&origin, &dest].into_iter().flatten() {
            words.push(a.name.clone());
            words.extend(a.runway_ends().iter().map(|e| format!("piste {}", e.name)));
        }
        words.extend(fp.route.clone().unwrap_or_default().split_whitespace().map(String::from));
        let base = if cfg.atc.language == "fr" {
            "Prévol, Sol, Tour, Départ, Approche, demande clairance, collationne, point d'arrêt, alignement, \
             autorisé décollage, niveau, décimale, transpondeur, QNH, établi ILS, remise de gaz, pieds."
        } else {
            "Delivery, Ground, Tower, Departure, Approach, request clearance, holding point, line up, cleared for takeoff, \
             flight level, decimal, squawk, QNH, established ILS, go around, feet."
        };
        let mut seen = std::collections::HashSet::new();
        words.retain(|w| !w.is_empty() && seen.insert(w.clone()));
        *mic::PROMPT.lock().unwrap() = format!("{}. {base}", words.join(", "));
        if cfg.mic.enabled {
            log("Micro", &format!("reconnaissance : {} · alternat : {}{}{}",
                if engine == "deepseek" { "DeepSeek (en ligne)" } else { "Whisper local" }, if cfg.mic.ptt_key != 0 { "touche du clavier, " } else { "" },
                cfg.mic.joystick.zip(cfg.mic.joystick_button).map(|(j, b)| format!("joystick {} bouton {}, ", j + 1, b + 1)).unwrap_or_default(),
                "bouton de la page"));
            if cfg.mic.instr_key != 0 || cfg.mic.instr_joystick_button.is_some() {
                log("Micro", &format!("alternat de l'instructeur : {}{}bouton de la page",
                    if cfg.mic.instr_key != 0 { "touche du clavier, " } else { "" },
                    cfg.mic.instr_joystick.zip(cfg.mic.instr_joystick_button).map(|(j, b)| format!("joystick {} bouton {}, ", j + 1, b + 1)).unwrap_or_default()));
            }
        }
    }

    let checklists = (cfg.crew.copilot && cfg.crew.checklists).then(|| {
        let (lists, warn) = checklist::load();
        if let Some(w) = warn { log("Check-lists", &w); }
        log("Check-lists", &format!("{} listes ({}) — « Copilote, before start checklist » ou les boutons de la page",
            lists.len(), data::path(checklist::FILE).display()));
        checklist::Checklists::new(lists, cfg.crew.checklist_read_all)
    });
    let mut procs_origin = procedures::load(&cfg.xplane.path, &fp.origin);
    let mut procs_dest = procedures::load(&cfg.xplane.path, &fp.destination);
    // coordonnées des points contraints (rappels de l'instructeur avant un point)
    for (p, apt, sid) in [(&mut procs_origin, &origin, true), (&mut procs_dest, &dest, false)] {
        let (Some(p), Some(a)) = (p.as_mut(), apt.as_ref()) else { continue };
        let mut lists: Vec<&mut Vec<procedures::Procedure>> = if sid { vec![&mut p.sids] } else { vec![&mut p.stars, &mut p.approaches] };
        let names: Vec<String> = lists.iter().flat_map(|l| l.iter().flat_map(|x| x.constraints.iter().map(|c| c.fix.clone()))).collect();
        let pos = procedures::locate(&cfg.xplane.path, &names, (a.lat, a.lon));
        for l in lists.iter_mut() {
            for c in l.iter_mut().flat_map(|x| x.constraints.iter_mut()) { c.pos = pos.get(&c.fix).copied(); }
        }
    }
    for (icao, p) in [(&fp.origin, &procs_origin), (&fp.destination, &procs_dest)].into_iter().take(if same { 1 } else { 2 }) {
        match p {
            Some(p) => log("Procédures", &format!("{icao} : {} SID, {} STAR", p.sids.len(), p.stars.len())),
            None => log("Procédures", &format!("{icao} : pas de fichier CIFP (SID/STAR non utilisées)")),
        }
    }
    let taxi_info: Vec<String> = [&origin, &dest].into_iter().flatten().take(if same { 1 } else { 2 })
        .map(|a| if a.taxi.edges.is_empty() { format!("{} : aucun (itinéraire et flèche indisponibles)", a.icao) }
                 else { format!("{} : {} segments", a.icao, a.taxi.edges.len()) }).collect();
    log("Roulage", &format!("réseau de taxiways : {}", taxi_info.join(", ")));
    let corrector = {
        let icaos: Vec<String> = [&origin, &dest].into_iter().flatten().map(|a| a.icao.clone()).collect();
        let stations: Vec<&str> = ["DEL", "GND", "TWR", "DEP", "APP"].iter().map(|k| station_label(k, &cfg.atc.language)).collect();
        let mut c = correct::Corrector::new(&fp.callsign_spoken, &icaos, &stations, &cfg.mic.corrections);
        // points des procédures : « Walker » -> WAKER, « Gupi » -> GUPPI
        let mut fixes: Vec<String> = vec![];
        for p in [&procs_origin, &procs_dest].into_iter().flatten() {
            for x in p.sids.iter().chain(&p.stars).chain(&p.approaches) {
                fixes.extend(x.fixes.iter().cloned());
                fixes.extend(x.constraints.iter().map(|k| k.fix.clone()));
            }
        }
        fixes.sort();
        fixes.dedup();
        c.add_fixes(&fixes);
        c
    };
    xp.start().map_err(|e| format!("réseau : {e}"))?;
    Ok(App {
        lang: cfg.atc.language.clone(), strict: cfg.atc.strict_frequency, squawk: random_squawk(),
        tracker: tracker::Tracker::new(origin, dest), brain, xp, fp,
        metars: MetarCache(HashMap::new()), last_station: None, coach,
        voices: cfg.voice.tts_enabled.then(web::voices).flatten(), plan, radio_effect: cfg.voice.radio_effect,
        atis_ia: cfg.atc.atis_ia, force_rwy: cfg.atc.force_planned_runway,
        phraseology: cfg.instructor.enabled && cfg.instructor.phraseology,
        coach_speaks: cfg.instructor.speak, coach_paused: false, flap_limits: cfg.instructor.flap_limits.clone(),
        custom_cmds: config::parse_commands(&cfg.crew.commands),
        pushback_cmd: cfg.crew.pushback_cmd.trim().to_string(), pushback_stop_cmd: cfg.crew.pushback_stop_cmd.trim().to_string(),
        pushback_sent: false, checklists, last_reminder_check: None, last_atc_at: None, last_vector: None, last_debrief: None, radio_hold: false, pilot_tuned_at: None, copilot_tuned_at: None, last_com1: 0.0, banner: banner::Banner::new(&cfg.xplane.path), xplane_path: cfg.xplane.path.clone(), constraint_hinted: Default::default(), fix_track: HashMap::new(), fix_checked: Default::default(), fix_results: vec![], last_constraint_check: None, last_raw: None, reload: false, new_flight: false, atc_note: None, provider: cfg.llm.provider.clone(), last_pilot: None,
        corrector, mic_confirm: cfg.mic.confirm, prompter: cfg.instructor.enabled && cfg.instructor.prompter,
        prompter_mode: cfg.instructor.prompter_mode.clone(), radio: stats::Radio::default(), flight_saved: false,
        history: stats::load_history(), last_atc: None, last_atc_kind: None, model: cfg.llm.model.clone(),
        taxi_guidance: cfg.atc.taxi_guidance, atis_letter: HashMap::new(), atis_heard: Default::default(), procs_origin, procs_dest,
        copilot, pending: vec![], copilot_tests: Default::default(),
        duties: copilot::Duties::default(), radio_queue: Default::default(), auto_exchanges: Default::default(),
        copilot_on_air: false, lined_up_since: None, descent_hint_at: None, attitude_alert_at: None, terrain_level: 0, last_com2: 0, last_readback: None, radio_tail: Default::default(), established_call: None, holding_call: None, taxi_last_say: None,
        hints: Default::default(), hold_since: None, vacated_since: None, copilot_call: None,
        copilot_said: Default::default(), test_queue: Default::default(),
        step_since: None, push_moved: false, push_origin: None, stopped_since: None,
        cabin_name: if cfg.crew.cabin_name.trim().is_empty() { "Hina".into() } else { cfg.crew.cabin_name.trim().to_string() },
        cabin_name2: if cfg.crew.cabin_name2.trim().is_empty() { "Moana".into() } else { cfg.crew.cabin_name2.trim().to_string() },
        cabin: cfg.crew.cabin.then(crew::Cabin::default), traffic: cfg.crew.traffic.then(crew::Traffic::default),
        pilot_spoke_at: None, deferred_contact: None, held_contact: None, squawk_set: None, ga_low: None, ga_done: false,
        atc_contacts: HashMap::new(), in_replay: false,
        taxi_follow: None, taxi_tentative: None, taxi_off_since: None, taxi_callouts: cfg.atc.taxi_callouts, taxi_off_tol: 60.0, docking: None, dock_said: Default::default(),
        dock_ref: std::fs::read_to_string(data::path("calage_accostage.txt")).ok().and_then(|t| t.trim().parse().ok()), dock_cal_tried: false,
        ask_calls: cfg.atc.copilot_ask, strict_charts: cfg.atc.strict_charts,
        checklist_duck: (cfg.crew.checklist_atc_volume as f32 / 100.0).clamp(0.0, 1.0), call_ask: None, ga_at: None, called_on: None, last_tx: None, held_events: vec![], pilot_tx_at: None, captain_request_at: None, ifr_clearance: None, call_repeats: 0, call_muted: None, v1: None, last_copilot: Default::default(), last_cl_answer: None, call_ok: None, call_refused: None, last_taxi_write: None,
        taxi_status: Value::Null, captain_orders: vec![], pending_confirm: None, negotiated_at: None, copilot_quiet: false,
    })
}

/// Boucle d'une session de vol.
fn run(app: &mut App, rx: &mpsc::Receiver<String>) -> Outcome {
    log("ATC", "en attente de X-Plane... Écris tes messages radio ici ou sur la page web, « ? question » pour l'instructeur.");
    if app.xp.mode() == "flywithlua" {
        log("X-Plane", "en attente du script FlyWithLua : lance X-Plane et charge ton vol (le script démarre avec X-Plane).");
    }
    let mut was_connected = false;
    // les premières secondes après la connexion, X-Plane peut encore charger le vol : valeurs ignorées
    let mut connected_at: Option<Instant> = None;
    let mut next_update = Instant::now();
    loop {
        if Instant::now() >= next_update {
            next_update = Instant::now() + Duration::from_millis(500);
            let connected = app.xp.connected();
            if connected != was_connected {
                log("X-Plane", if connected { "connecté" } else { "connexion perdue" });
                was_connected = connected;
                connected_at = connected.then(Instant::now);
            }
            let settled = connected_at.is_some_and(|t| t.elapsed() >= Duration::from_secs(5));
            if let Some(raw) = (connected && settled).then(|| app.xp.snapshot()).flatten() {
                // rejeu (replay) d'X-Plane : ce n'est pas un vrai vol, tout est en pause
                let replay = raw.g("replay") > 0.5;
                if replay != app.in_replay {
                    app.in_replay = replay;
                    log("X-Plane", if replay { "rejeu (replay) : ATC IA en pause jusqu'à la fin du rejeu" } else { "fin du rejeu : ATC IA reprend" });
                }
                if replay { continue; }
                // avion déplacé au sol (nouvel aéroport, retour au parking depuis le menu d'X-Plane) : nouveau vol
                if let Some(prev) = &app.last_raw {
                    let jump_nm = airport::haversine_m(prev.lat, prev.lon, raw.lat, raw.lon) * airport::M_TO_NM;
                    if raw.on_ground > 0.5 && jump_nm > 2.0 && (app.radio.messages > 0 || app.tracker.been_airborne) {
                        log("Vol", &format!("avion déplacé de {jump_nm:.0} NM au sol : nouveau vol"));
                        app.save_flight();
                        return Outcome::NewFlight;
                    }
                }
                let mut evs = app.tracker.update(&raw);
                // un transfert attend que le dernier message soit collationné (pas « contactez la Tour » 2 s après
                // « autorisé approche ILS ») : gardé jusqu'au collationnement, 20 s au plus
                let atc_at = app.last_atc_at;
                let read_back = |a: &App| atc_at.is_none_or(|t| {
                    t.elapsed() > Duration::from_secs(20)
                        || a.last_tx.as_ref().is_some_and(|(_, x)| *x > t) || a.pilot_tx_at.is_some_and(|x| x > t)
                });
                if !read_back(&app) {
                    for e in evs.extract_if(.., |e| e.contains("transférer")) { app.held_events.push(e); }
                } else {
                    evs.append(&mut app.held_events);
                }
                for ev in evs {
                    log("radar", &ev);
                    // une alerte va au contrôleur concerné, jamais à l'ATIS
                    let st = resolve_station(&app.tracker, false).filter(|s| s.kind != "ATIS")
                        .or_else(|| brain::station_by_phase(&app.tracker));
                    if let Some(st) = st {
                        app.ask(&st, None, Some(&ev));
                    }
                }
                // l'instructeur explique tout de suite chaque nouvelle faute
                for kind in std::mem::take(&mut app.tracker.new_incidents) {
                    if app.coach.is_some() { app.instructor_say(coach::explain_incident(&kind)); }
                }
                app.watch_atis();
                app.check_pending(&raw);
                app.crew_tick(&raw);
                app.constraint_tick(&raw);
                if app.duties.any() {
                    let limits = config::parse_flap_limits(&app.flap_limits);
                    for m in app.duties.tick(&app.xp, &raw, &app.tracker, &limits, &app.custom_cmds) { app.copilot_say(&m); }
                }
                if app.tracker.phase == tracker::Phase::TakeoffRoll { app.last_debrief = None; }
                app.checklist_tick(&raw);
                app.approach_tick();
                app.pushback_tick();
                app.squawk_tick();
                app.dock_auto_calibrate();
                app.taxi_tick();
                app.go_around_tick();
                app.departure_handoff_tick();
                app.established_tick();
                app.attitude_tick();
                app.terrain_tick();
                app.descent_tick();
                app.holding_tick();
                app.watch_atis_com2();
                app.lineup_takeoff_tick();
                app.copilot_radio_tick();
                app.sequence_hints();
                app.radio_tick();
                // après le toucher, les autorisations sont effacées : on garde la piste de l'approche (pas celle du vent)
                let on_ground = app.tracker.s.as_ref().is_some_and(|s| s.on_ground);
                let planned = if !app.tracker.been_airborne { None }
                    else if on_ground { app.coach.as_ref().and_then(|c| c.planned_rwy.clone()).or_else(|| app.planned_runway()) }
                    else { app.planned_runway() };
                let outs = match app.coach.as_mut() { Some(c) => { c.planned_rwy = planned; c.update(&raw, &app.tracker) } None => vec![] };
                for o in outs {
                    match o {
                        coach::CoachOut::Say(m) => app.instructor_say(&m),
                        coach::CoachOut::Log(m) => log("Finale", &m),
                        coach::CoachOut::DebriefReady => {
                            log("INSTRUCTEUR", "Débriefing en préparation...");
                            let mut radio = app.radio.summary();
                            if let Some(c) = app.checklists.as_mut() {
                                c.close_flight();
                                app.radio.checklists_faites = c.done.len() as u32;
                                app.radio.checklists_oubliees = c.forgotten.len() as u32;
                                radio["checklists"] = c.summary();
                            }
                            radio["contraintes"] = json!(app.fix_results);
                            radio["radio_confiee_au_copilote"] = json!(app.duties.radio);
                            let res = app.coach.as_mut().map(|c| { c.radio = radio; c.debrief(&raw, &app.tracker) });
                            match res {
                                Some(Ok(d)) => {
                                    log("DÉBRIEFING", &d);
                                    app.last_debrief = Some(d.clone());
                                    // à voix haute : seulement la note ; le détail se lit dans l'onglet Instructeur
                                    let note = d.lines().find(|l| l.to_lowercase().contains("note")).map(|l| coach::brief(l, 160));
                                    app.instructor_voice(&format!("Débriefing affiché dans l'onglet Instructeur. {}", note.unwrap_or_default()));
                                }
                                Some(Err(e)) => log("Erreur IA", &e),
                                None => {}
                            }
                            app.save_flight();
                        }
                    }
                }
                app.last_raw = Some(raw);
            }
            web::set_status(app.status(connected));
        }
        while let Ok(line) = rx.try_recv() {
            if !app.pilot(&line) {
                // simple changement de réglage : le vol continue, son bilan sera enregistré plus tard
                if !app.reload { app.save_flight(); }
                if app.new_flight { return Outcome::NewFlight; }
                return if app.reload { Outcome::Reload } else { Outcome::Quit };
            }
        }
        thread::sleep(Duration::from_millis(30));
    }
}

/// Configuration incomplète : on attend qu'elle soit corrigée depuis la page.
fn wait_for_config(err: &str, rx: &mpsc::Receiver<String>) -> Outcome {
    log("Configuration", err);
    web::set_status(json!({ "session": false, "error": err }));
    loop {
        match rx.recv() {
            Ok(l) if l.trim() == "/reload" => return Outcome::Reload,
            Ok(l) if matches!(l.trim(), "/q" | "/quit") => return Outcome::Quit,
            Ok(_) => log("Configuration", &format!("pas de session en cours : {err}")),
            Err(_) => return Outcome::Quit,
        }
    }
}

/// Console Windows en UTF-8 : sinon les accents s'affichent mal (« A├®roports »).
#[cfg(windows)]
fn console_utf8() {
    #[link(name = "kernel32")]
    extern "system" { fn SetConsoleOutputCP(id: u32) -> i32; }
    // SAFETY : simple appel système sans pointeur ; 65001 = UTF-8
    unsafe { SetConsoleOutputCP(65001); }
}
#[cfg(not(windows))]
fn console_utf8() {}

/// Linux : dossier d'X-Plane trouvé tout seul, voix d'IA Piper installées au premier lancement (pas de voix
/// Windows), et état de l'alternat clavier / joystick.
fn linux_first_run(cfg_path: &str) {
    if cfg!(windows) { return; }
    if let Some(st) = mic::input_status() { log("Micro", &format!("alternat sous Linux — {st}")); }
    if let Ok(mut c) = config::load(cfg_path) {
        if c.xplane.path.trim().is_empty() {
            // le plus récent d'abord (X-Plane 12, puis 11)
            let mut found = airport::find_xplane_installs();
            found.sort_by_key(|x| std::cmp::Reverse(x.1));
            if let Some((p, _)) = found.into_iter().next() {
                c.xplane.path = p;
                let _ = config::save(cfg_path, &c);
                log("X-Plane", &format!("dossier trouvé : {}", c.xplane.path));
            }
        }
    }
    let have_voice = piper::engine_installed() && !piper::installed_voices().is_empty();
    if !have_voice {
        log("Voix", "Linux : installation des voix d'IA Piper (moteur + Pierre/Jessica + 125 voix + anglais), une seule fois…");
        let ids: Vec<String> = voice::LINUX_VOICES.iter().map(|s| s.to_string()).collect();
        match piper::install(&ids, &|m: String| log("Voix", &m)) {
            Ok(()) => log("Voix", "voix Piper prêtes"),
            Err(e) => log("Voix", &format!("installation des voix impossible : {e} — réessaie dans Configuration → Voix")),
        }
    }
}

/// Prénom du copilote et débogage, à chaque (re)chargement de la configuration.
fn apply_crew_debug(cfg: &config::Config) {
    use std::sync::atomic::Ordering::Relaxed;
    let n = cfg.crew.copilot_name.trim();
    correct::set_copilot_name(if n.is_empty() { "Marcel" } else { n });
    DBG_FINALE.store(cfg.debug.finale, Relaxed);
    DBG_RADAR.store(cfg.debug.radar, Relaxed);
    DBG_TAXI.store(cfg.debug.taxi, Relaxed);
}

fn main() {
    console_utf8();
    let args: Vec<String> = std::env::args().collect();
    let data_dir = data::init(&args);
    let moved = data::migrate();
    journal_open();
    let cfg_path = args.iter().position(|a| a == "--config").and_then(|i| args.get(i + 1))
        .cloned().unwrap_or_else(|| data::path("config.yaml").to_string_lossy().into_owned());
    log("Données", &format!("{} (configuration, voix, reconnaissance vocale, cache, historique, journal.txt)", data_dir.display()));
    for m in &moved { log("Données", &format!("déplacé dans le dossier de données : {m}")); }
    if !std::path::Path::new(&cfg_path).exists() {
        let _ = config::save(&cfg_path, &config::Config::default());
    }
    // prénom donné en 3.5.8 / 3.5.9 (fichier) : repris une fois dans la configuration
    if let Ok(n) = std::fs::read_to_string(data::path("prenom_copilote.txt")) {
        if let Ok(mut c) = config::load(&cfg_path) {
            if !n.trim().is_empty() { c.crew.copilot_name = n.trim().to_string(); let _ = config::save(&cfg_path, &c); }
        }
        let _ = std::fs::remove_file(data::path("prenom_copilote.txt"));
    }
    let _ = CFG_PATH.set(cfg_path.clone());
    linux_first_run(&cfg_path);
    // Ctrl+C : ferme d'abord ce qu'ATC IA a lancé (VoiceStudio), puis quitte
    let _ = ctrlc::set_handler(|| {
        if let Some(p) = CFG_PATH.get() {
            voicestudio::shutdown(&config::load(p).map(|c| c.voice.voicestudio.url).unwrap_or_default(), log);
        }
        log("ATC", "fin de session (Ctrl+C)");
        std::process::exit(130);
    });

    // clavier du terminal, page web et micro écrivent dans la même file
    let (tx, rx) = mpsc::channel::<String>();
    let mic_cfg = std::sync::Arc::new(std::sync::Mutex::new(mic::MicRuntime::default()));
    web::init_mic(mic_cfg.clone());
    mic::start(mic_cfg, tx.clone(), log);
    let tx_kbd = tx.clone();
    thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx_kbd.send(line).is_err() { break; }
        }
    });

    log("ATC IA", &format!("version {}", env!("CARGO_PKG_VERSION")));
    // voix : un seul système pour toute la durée du programme
    web::init_voices(voice::Voices::start(log));
    let mut first = config::load(&cfg_path).unwrap_or_default();
    if first.web.token.len() < 8 {
        first.web.token = web::new_token();
        if let Err(e) = config::save(&cfg_path, &first) { log("Écran", &format!("code d'accès non enregistré : {e}")); }
    }
    let token = first.web.token.clone();
    match web::start(cfg_path.clone(), first.web.port, first.web.lan, token.clone(), tx) {
        Ok(port) => {
            if port != first.web.port {
                println!("{} [Écran] le port {} est déjà utilisé (programme déjà ouvert ou autre logiciel) : port {port} utilisé à la place",
                         now(), first.web.port);
            }
            // 127.0.0.1 plutôt que « localhost » : évite de tomber sur un autre logiciel (ex. Docker)
            let url = format!("http://127.0.0.1:{port}/?t={token}");
            // affiché seulement dans la console (pas dans le journal de la page)
            println!("{} [Écran] page de contrôle : {url}   (code d'accès : {token})", now());
            if first.web.lan {
                if let Some(ip) = web::local_ip() {
                    println!("{} [Écran] sur ta tablette ou ton téléphone (même Wi-Fi) : http://{ip}:{port}/?t={token}", now());
                }
            }
            if first.web.open_browser { web::open_browser(&url); }
        }
        Err(e) => log("Écran", &format!("page web indisponible : {e}")),
    }

    // état du vol gardé quand on enregistre la configuration en cours de vol
    let mut carry: Option<Carry> = None;
    loop {
        let outcome = match config::load(&cfg_path) {
            Err(e) => wait_for_config(&e, &rx),
            Ok(cfg) => match { apply_crew_debug(&cfg); build_app(&cfg) } {
                Err(e) => wait_for_config(&e, &rx),
                Ok(mut app) => {
                    if let Some(old) = carry.take() { app.restore_from(old); } else { app.banner.clear(); }
                    let o = run(&mut app, &rx);
                    app.xp.stop();
                    // seulement l'état du vol : l'ancienne session (et sa connexion à X-Plane) disparaît ici
                    if matches!(o, Outcome::Reload) { carry = Some(app.carry()); }
                    o
                }
            },
        };
        match outcome {
            Outcome::Quit => break,
            Outcome::Reload => log("Configuration", "nouvelle configuration appliquée, redémarrage de la session"),
            Outcome::NewFlight => {
                web::new_flight();
                log("Vol", "nouveau vol : conversation effacée, autorisations, check-lists, consignes et instructeur remis à zéro");
            }
        }
    }
    voicestudio::shutdown(&config::load(&cfg_path).map(|c| c.voice.voicestudio.url).unwrap_or_default(), log);
    log("ATC", "fin de session");
}

#[cfg(test)]
mod tests {
    #[test]
    fn accuse_et_niveau_maintenu() {
        assert!(super::is_bare_ack("TN7", "TN7"));
        assert!(super::is_bare_ack("Reçu, TN7", "TN7"));
        assert!(!super::is_bare_ack("Niveau 360, TN7", "TN7"));
        let v = super::readback_elements("TN7, vous êtes à 181 milles, poursuivez au niveau 360.");
        assert_eq!(v, vec![("360".to_string(), "poursuivons niveau 360".to_string())]);
        let v = super::readback_elements("TN7, montez et maintenez le niveau 360.");
        assert_eq!(v, vec![("360".to_string(), "montons et maintenons niveau 360".to_string())]);
    }

    #[test]
    fn nom_parle_des_procedures() {
        let f = vec!["ATREX".to_string(), "PG270".to_string()];
        assert_eq!(super::spoken_procedure("ATRE7A", &f), "ATREX sept Alpha");
        assert_eq!(super::spoken_procedure("IRNMN2", &[]), "IRNMN deux");
    }

    use super::*;
    #[test]
    fn vitesses_dites_en_lettres() {
        let t = super::hundreds_in_words(&correct::spelled_numbers("Take off speed V 1 cent trente six V air cent quarante cinq V 2 cent cinquante quatre"));
        assert_eq!(super::hundreds_in_words("cent quatre-vingt-dix"), "190");
        let t = regex::Regex::new(r"(?i)\bv\s*(?:air|erre|r)\b").unwrap().replace_all(&t, "VR").to_string();
        assert!(t.contains("136") && t.contains("VR 145") && t.contains("154"), "{t}");
    }

    #[test]
    fn niveaux_bien_dits() {
        assert_eq!(super::fix_level_words("TN7, descendez niveau 23000 pieds."), "TN7, descendez niveau 230.");
        assert_eq!(super::fix_level_words("descendez niveau 5000 pieds pour IG27L"), "descendez 5000 pieds pour IG27L");
        assert_eq!(super::fix_level_words("montez niveau 320"), "montez niveau 320");
    }

    #[test]
    fn position_nommee() {
        assert_eq!(App::kind_named("TN7, contactez le Sol 121.900 pour le repoussage"), Some("GND"));
        assert_eq!(App::kind_named("TN7, contactez l'Approche 121.155."), Some("APP"));
        assert_eq!(App::kind_named("TN7, contactez le Contrôle 126.535."), Some("CTR"));
        assert_eq!(App::kind_called("Sol, TN7, au parking"), Some("GND"));
        assert_eq!(App::kind_called("Approche, TN7, 14400 pieds"), Some("APP"));
        assert_eq!(App::kind_called("TN7, bonjour"), None);
    }

    #[test]
    fn brest_sans_sol() {
        use std::collections::BTreeMap;
        let f = |m: f64| vec![airport::Freq { mhz: m, name: String::new() }];
        let mut freqs = BTreeMap::new();
        freqs.insert("TWR".to_string(), f(120.1));
        freqs.insert("DEP".to_string(), f(120.1));
        freqs.insert("APP".to_string(), f(119.575));
        let mut a = airport::Airport { icao: "LFRB".into(), name: "Brest".into(), elev_ft: 325.0, runways: vec![], freqs,
            lat: 48.45, lon: -4.42, taxi: Default::default(), cache_version: 0 };
        let added = airport::fill_missing_roles(&mut a);
        assert!(added.contains(&"GND→TWR".to_string()), "{added:?}");
        assert_eq!(a.freq_of(&["GND"]), Some(120.1));
        assert_eq!(a.freq_of(&["DEL"]), Some(120.1));
        assert_eq!(airport::kinds_for_freq(120.1, &a).len(), 4);
    }

    #[test]
    fn collationnement_forme_nous() {
        let r = super::nous_readback("TN7, roulez point d'arrêt 26R via A", "TN7");
        assert!(r.starts_with("Roulons point d'arrêt 26R"), "{r}");
        assert!(r.ends_with(", TN7"), "{r}");
        let r = super::nous_readback("Montez niveau 120, TN7", "TN7");
        assert!(r.to_lowercase().starts_with("montons niveau 120"), "{r}");
        assert_eq!(r.matches("TN7").count(), 1, "{r}");
    }

    #[test]
    fn interphone_tri() {
        // l'instructeur seulement s'il est nommé en tête ; tout le reste au copilote (règle du 25/12)
        assert_eq!(correct::addressee("Instructeur, à quelle altitude je dois être ?").map(|x| x.0), Some("instructeur"));
        for t in ["Est-ce que tu peux te t'occuper des communications radio avec l'ATC ainsi que des feux ?",
                  "On fait quoi maintenant?", "tu me copies?"] {
            assert!(correct::addressee(t).is_none(), "{t}");
        }
        // sur l'alternat radio : phrases de bord à ne pas transmettre
        assert!(is_intercom_phrase("appelle le contrôle pour la montée."));
        assert!(is_intercom_phrase("Occupe-toi des communications radio"));
        assert!(!is_intercom_phrase("Approche demande autorisation de descendre au niveau six mille pour commencer la branche."));
        assert!(!is_intercom_phrase("Sol, TN7, prêt à rouler"));
        assert!(addresses_copilot("tu vas trop vite demande moi de confirmer avant demander des autorisation à la tour"));
        assert!(!addresses_copilot("Sol, TN7, demande roulage"));
        assert!(crew_imperative("contact l'ATIS d'abord", "TN7"));
        assert!(!crew_imperative("Contact Départ 125.200, TN7", "TN7"));
        assert_eq!(strip_call_header("TN7, demande clairance IFR", "Prévol", "TN7"), "demande clairance IFR");
        assert!(readback_has("tn7, roulons point d'arrêt piste 06r via t, d, r, e, cc", "roulez point d'arrêt piste 06R via T, D, R, E, CC"));
        assert!(readback_has("montons et maintenons 10000 pieds", "montez et maintenez un zéro mille pieds"));
        assert_eq!(we_form("alignez-vous piste 06R et attendez"), "alignons-nous piste 06R et attendons");
        assert_eq!(nous_readback("TN7, roulez point d'arrêt piste 27L via A, B, TN7", "TN7"), "Roulons point d'arrêt piste 27L via A, B, TN7");
        assert_eq!(nous_readback("Montez niveau 340, TN7.", "TN7"), "Montons niveau 340, TN7");
        assert_eq!(nous_readback("Contactez l'Approche 119.575, TN7", "TN7"), "Contactons l'Approche 119.575, TN7");
        assert_eq!(nous_readback("TN7, à destination de Brest, piste 27L, TN7", "TN7"), "À destination de Brest, piste 27L, TN7");
        assert_eq!(clean_readback("Autorisé atterrissage, TN7", "TN7, piste 06R, vent 040 degrés 9 nœuds, autorisé atterrissage.", "TN7"),
                   "Piste 06R, autorisé atterrissage, TN7");
        assert_eq!(clean_readback("Autorisé atterrissage piste 06R, vent 040 degrés 9 nœuds, collationnez, TN7",
                                  "TN7, négatif, autorisé atterrissage piste 06R, vent 040 degrés 9 nœuds, collationnez.", "TN7"),
                   "Autorisé atterrissage piste 06R, vent 040 degrés 9 nœuds, TN7");
        assert_eq!(maintain_to_descend("TN7, maintenez 3600 pieds pour OTTES.", 5198.0), "TN7, descendez 3600 pieds pour OTTES.");
        assert_eq!(maintain_to_descend("TN7, maintenez 6000 pieds.", 6050.0), "TN7, maintenez 6000 pieds.");
        assert_eq!(we_form("maintenez position, trafic au décollage"), "maintenons position, trafic au décollage");
        assert!(!readback_has("montons 10000 pieds", "transpondeur 4521"));
        assert!(readback_has("tn7, dégageons par la voie de circulation à droite, contact sol 121.650", "dégagez par la voie de circulation à droite"));
        assert_eq!(strip_call_header("Sol, TN7, prêt à rouler", "Sol", "TN7"), "prêt à rouler");
        assert!(asks_for_accord("tu prends des initiatives sans me demander"));
        assert!(!asks_for_accord("tu peux appeler sans me demander") && autonomous_calls("tu peux appeler sans me demander"));
        assert!(!addresses_copilot("Tour, TN7, prêt au départ piste 06R"));
        assert_eq!(transition_alt("KLAX"), Some(18000));
        assert_eq!(transition_alt("LFPG"), None);
    }
}
