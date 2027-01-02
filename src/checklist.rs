//! Check-lists normales du 787, lues par le copilote en « challenge-response ».
//!
//! Le pilote lance une liste (« Copilote, before takeoff checklist », ou le bouton de la page).
//! Le copilote fait d'abord son « flow » (ce qu'il règle lui-même), puis lit chaque élément.
//! Ce que X-Plane confirme déjà est coché sans être lu (comme l'ECL du vrai avion) ;
//! le reste est lu et le pilote répond à la voix. Si X-Plane montre autre chose que la réponse,
//! le copilote le signale une fois (« Flaps : je lis 5, attendu TAKEOFF »), puis passe à la suite :
//! rien ne bloque le vol. Une liste oubliée est rappelée une fois, au bon moment.
use crate::tracker::Tracker;
use crate::xplane::Raw;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub const DEFAULT: &str = include_str!("../data/checklists_b789.yaml");
pub const FILE: &str = "checklists.yaml";

#[derive(Deserialize, Clone, Debug)]
pub struct List {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub fr: String,
    #[serde(default)]
    pub flow: Vec<String>,
    pub items: Vec<Vec<String>>,
}

impl List {
    fn item(&self, i: usize) -> (&str, &str, Option<&str>) {
        let it = &self.items[i];
        (it.first().map_or("", |s| s.as_str()), it.get(1).map_or("", |s| s.as_str()), it.get(2).map(|s| s.as_str()))
    }
}

/// Lit les check-lists du dossier de données (créées depuis la version livrée si absentes).
pub fn load() -> (Vec<List>, Option<String>) {
    let p = crate::data::path(FILE);
    if !p.is_file() { let _ = std::fs::write(&p, DEFAULT); }
    let parse = |t: &str| serde_yaml::from_str::<Vec<List>>(t).map_err(|e| e.to_string())
        .and_then(|v| if v.is_empty() || v.iter().any(|l| l.items.is_empty()) { Err("liste vide".into()) } else { Ok(v) });
    match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| parse(&t)) {
        Ok(v) => (v, None),
        Err(e) => (parse(DEFAULT).unwrap_or_default(), Some(format!("{} illisible ({e}) : check-lists d'origine utilisées", p.display()))),
    }
}


/// Ce que montre X-Plane pour une vérification : (conforme, valeur lue). None : rien à vérifier.
pub fn verify(check: &str, raw: &Raw, squawk: Option<&str>) -> Option<(bool, String)> {
    let (what, want) = check.split_once(':').unwrap_or((check, ""));
    let on = |k: &str| raw.g(k) > 0.5;
    let onoff = |b: bool| if b { "ON" } else { "OFF" }.to_string();
    Some(match what {
        "flaps" => {
            let r = raw.g("flaps");
            // 787 : UP, 1, 5, 10, 15, 17, 18, 20, 25, 30 ; décollage 5 à 20, atterrissage 25 ou 30
            let deg = crate::copilot::flap_deg(r);
            let seen = if deg == 0.0 { "UP".to_string() } else { format!("{}", deg as i64) };
            let ok = match want { "up" => deg == 0.0, "takeoff" => (5.0..=20.0).contains(&deg), "landing" => deg >= 25.0, _ => return None };
            (ok, seen)
        }
        "gear" => { let d = on("gear_down"); (if want == "down" { d } else { !d }, if d { "DOWN" } else { "UP" }.into()) }
        "speedbrake" => {
            let r = raw.g("speedbrake");
            let seen = if r < -0.2 { "ARMED" } else if r.abs() < 0.05 { "DOWN" } else { "EXTENDED" };
            (if want == "armed" { r < -0.2 } else { r.abs() < 0.05 }, seen.into())
        }
        "park_brake" => { let s = raw.g("park_brake") > 0.5; (if want == "set" { s } else { !s }, if s { "SET" } else { "RELEASED" }.into()) }
        "beacon" | "taxi_light" | "landing_light" | "strobe" => {
            let key = match what { "beacon" => "lt_beacon", "taxi_light" => "lt_taxi", "landing_light" => "lt_landing", _ => "lt_strobe" };
            let b = on(key);
            (if want == "on" { b } else { !b }, onoff(b))
        }
        "xpdr" => {
            let m = raw.g("xpdr_mode");
            (if want == "on" { m >= 2.0 } else { m <= 1.0 }, if m >= 2.0 { "TA RA" } else if m >= 1.0 { "STANDBY" } else { "OFF" }.into())
        }
        "xpdr_code" => {
            let want = squawk?.trim().parse::<f64>().ok()?;
            let code = raw.g("xpdr");
            ((code - want).abs() < 0.5, format!("{:04}", code as i64))
        }
        "baro" => {
            let (set, qnh) = (raw.g("baro_inhg"), raw.g("qnh_inhg"));
            if set < 25.0 || qnh < 25.0 { return None; }
            ((set - qnh).abs() < 0.03, format!("{:.0} hPa", set * 33.8639))
        }
        "autobrake" => {
            // X-Plane : 0 = RTO, 1 = OFF, 2 et plus = réglages 1, 2, 3, MAX
            let a = raw.g("autobrake").round() as i64;
            let seen = match a { 0 => "RTO".to_string(), 1 => "OFF".to_string(), n => format!("{}", n - 1) };
            let ok = match want { "rto" => a == 0, "off" => a == 1, "set" => a >= 2, _ => return None };
            (ok, seen)
        }
        _ => return None,
    })
}

/// Valeurs réelles pour remplir les blancs ___ des réponses (lues dans X-Plane ou notées par le copilote).
#[derive(Clone, Debug, Default)]
pub struct Fill {
    pub hdg: Option<f64>,
    pub baro_inhg: Option<f64>,
    /// calage en hectopascals (France) plutôt qu'en pouces (« ALTIMETER 29.91 » à Brest, 19/12 20:47:11)
    pub hpa: bool,
    pub fuel_kg: Option<f64>,
    pub mcp_alt: Option<f64>,
    pub autobrake: Option<String>,
    pub v1: Option<f64>,
    pub vr: Option<f64>,
    pub v2: Option<f64>,
}

/// « HEADING ___, ALTIMETER ___ » → « HEADING 063, ALTIMETER 30.12 » ; un blanc sans valeur connue reste ___.
pub fn fill_blanks(resp: &str, f: &Fill) -> String {
    if !resp.contains("___") { return resp.to_string(); }
    resp.split(',').map(|part| {
        let p = part.trim();
        if !p.contains("___") { return p.to_string(); }
        let up = p.to_uppercase();
        let v: Option<String> = if up.starts_with("HEADING") { f.hdg.map(|h| format!("{:03.0}", h.rem_euclid(360.0))) }
            else if up.starts_with("ALTIMETER") {
                f.baro_inhg.filter(|b| *b > 25.0).map(|b| if f.hpa { format!("{:.0}", b * 33.8639) } else { format!("{b:.2}") })
            }
            else if up.starts_with("V1") { f.v1.map(|v| format!("{v:.0}")) }
            else if up.starts_with("VR") { f.vr.map(|v| format!("{v:.0}")) }
            else if up.starts_with("V2") { f.v2.map(|v| format!("{v:.0}")) }
            else if up.starts_with("LNAV") { Some("ARMED".into()) }
            else if up.starts_with("ALTITUDE") { f.mcp_alt.filter(|a| *a > 0.0).map(|a| format!("{a:.0}")) }
            else if up.contains("KILOS") { f.fuel_kg.filter(|k| *k > 0.0).map(|k| format!("{}", ((k / 100.0).round() * 100.0) as i64)) }
            else if up == "___" { f.autobrake.clone() }
            else { None };
        match v { Some(v) => p.replacen("___", &v, 1), None => p.to_string() }
    }).collect::<Vec<_>>().join(", ")
}

/// Explication en français d'un élément : quoi vérifier, où, quoi répondre.
pub fn explain(list_id: &str, challenge: &str) -> &'static str {
    let c = challenge.to_lowercase();
    match (list_id, c.as_str()) {
        (_, "inspections and security") => "Tour de l'avion et contrôles de sûreté faits. Réponds « completed ».",
        (_, "oxygen") => "Masque à oxygène testé (boîte à côté du siège) : réponds « tested 100 percent ».",
        (_, "flight instruments") => "Sur le PFD : cap affiché et altimètre calé sur le QNH. Réponds le cap et le calage lus.",
        (_, "parking brake") => "Levier de frein de parc (pylône central) : serré au parking.",
        (_, "fuel control switches") => "Les deux interrupteurs FUEL CONTROL sous les manettes : sur CUTOFF avant la mise en route, RUN après.",
        (_, "pfd") => "Sur le PFD : V2 affichée sur l'anémomètre, LNAV et VNAV armés en haut (FMA), altitude affichée au MCP.",
        (_, "takeoff speeds") => "Vitesses V1, VR, V2 de la page TAKEOFF REF du FMC : annonce-les.",
        (_, "cdu preflight") => "FMC complet : route, performances, page TAKEOFF REF validée.",
        (_, "taxi and takeoff briefing") => "Briefing roulage et décollage fait (itinéraire, piste, départ, panne au décollage).",
        (_, "boarding announcement") => "Annonce d'embarquement faite aux passagers.",
        (_, "seat belt signs") => "Interrupteur SEAT BELTS au panneau supérieur : sur ON (ou AUTO).",
        ("before_start", "cabin call") => "Appel de la cabine (bouton CAB/ATTEND au panneau supérieur, près des ceintures) : portes en automatique. Réponds « doors auto ».",
        ("before_takeoff", "cabin call") => "Cabine prête pour le décollage (appel du chef de cabine). Réponds « cabin ready ».",
        ("descent", "cabin call") | ("landing", "cabin call") | ("parking", "cabin call") => "Annonce faite à la cabine. Réponds « given ».",
        (_, "mcp") => "Panneau du pilote automatique : vitesse V2, cap, altitude initiale de la clairance affichés.",
        (_, "fuel") => "Carburant à bord (page FUEL de l'EICAS ou du FMC), en kilos : annonce la quantité.",
        (_, "fuel pumps") => "Pompes carburant au panneau supérieur : ON (ou OFF au parking).",
        (_, "beacon") => "Feu anticollision (BEACON) au panneau supérieur.",
        (_, "transponder code") => "Code transpondeur de la clairance affiché sur le boîtier radio.",
        (_, "hydraulic pumps") => "Pompes hydrauliques au panneau supérieur : ON / AUTO.",
        (_, "hydraulics") => "Pompes hydrauliques : OFF au parking.",
        (_, "trim") => "Trim de profondeur lu sur l'indicateur du pylône (unités du FMC, page TAKEOFF REF), puis « zero, zero » pour gouvernail et ailerons.",
        (_, "flight controls") => "Manche et palonnier débattus à fond, vérifiés sur la page FCTL de l'EICAS.",
        (_, "departure briefing") => "Briefing départ fait : piste, premier cap ou point, altitude initiale.",
        (_, "flaps") => "Levier des volets et position affichée sur l'EICAS (5 ou 15 au décollage, 25 ou 30 à l'atterrissage, UP sinon).",
        (_, "transponder") => "Transpondeur sur TA/RA pour le vol, XPDR ou STBY au sol après l'atterrissage.",
        (_, "landing gear") => "Levier du train : UP en montée, DOWN en approche (trois vertes).",
        (_, "recall") => "Appuie sur RECALL (panneau des alarmes) et lis les messages éventuels.",
        (_, "notes") => "Notes et messages de l'EICAS lus.",
        (_, "autobrake") | (_, "autobrakes") => "Sélecteur AUTOBRAKE (panneau central, près du train) : réglage pour l'atterrissage (1 à 4 ou MAX), OFF après.",
        (_, "landing data") => "Page APPROACH REF du FMC : Vref choisie et minimums affichés (BARO ou RADIO).",
        (_, "approach briefing") => "Briefing approche fait : ILS, fréquence, axe, minimums, remise de gaz.",
        (_, "radios and courses") => "Fréquence de l'ILS dans NAV et axe affichés, indicatif vérifié (IGPE pour la 06R).",
        (_, "altimeters") => "Altimètres calés sur le QNH de l'ATIS (sous l'altitude de transition).",
        (_, "landing announcement") => "Annonce d'atterrissage faite à la cabine : réponds « cabin ready ».",
        (_, "speedbrakes") => "Levier des aérofreins : ARMED en approche, DOWN après l'atterrissage.",
        (_, "apu") => "APU démarré si besoin (électricité au parking).",
        (_, "anti-ice") => "Antigivrage selon la météo.",
        (_, "arrival announcement") => "Annonce d'arrivée faite aux passagers.",
        (_, "exterior lights") => "Feux extérieurs selon le roulage (phare de roulage, strobes éteints).",
        (_, "seat belt sign") => "Consigne lumineuse des ceintures : OFF une fois garé.",
        (_, "flight directors") => "Directeurs de vol (MCP) sur OFF.",
        (_, "log book") => "Carnet de route rempli.",
        (_, "adiru") => "Centrale inertielle (ADIRU) au panneau supérieur : OFF.",
        (_, "emergency lights") => "Éclairage de secours : OFF.",
        (_, "window heat") => "Chauffage des pare-brise : OFF.",
        (_, "packs") => "Climatisation (PACKS) : OFF.",
        (_, "apu and external power") => "APU ou groupe de parc selon le besoin.",
        (_, "battery switch") => "Batterie selon le besoin (OFF si l'avion est laissé).",
        _ => "",
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ItemState { Todo, Auto, Answered, Mismatch }

/// Liste en cours de lecture.
pub struct Run {
    pub list: List,
    pub states: Vec<ItemState>,
    pub idx: usize,
    /// élément lu, en attente de la réponse du pilote (depuis)
    pub asked: Option<Instant>,
    pub repeats: u32,
    /// prochaine action pas avant
    pub not_before: Instant,
    pub paused: bool,
}

/// Ce que le copilote doit faire ensuite.
#[derive(Debug, PartialEq)]
pub enum Out { Say(String), Flow(Vec<String>) }

pub struct Checklists {
    pub lists: Vec<List>,
    pub run: Option<Run>,
    /// identifiant → terminée (et à quel moment)
    pub done: Vec<String>,
    pub reminded: Vec<String>,
    pub forgotten: Vec<String>,
    pub read_all: bool,
    /// « pas de check-lists pour ce vol » : plus de rappels ni d'oublis comptés
    pub disabled: bool,
    takeoff_at: Option<Instant>,
    /// Premier passage des rappels (pour reconnaître un lancement en vol).
    first_seen: bool,
    descent_since: Option<Instant>,
    parked_at: Option<Instant>,
    /// liste proposée par le copilote (« On fait la … ? ») en attente d'un oui ou d'un non
    pub proposed: Option<(String, Instant)>,
    /// moment où chaque liste a été proposée (ordre : DESCENT avant APPROACH…)
    reminded_at: std::collections::HashMap<String, Instant>,
    /// dernière liste lancée (évite de la relancer plusieurs fois de suite)
    last_start: Option<(String, Instant)>,
    /// liste reportée par le commandant (« pas tout de suite ») : « on l'annule » l'annule
    pub postponed: Option<(String, Instant)>,
    /// valeurs réelles pour les blancs ___ (mises à jour par l'application)
    pub fill: Fill,
    /// listes à ne proposer qu'au point d'arrêt (« la before takeoff, on la fera au point d'arrêt »)
    pub at_holding: Vec<String>,
}

impl Checklists {
    pub fn new(lists: Vec<List>, read_all: bool) -> Self {
        Checklists { lists, run: None, done: vec![], reminded: vec![], forgotten: vec![], read_all, disabled: false,
                     takeoff_at: None, first_seen: true, descent_since: None, parked_at: None, proposed: None,
                     reminded_at: Default::default(), last_start: None, postponed: None, at_holding: vec![], fill: Fill::default() }
    }

    /// Reconnaît « before takeoff checklist », « check-list avant décollage », « checklist » (la prochaine due).
    #[cfg(test)]
    pub fn find(&self, text: &str) -> Option<usize> {
        let low = text.to_lowercase().replace(['-', '’', '\''], " ");
        if !is_checklist_word(&low) { return None; }
        self.find_named(text).or_else(|| self.next_for_phase(false, true))
    }

    /// La liste nommée dans la phrase (sans repli sur « la prochaine »).
    pub fn find_named(&self, text: &str) -> Option<usize> {
        // « take off » / « take-off » = takeoff, « after landing » etc.
        let low = text.to_lowercase().replace(['-', '’', '\''], " ").replace("take off", "takeoff");
        let norm = |s: &str| s.to_lowercase().replace(['-', '_'], " ").replace("take off", "takeoff");
        let mut best: Option<(usize, usize)> = None;
        for (i, l) in self.lists.iter().enumerate() {
            for key in [norm(&l.name), norm(&l.fr), norm(&l.id)] {
                if !key.is_empty() && low.contains(&key) && best.is_none_or(|(_, n)| key.len() > n) { best = Some((i, key.len())); }
            }
        }
        // « la before checklist » : la prochaine liste « Before … » pas encore faite
        if best.is_none() && low.contains("before") {
            if let Some(i) = self.lists.iter().position(|l| l.id.starts_with("before") && !self.done.contains(&l.id)) { return Some(i); }
        }
        best.map(|(i, _)| i)
    }

    /// La prochaine liste de la phase : en vol, celles d'après le décollage ; au sol après l'atterrissage, celles
    /// de l'arrivée. Jamais une liste d'une phase déjà passée.
    pub fn next_for_phase(&self, airborne_done: bool, on_ground: bool) -> Option<usize> {
        let start = if !airborne_done { "preflight" } else if on_ground { "after_landing" } else { "after_takeoff" };
        let from = self.lists.iter().position(|l| l.id == start).unwrap_or(0);
        // avant le vol : jamais au-delà de la Before takeoff
        let until = if !airborne_done { self.lists.iter().position(|l| l.id == "after_takeoff").unwrap_or(self.lists.len()) } else { self.lists.len() };
        let skip_after_takeoff = airborne_done && !on_ground && self.lists.iter().position(|l| l.id == "descent")
            .is_some_and(|d| self.done.iter().any(|x| self.lists.iter().position(|l| l.id == *x).is_some_and(|p| p >= d)));
        self.lists.iter().enumerate().skip(from).take(until.saturating_sub(from))
            .find(|(_, l)| !self.done.contains(&l.id) && !self.forgotten.contains(&l.id) && !(skip_after_takeoff && l.id == "after_takeoff"))
            .map(|(i, _)| i)
    }

    /// « Préviens-moi quand il sera temps » : la liste sera proposée le moment venu.
    pub fn remind_later(&mut self, id: &str) {
        self.reminded.retain(|x| x != id);
        self.reminded_at.remove(id);
        self.proposed = None;
    }


    /// Lance une liste : le copilote fait son flow, puis commence la lecture.
    /// Élément en cours de lecture (pour le copilote et l'instructeur) : « LANDING DATA → VREF, MINIMUMS ».
    pub fn current_item(&self) -> Option<String> {
        let r = self.run.as_ref()?;
        let it = r.list.items.get(r.idx)?;
        Some(format!("{} : {} → {}", title(&r.list.name), it.first()?, it.get(1).cloned().unwrap_or_default()))
    }

    /// La phrase répond-elle à l'élément lu ? Une phrase longue sans aucun mot de l'élément (« obligé de descendre à
    /// 1800 pieds pour attraper l'ILS ») ou un « négatif, … » n'est pas une réponse : elle va au copilote.
    pub fn looks_like_answer(&self, text: &str) -> bool {
        let Some(r) = self.run.as_ref() else { return false };
        let Some(it) = r.list.items.get(r.idx) else { return false };
        let low = text.to_lowercase();
        let words: Vec<String> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
        let first = words.first().map(String::as_str).unwrap_or("");
        let item_words: Vec<String> = it.iter().take(2).flat_map(|x| x.to_lowercase().split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() >= 3).map(String::from).collect::<Vec<_>>()).collect();
        let stem = |w: &str| w.chars().take(4).collect::<String>();
        let shares = words.iter().filter(|w| w.chars().count() >= 3)
            .any(|w| item_words.iter().any(|i| stem(i) == stem(w)));
        if ["négatif", "negatif", "non"].contains(&first) && words.len() > 2 && !shares { return false; }
        // un nombre ne suffit que si l'élément attend une valeur (« ___ KILOS », « V1 ___ »)
        // (MCP, altimètres, trim… : réponse chiffrée même si la liste dit seulement SET, 10/12 19:38:17)
        let name = it.first().map(|x| x.to_lowercase()).unwrap_or_default();
        let wants_value = it.get(1).is_some_and(|x| x.contains("___"))
            || ["mcp", "altimeter", "trim", "landing data", "fuel", "pfd", "speeds"].iter().any(|k| name.contains(k));
        // carburant annoncé en tonnes ou en « kilos de carburant » (« 95 tonnes à bord » refusé, 27/12 11:10:05)
        let fuel_words = name.contains("fuel") && words.iter().any(|w| ["tonne", "carbur", "kilo", "kg", "pétrole"].iter().any(|k| w.starts_with(k)));
        words.len() <= 5 || shares || fuel_words || (wants_value && words.iter().any(|w| w.chars().all(|c| c.is_ascii_digit())))
    }

    pub fn start(&mut self, i: usize, raw: &Raw, squawk: Option<&str>) -> Vec<Out> {
        let list = self.lists[i].clone();
        // déjà en cours, ou lancée il y a moins de 10 s (bouton cliqué plusieurs fois) : rien
        // la même liste en cours (même en attente) : on ne la recommence pas, on la reprend
        if let Some(r) = self.run.as_mut().filter(|r| r.list.id == list.id) {
            if r.paused { r.paused = false; r.asked = None; r.not_before = Instant::now(); }
            return vec![];
        }
        if self.last_start.as_ref().is_some_and(|(id, t)| *id == list.id && t.elapsed() < Duration::from_secs(10)) { return vec![]; }
        self.last_start = Some((list.id.clone(), Instant::now()));
        self.proposed = None;
        let mut states = vec![ItemState::Todo; list.items.len()];
        if !self.read_all {
            // vérifié par X-Plane : coché sans être lu ; on revérifie après le flow
            for (k, st) in states.iter_mut().enumerate() {
                if let (_, _, Some(c)) = list.item(k) { if verify(c, raw, squawk).is_some_and(|(ok, _)| ok) { *st = ItemState::Auto; } }
            }
        }
        let mut out = vec![];
        if !list.flow.is_empty() { out.push(Out::Flow(list.flow.clone())); }
        out.push(Out::Say(format!("{} checklist.", title(&list.name))));
        self.run = Some(Run { list, states, idx: 0, asked: None, repeats: 0,
                              not_before: Instant::now() + Duration::from_millis(if out.len() > 1 { 3500 } else { 1500 }), paused: false });
        out
    }

    /// Avance la lecture (appelé souvent) : lit l'élément suivant ou termine la liste.
    pub fn tick(&mut self, raw: &Raw, squawk: Option<&str>, voice_busy: bool) -> Vec<Out> {
        let Some(run) = self.run.as_mut() else { return vec![] };
        if run.paused || voice_busy || Instant::now() < run.not_before { return vec![]; }
        if let Some(t) = run.asked {
            // pas de réponse en 30 s : on relit une fois, avec la réponse attendue, puis on attend sans insister
            if t.elapsed() > Duration::from_secs(30) && run.repeats == 0 {
                run.repeats = 1;
                run.asked = Some(Instant::now());
                let (c, r, _) = run.list.item(run.idx);
                let r = fill_blanks(r, &self.fill);
                let hint = r.replace("___", "").split(',').map(str::trim).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
                return vec![Out::Say(if hint.is_empty() { format!("{c} ?") } else { format!("{c} ? Réponse : {hint}.") })];
            }
            return vec![];
        }
        // éléments déjà conformes dans X-Plane : cochés sans être lus
        while run.idx < run.states.len() {
            if !self.read_all && run.states[run.idx] == ItemState::Todo {
                if let (_, _, Some(c)) = run.list.item(run.idx) {
                    if verify(c, raw, squawk).is_some_and(|(ok, _)| ok) { run.states[run.idx] = ItemState::Auto; }
                }
            }
            if run.states[run.idx] == ItemState::Todo { break; }
            run.idx += 1;
        }
        if run.idx >= run.states.len() {
            let name = title(&run.list.name);
            let id = run.list.id.clone();
            // éléments cochés d'après X-Plane sans être lus : annoncés, pour que le commandant sache ce qui a été vérifié
            let auto: Vec<String> = (0..run.states.len()).filter(|i| run.states[*i] == ItemState::Auto)
                .map(|i| { let (c, r, _) = run.list.item(i); format!("{c} {r}") }).collect();
            self.run = None;
            if !self.done.contains(&id) { self.done.push(id.clone()); }
            self.forgotten.retain(|f| *f != id);
            let pre = match auto.len() {
                0 => String::new(),
                1..=4 => format!("{} : vérifié{}. ", auto.join(", "), if auto.len() > 1 { "s" } else { "" }),
                n => format!("{n} éléments vérifiés automatiquement. "),
            };
            return vec![Out::Say(format!("{pre}{name} checklist completed."))];
        }
        let (c, _, _) = run.list.item(run.idx);
        run.asked = Some(Instant::now());
        run.repeats = 0;
        vec![Out::Say(format!("{c} ?"))]
    }

    /// Réponse du pilote à l'élément lu. Renvoie None si le message n'est pas pour la check-list.
    pub fn answer(&mut self, text: &str, raw: &Raw, squawk: Option<&str>) -> Option<Vec<Out>> {
        let low = text.to_lowercase();
        let run = self.run.as_mut()?;
        if run.paused {
            if low.contains("reprend") || low.contains("resume") || low.contains("continue") {
                run.paused = false;
                run.asked = None;
                run.not_before = Instant::now();
                return Some(vec![]);
            }
            // une réponse à l'élément lu reprend la liste d'elle-même
            run.asked?;
            run.paused = false;
        }
        if ["stop", "annule", "cancel", "abandonne"].iter().any(|k| low.contains(k)) {
            let name = title(&run.list.name);
            self.run = None;
            return Some(vec![Out::Say(format!("{name} checklist interrompue."))]);
        }
        if ["attente", "standby", "stand by", "pause", "attends", "on attend", "plus tard", "pas tout de suite", "pas maintenant"]
            .iter().any(|k| low.contains(k)) {
            run.paused = true;
            return Some(vec![Out::Say("Checklist en attente.".into())]);
        }
        run.asked?;
        let (_, resp, check) = run.list.item(run.idx);
        let resp = resp.to_string();
        run.asked = None;
        run.not_before = Instant::now() + Duration::from_millis(900);
        let i = run.idx;
        if let Some(c) = check {
            // autofrein : le 787 ne transmet pas toujours son réglage à X-Plane ; un réglage annoncé est accepté
            let said_setting = c.starts_with("autobrake") && (low.chars().any(|ch| ch.is_ascii_digit())
                || ["max", "arm", "armé", "armed", "activé", "set", "un", "deux", "trois", "quatre", "one", "two", "three", "tree", "four", "low", "medium", "med"].iter().any(|k| low.split_whitespace().any(|w| w.trim_matches('.') == *k)));
            if let Some((ok, seen)) = verify(c, raw, squawk).filter(|_| !said_setting) {
                if !ok && run.states[i] != ItemState::Mismatch {
                    // une seule remarque : si le pilote confirme, on passe (rien ne bloque)
                    run.states[i] = ItemState::Mismatch;
                    run.asked = Some(Instant::now());
                    let (ch, _, _) = run.list.item(i);
                    let resp = if resp.replace('_', "").trim().is_empty() { "un réglage".to_string() } else { resp.replace("___", "…") };
                    return Some(vec![Out::Say(format!("{ch} : je lis {seen}, attendu {resp}. Vérifie."))]);
                }
            }
        }
        run.states[i] = ItemState::Answered;
        run.idx += 1;
        Some(vec![])
    }

    /// Coche à la main l'élément lu (bouton de la page).
    /// Élément coché au bouton « ✓ Coché » de la page : renvoie son nom, pour le journal (des listes qui
    /// avançaient sans aucune réponse écrite, 19/12 22:09–22:13).
    pub fn tick_item(&mut self) -> Option<String> {
        let mut name = None;
        if let Some(run) = self.run.as_mut() {
            if run.idx < run.states.len() {
                name = Some(run.list.item(run.idx).0.to_string());
                run.states[run.idx] = ItemState::Answered; run.idx += 1;
            }
            run.asked = None;
            run.not_before = Instant::now();
        }
        name
    }

    pub fn stop(&mut self) { self.run = None; }

    /// Rappels : une liste due et pas faite est proposée une fois par le copilote.
    /// Une liste rappelée et toujours pas faite quand la suivante est due compte comme oubliée.
    pub fn reminders(&mut self, t: &Tracker, raw: &Raw, cleared_takeoff: bool, at_holding: bool) -> Vec<Out> {
        // une liste en cours de lecture suspend les rappels ; une liste en attente ne les bloque pas
        if self.disabled || self.run.as_ref().is_some_and(|r| !r.paused) { return vec![]; }
        let arrival = t.phase == crate::tracker::Phase::Approach;
        let on_ground = raw.g("on_ground") > 0.5;
        let gs_kt = raw.g("gs_ms") * 1.943_84;
        let agl_ft = raw.g("agl_m") * 3.2808;
        let vs = raw.g("vs_fpm");
        // ATC IA lancé en vol (déjà haut, pas de décollage vu) : les listes du départ sont derrière nous
        // (« On fait la After takeoff checklist ? » en reprise de vol, 01/01 17:42:17)
        if self.first_seen && t.s.is_some() {
            self.first_seen = false;
            if !on_ground && agl_ft > 3000.0 {
                let until = self.lists.iter().position(|l| l.id == "descent").unwrap_or(0);
                let ids: Vec<String> = self.lists.iter().take(until).map(|l| l.id.clone()).collect();
                for id in ids { if !self.done.contains(&id) { self.done.push(id); } }
            }
        }
        if !on_ground && self.takeoff_at.is_none() { self.takeoff_at = Some(Instant::now()); }
        if !on_ground && t.been_airborne && vs < -500.0 && agl_ft > 4000.0 { self.descent_since.get_or_insert(Instant::now()); }
        else if vs > -200.0 { self.descent_since = None; }
        let landed = t.been_airborne && on_ground;
        if landed && gs_kt < 1.0 && raw.g("park_brake") > 0.5 && raw.eng1_running < 0.5 { self.parked_at.get_or_insert(Instant::now()); }
        let descent_before = self.done.iter().any(|d| d == "descent")
            || self.reminded_at.get("descent").is_some_and(|t| t.elapsed() > Duration::from_secs(60));
        let due = |id: &str| -> bool {
            match id {
                "preflight" => !t.been_airborne && t.clr.ifr_clearance,
                "before_start" => !t.been_airborne && (t.clr.pushback || t.clr.taxi),
                "before_takeoff" => !t.been_airborne && on_ground && t.clr.taxi
                    // en roulant seulement si la Before start est faite (sinon au point d'arrêt) : les listes dans l'ordre
                    && (at_holding || cleared_takeoff || t.clr.lineup || (gs_kt > 3.0 && self.done.iter().any(|d| d == "before_start")
                        && !self.at_holding.iter().any(|x| x == "before_takeoff"))),
                "after_takeoff" => !on_ground && agl_ft > 3000.0 && self.takeoff_at.is_some_and(|a| a.elapsed() > Duration::from_secs(90)) && raw.g("flaps") < 0.03,
                // seulement en vraie descente vers la destination (proposée à 10 000 ft en début de vol, 19/12 21:34:19)
                "descent" => t.been_airborne && !on_ground && t.phase != crate::tracker::Phase::Departure
                    && t.s.as_ref().is_some_and(|s| s.dist_dest_nm.is_none_or(|d| d < 150.0))
                    && self.descent_since.is_some_and(|d| d.elapsed() > Duration::from_secs(20)),
                // APPROACH après la DESCENT (proposée depuis au moins une minute, ou faite)
                "approach" => arrival && !on_ground && (t.clr.approach || (raw.alt_ft < 10000.0 && vs < -300.0))
                    && descent_before,
                "landing" => arrival && !on_ground && (raw.g("gear_down") > 0.5 || crate::copilot::flap_deg(raw.g("flaps")) >= 20.0)
                    && t.s.as_ref().and_then(|s| s.dist_dest_nm).is_some_and(|d| d < 15.0),
                "after_landing" => landed && gs_kt < 30.0,
                "parking" => self.parked_at.is_some(),
                "securing" => self.parked_at.is_some_and(|p| p.elapsed() > Duration::from_secs(120)) && self.done.iter().any(|d| d == "parking"),
                _ => false,
            }
        };
        let mut out = vec![];
        let current = self.run.as_ref().map(|r| r.list.id.clone());
        // liste repoussée (« plus tard ») : reproposée une fois, 90 s après, si elle a encore lieu d'être
        if let Some((pid, at)) = self.postponed.clone() {
            let still = match pid.as_str() {
                "preflight" | "before_start" | "before_takeoff" => !t.been_airborne,
                "descent" | "approach" | "landing" => t.been_airborne && !on_ground,
                _ => true,
            };
            if !still || self.done.contains(&pid) { self.postponed = None; }
            else if at.elapsed() > Duration::from_secs(90) && current.is_none() && self.proposed.is_none() {
                self.postponed = None;
                if let Some(l) = self.lists.iter().find(|l| l.id == pid) {
                    let name = title(&l.name);
                    self.proposed = Some((pid.clone(), Instant::now()));
                    return vec![Out::Say(format!("On fait la {name} checklist maintenant ?"))];
                }
            }
        }
        // Before start proposée au repoussage et pas faite : rappelée une seconde fois au début du roulage
        let bs = "before_start".to_string();
        if !t.been_airborne && on_ground && t.clr.taxi && gs_kt > 3.0 && self.reminded.contains(&bs) && !self.done.contains(&bs)
            && current.as_ref() != Some(&bs) && !self.reminded_at.contains_key("before_start#2")
            && self.lists.iter().any(|l| l.id == bs) {
            self.reminded_at.insert("before_start#2".into(), Instant::now());
            self.proposed = Some((bs.clone(), Instant::now()));
            let name = self.lists.iter().find(|l| l.id == bs).map(|l| title(&l.name)).unwrap_or_default();
            return vec![Out::Say(format!("On n'a pas fait la {name} checklist : on la fait ?"))];
        }
        let ids: Vec<(String, String)> = self.lists.iter().map(|l| (l.id.clone(), l.name.clone())).collect();
        for (k, (id, name)) in ids.iter().enumerate() {
            if self.done.contains(id) || current.as_ref() == Some(id) || !due(id) { continue; }
            // les listes précédentes rappelées et jamais faites sont oubliées
            for (prev, _) in &ids[..k] {
                if self.reminded.contains(prev) && !self.done.contains(prev) && !self.forgotten.contains(prev) { self.forgotten.push(prev.clone()); }
            }
            if !self.reminded.contains(id) {
                self.reminded.push(id.clone());
                self.reminded_at.insert(id.clone(), Instant::now());
                self.proposed = Some((id.clone(), Instant::now()));
                // une seule proposition à la fois : la liste la plus avancée qui est due
                out.clear();
                out.push(Out::Say(format!("On fait la {} checklist ?", title(name))));
            }
        }
        out
    }

    /// Fin de vol : les listes rappelées jamais faites sont oubliées.
    pub fn close_flight(&mut self) {
        if self.disabled { self.forgotten.clear(); return; }
        for r in self.reminded.clone() { if !self.done.contains(&r) && !self.forgotten.contains(&r) { self.forgotten.push(r); } }
    }

    pub fn status(&self) -> Value {
        let lists: Vec<Value> = self.lists.iter().map(|l| json!({ "id": l.id, "name": l.name,
            "done": self.done.contains(&l.id), "forgotten": self.forgotten.contains(&l.id) })).collect();
        let run = self.run.as_ref().map(|r| json!({
            "name": r.list.name, "idx": r.idx, "paused": r.paused,
            "items": r.list.items.iter().enumerate().map(|(k, _)| {
                let (c, resp, _) = r.list.item(k);
                json!({ "c": c, "r": fill_blanks(resp, &self.fill), "x": explain(&r.list.id, c),
                        "s": match r.states[k] { ItemState::Todo => "todo", ItemState::Auto => "auto",
                        ItemState::Answered => "ok", ItemState::Mismatch => "ecart" } })
            }).collect::<Vec<_>>() }));
        json!({ "lists": lists, "run": run })
    }

    /// Élément en cours pour le bandeau X-Plane : (« Fuel ? », « 19700 KILOS, ON BOARD », explication).
    pub fn banner_item(&self) -> Option<(String, String, String)> {
        let r = self.run.as_ref().filter(|r| !r.paused && r.idx < r.list.items.len())?;
        let (c, resp, _) = r.list.item(r.idx);
        Some((format!("{} · {c}", title(&r.list.name)), fill_blanks(resp, &self.fill), explain(&r.list.id, c).to_string()))
    }

    /// Pour l'instructeur : listes faites, liste en cours et élément lu.
    pub fn for_coach(&self) -> Value {
        json!({
            "faites": self.done, "oubliees": self.forgotten,
            "en_cours": self.run.as_ref().map(|r| json!({ "liste": r.list.name, "en_attente": r.paused,
                "element_lu": (r.idx < r.list.items.len()).then(|| r.list.item(r.idx).0.to_string()),
                "reponse_attendue": (r.idx < r.list.items.len()).then(|| fill_blanks(r.list.item(r.idx).1, &self.fill)),
                "explication": (r.idx < r.list.items.len()).then(|| explain(&r.list.id, r.list.item(r.idx).0)) })),
            "prochaine_dans_l_ordre": self.lists.iter().find(|l| !self.done.contains(&l.id)).map(|l| l.name.clone()),
        })
    }

    pub fn summary(&self) -> Value {
        if self.disabled { return json!({ "desactivees_pour_ce_vol": true, "faites": self.done }); }
        json!({ "faites": self.done, "oubliees": self.forgotten })
    }
}

/// « checklist », « check-list », « cheklist », « tchèque liste »…
pub fn is_checklist_word(text: &str) -> bool {
    let compact = text.to_lowercase().replace(['-', ' ', '’', '\''], "");
    ["checklist", "cheklist", "checkliste", "tchèqueliste", "chèqueliste", "tcheckliste", "checkist"].iter().any(|k| compact.contains(k))
}

/// « pas de check-lists », « sans check-list » : désactiver pour ce vol.
pub fn is_no_checklist(text: &str) -> bool {
    // une phrase explicite (« pas de check-lists pour ce vol », « plus de check-lists », « sans check-list »),
    // pas un refus d'UNE liste (« on fait pas une check list de descente pour une montée »)
    let low = text.to_lowercase().replace(['-', '’'], " ");
    let low = regex::Regex::new(r"ch?e?c?k\s?lists?").map(|re| re.replace_all(&low, "check list").into_owned()).unwrap_or(low);
    !low.contains("reprend") && [
        "pas de check list", "plus de check list", "sans check list", "aucune check list", "pas de check lists",
        "plus de check lists", "on ne fait pas les check list", "on fait pas les check list", "désactive les check list",
    ].iter().any(|k| low.contains(k))
}

/// « BEFORE TAKEOFF » → « Before takeoff ».
pub fn title(name: &str) -> String {
    let l = name.to_lowercase();
    let mut c = l.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[cfg(test)]
mod answer_tests {
    use super::*;
    #[test]
    fn phrase_hors_sujet() {
        let v: Vec<List> = serde_yaml::from_str(DEFAULT).unwrap();
        let mut c = Checklists::new(v, true);
        let i = c.lists.iter().position(|l| l.id == "landing").unwrap();
        let r = Raw::default();
        c.start(i, &r, None);
        c.run.as_mut().unwrap().asked = Some(Instant::now());
        assert!(!c.looks_like_answer("obligé de descendre à 1800 pieds pour attraper l'ILS pour l'atterrissage"));
        assert!(!c.looks_like_answer("négatif on fait la before checklist d'abord"));
        c.run.as_mut().unwrap().idx = c.run.as_ref().unwrap().list.items.iter().position(|it| it[0].to_lowercase().contains("cabin")).unwrap_or(0);
        assert!(c.looks_like_answer("Cabin call given"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn raw(pairs: &[(&'static str, f64)]) -> Raw {
        let mut r = Raw::default();
        for (k, v) in pairs { r.all.insert(*k, *v); }
        r.on_ground = r.g("on_ground");
        r
    }
    #[test]
    fn listes_livrees() {
        let v: Vec<List> = serde_yaml::from_str(DEFAULT).unwrap();
        assert_eq!(v.len(), 10);
        assert_eq!(v[2].name, "BEFORE TAKEOFF");
        let c = Checklists::new(v, false);
        assert_eq!(c.find("Copilote, before takeoff checklist"), Some(2));
        assert_eq!(c.find("check-list après atterrissage"), Some(7));
        assert_eq!(c.find("after landing checklist"), Some(7));
        assert_eq!(c.find("landing checklist"), Some(6));
        assert_eq!(c.find("checklist"), Some(0));
        assert_eq!(c.find("volets 5"), None);
        // en vol : « la checklist suivante » = la prochaine de la phase, jamais une d'avant le décollage
        assert_eq!(c.next_for_phase(true, false).map(|i| c.lists[i].id.clone()).as_deref(), Some("after_takeoff"));
        assert_eq!(c.next_for_phase(true, true).map(|i| c.lists[i].id.clone()).as_deref(), Some("after_landing"));
        assert_eq!(c.find_named("checklist before take off").map(|i| c.lists[i].id.clone()).as_deref(), Some("before_takeoff"));
        let mut d = Checklists::new(serde_yaml::from_str(DEFAULT).unwrap(), false);
        for id in ["preflight", "before_start", "before_takeoff"] { d.done.push(id.into()); }
        assert_eq!(d.next_for_phase(false, true), None);
    }
    #[test]
    fn verifications() {
        let r = raw(&[("flaps", 4.0 / 9.0), ("gear_down", 1.0), ("speedbrake", -0.5), ("xpdr", 4521.0), ("xpdr_mode", 3.0)]);
        assert_eq!(verify("flaps:takeoff", &r, None), Some((true, "15".into())));
        assert_eq!(verify("flaps:up", &r, None), Some((false, "15".into())));
        assert_eq!(verify("gear:down", &r, None), Some((true, "DOWN".into())));
        assert_eq!(verify("speedbrake:armed", &r, None), Some((true, "ARMED".into())));
        assert_eq!(verify("xpdr_code", &r, Some("4521")), Some((true, "4521".into())));
        assert_eq!(verify("xpdr_code", &r, None), None);
        assert_eq!(verify("xpdr:on", &r, None).map(|x| x.0), Some(true));
        assert_eq!(verify("baro:qnh", &r, None), None);
    }
    #[test]
    fn volets_et_desactivation() {
        use crate::copilot::flap_deg;
        assert_eq!(flap_deg(0.0), 0.0);
        assert_eq!(flap_deg(0.22), 5.0);
        assert_eq!(flap_deg(4.0 / 9.0), 15.0);
        assert_eq!(flap_deg(1.0), 30.0);
        assert!(is_no_checklist("non pas de cheklist"));
        assert!(is_no_checklist("Copilote, pas de check-lists pour ce vol"));
        assert!(!is_no_checklist("reprends la checklist"));
        assert!(!is_no_checklist("before takeoff checklist"));
        assert!(!is_no_checklist("Négatif. On est en montée. On fait pas une check list de descente pour une montée."));
    }
    #[test]
    fn relance_et_reprise() {
        let v: Vec<List> = serde_yaml::from_str(DEFAULT).unwrap();
        let mut c = Checklists::new(v, false);
        let r = raw(&[]);
        c.start(0, &r, None);
        c.run.as_mut().unwrap().not_before = Instant::now();
        assert_eq!(c.tick(&r, None, false), vec![Out::Say("Inspections and security ?".into())]);
        // pas de réponse : relance avec la réponse attendue
        c.run.as_mut().unwrap().asked = Some(Instant::now() - Duration::from_secs(31));
        assert_eq!(c.tick(&r, None, false), vec![Out::Say("Inspections and security ? Réponse : COMPLETED.".into())]);
        // en attente, une réponse reprend la liste
        c.run.as_mut().unwrap().paused = true;
        assert_eq!(c.answer("completed", &r, None), Some(vec![]));
        assert!(!c.run.as_ref().unwrap().paused);
        assert_eq!(c.run.as_ref().unwrap().idx, 1);
    }
    #[test]
    fn attente_et_double_lancement() {
        let v: Vec<List> = serde_yaml::from_str(DEFAULT).unwrap();
        let mut c = Checklists::new(v, false);
        let r = raw(&[]);
        assert!(!c.start(0, &r, None).is_empty());
        // deuxième clic sur le même bouton : rien
        assert!(c.start(0, &r, None).is_empty());
        c.run.as_mut().unwrap().not_before = Instant::now();
        c.tick(&r, None, false);
        // « on a dit on attend » : la liste se met en attente, ce n'est pas une réponse
        assert_eq!(c.answer("On a dit on attend.", &r, None), Some(vec![Out::Say("Checklist en attente.".into())]));
        assert_eq!(c.run.as_ref().unwrap().idx, 0);
    }
    #[test]
    fn blancs_remplis() {
        let f = Fill { hdg: Some(62.6), baro_inhg: Some(30.12), fuel_kg: Some(19_734.0), v1: Some(132.0), vr: Some(149.0),
                       v2: Some(159.0), mcp_alt: Some(10000.0), autobrake: Some("3".into()), hpa: false };
        assert_eq!(fill_blanks("HEADING ___, ALTIMETER ___", &f), "HEADING 063, ALTIMETER 30.12");
        let fr = Fill { hpa: true, baro_inhg: Some(28.88), ..f.clone() };
        assert_eq!(fill_blanks("ALTIMETER ___", &fr), "ALTIMETER 978");
        assert_eq!(fill_blanks("V1 ___, VR ___, V2 ___", &f), "V1 132, VR 149, V2 159");
        assert_eq!(fill_blanks("___ KILOS, ON BOARD", &f), "19700 KILOS, ON BOARD");
        assert_eq!(fill_blanks("___ UNITS, ZERO, ZERO", &f), "___ UNITS, ZERO, ZERO");
        assert_eq!(fill_blanks("___", &f), "3");
        assert_eq!(fill_blanks("V2 ___, LNAV VNAV ___, ALTITUDE ___", &Fill::default()), "V2 ___, LNAV VNAV ARMED, ALTITUDE ___");
        let v: Vec<List> = serde_yaml::from_str(DEFAULT).unwrap();
        for l in &v { for k in 0..l.items.len() { assert!(!explain(&l.id, l.item(k).0).is_empty(), "{} {}", l.id, l.item(k).0); } }
    }

    #[test]
    fn lecture_complete() {
        let v: Vec<List> = serde_yaml::from_str(DEFAULT).unwrap();
        let mut c = Checklists::new(v, false);
        // AFTER TAKEOFF : train sorti (écart), volets rentrés (coché seul)
        let r = raw(&[("gear_down", 1.0), ("flaps", 0.0)]);
        let i = c.find("after takeoff checklist").unwrap();
        let out = c.start(i, &r, None);
        assert!(matches!(&out[0], Out::Flow(f) if f == &vec!["feux_roulage_off".to_string()]));
        c.run.as_mut().unwrap().not_before = Instant::now();
        assert_eq!(c.tick(&r, None, false), vec![Out::Say("Landing gear ?".into())]);
        let o = c.answer("up", &r, None).unwrap();
        assert_eq!(o, vec![Out::Say("Landing gear : je lis DOWN, attendu UP. Vérifie.".into())]);
        // le pilote confirme : on passe, les volets sont cochés seuls, la liste se termine
        assert_eq!(c.answer("up", &r, None).unwrap(), vec![]);
        c.run.as_mut().unwrap().not_before = Instant::now();
        assert_eq!(c.tick(&r, None, false), vec![Out::Say("Flaps UP : vérifié. After takeoff checklist completed.".into())]);
        assert!(c.done.contains(&"after_takeoff".to_string()));
        assert!(c.answer("up", &r, None).is_none());
    }
}
