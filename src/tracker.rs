//! Suivi du vol : phase, autorisations reçues, surveillance des écarts.
//!
//! La partie « règles strictes », sans IA : quand le contrôleur doit remarquer
//! quelque chose, on produit un événement texte transmis au cerveau ATC.
use crate::airport::{Airport, M_TO_NM};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::{Duration, Instant};

#[derive(Serialize, Default, Clone, Debug)]
pub struct Clearances {
    pub ifr_clearance: bool,
    pub pushback: bool,
    pub taxi: bool,
    pub lineup: bool,
    pub takeoff: bool,
    pub landing: bool,
    /// roulage vers le parking obtenu après l'atterrissage
    #[serde(default)]
    pub taxi_in: bool,
    pub runway: Option<String>,
    pub altitude_ft: Option<i64>,
    pub heading: Option<i64>,
    pub squawk: Option<String>,
    pub next_frequency: Option<f64>,
    /// autorisé pour l'approche (descente sur l'ILS : plus de surveillance d'altitude)
    #[serde(default)]
    pub approach: bool,
    /// « descendez via la STAR » : descente selon les contraintes publiées
    #[serde(default)]
    pub via_star: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum Phase { Parked, TaxiOut, TakeoffRoll, Departure, Enroute, Approach, LandingRoll, TaxiIn, Arrived }

/// État enrichi de l'avion.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub on_ground: bool,
    pub gs_kt: f64,
    pub agl_ft: f64,
    pub alt_ft: f64,
    pub ias: f64,
    pub vs_fpm: f64,
    pub hdg_mag: f64,
    pub com1_mhz: f64,
    pub xpdr: String,
    pub park_brake: bool,
    pub engines: bool,
    pub paused: bool,
    pub dist_origin_nm: Option<f64>,
    pub dist_dest_nm: Option<f64>,
    pub near_airport: Option<String>,
    pub runway: Option<String>,
    pub runway_aligned: Option<String>,
}

/// Un écart du pilote, gardé en mémoire et transmis à tous les contrôleurs
/// tant qu'il n'a pas été traité.
#[derive(Serialize, Clone, Debug)]
pub struct Incident {
    pub kind: String,
    pub detail: String,
    pub heure: String,
    pub traite: bool,
}

pub struct Tracker {
    /// dernière remise de gaz (ou touch-and-go) : pas de « courte finale » pendant la remontée qui suit
    pub ga_at: Option<std::time::Instant>,
    pub origin: Option<Airport>,
    pub dest: Option<Airport>,
    pub clr: Clearances,
    pub phase: Phase,
    pub been_airborne: bool,
    pub s: Option<State>,
    fired: HashSet<String>,
    dev_since: Option<Instant>,
    /// dernière nouvelle altitude autorisée : le pilote a le temps de l'afficher avant une alerte d'écart
    alt_set_at: Option<Instant>,
    /// altitude de l'avion au moment de la nouvelle clairance (au-dessus : c'est une descente, pas un dépassement)
    alt_at_clearance: Option<f64>,
    squawk_time: Option<Instant>,
    pub incidents: Vec<Incident>,
    /// nouveaux incidents depuis le dernier appel (pour l'instructeur)
    pub new_incidents: Vec<String>,
    /// vol vers le même aéroport (tour de piste, KLAX -> KLAX) : on ne passe en approche qu'au retour
    returning: bool,
    /// vol qui revient à son aéroport de départ : distance maximale atteinte et heure du décollage
    max_dist_origin: f64,
    airborne_at: Option<Instant>,
    /// l'avion a été vu au sol dans cette session (sinon la session a commencé en vol : c'est une arrivée)
    seen_ground: bool,
    /// début du contact au sol / du vol en cours (un toucher de queue ou un rebond n'est pas un atterrissage)
    ground_since: Option<Instant>,
    lift_since: Option<Instant>,
    /// position au parking au départ (pour ramener l'avion à sa place)
    pub parking: Option<(f64, f64)>,
    /// altitude autorisée effectivement atteinte (on ne signale « sous l'altitude » qu'après l'avoir atteinte)
    reached_alt: Option<i64>,
}

impl Tracker {
    pub fn new(origin: Option<Airport>, dest: Option<Airport>) -> Self {
        Tracker { origin, dest, clr: Clearances::default(), phase: Phase::Parked, been_airborne: false,
                  s: None, ga_at: None, fired: HashSet::new(), dev_since: None, alt_set_at: None, alt_at_clearance: None, squawk_time: None,
                  incidents: vec![], new_incidents: vec![], returning: false, parking: None, reached_alt: None,
                  max_dist_origin: 0.0, airborne_at: None, seen_ground: false,
                  ground_since: None, lift_since: None }
    }

    /// Applique les autorisations renvoyées par le contrôleur IA (champ "set").
    pub fn apply(&mut self, set: &Value) {
        let Some(m) = set.as_object() else { return };
        let b = |k: &str| m.get(k).and_then(|v| v.as_bool());
        let n = |k: &str| m.get(k).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())));
        let c = &mut self.clr;
        if b("incident_resolved") == Some(true) {
            for i in self.incidents.iter_mut() { i.traite = true; }
        }
        // l'IA ne fait qu'accorder : une autorisation n'est retirée que si le contrôleur l'annule en clair
        // (sinon un « false » oublié efface le roulage ou le décollage, et l'instructeur se trompe)
        let after = self.been_airborne;
        if b("ifr_clearance") == Some(true) { c.ifr_clearance = true; }
        if b("pushback") == Some(true) { c.pushback = true; }
        if b("taxi") == Some(true) { if after { c.taxi_in = true; } else { c.taxi = true; } }
        if b("lineup") == Some(true) { c.lineup = true; }
        if b("takeoff") == Some(true) { c.takeoff = true; }
        if b("landing") == Some(true) { c.landing = true; }
        if b("approach") == Some(true) { c.approach = true; }
        if b("via_star") == Some(true) { c.via_star = true; }
        if let Some(v) = m.get("runway").and_then(|v| v.as_str()) { c.runway = Some(v.to_string()); }
        if let Some(v) = n("heading") { c.heading = Some(v as i64); }
        if let Some(v) = n("next_frequency") {
            c.next_frequency = Some(v);
            // en vol, renvoyé à l'Approche ou au Départ (après une remise de gaz) : l'atterrissage n'est plus autorisé
            let in_air = self.s.as_ref().is_some_and(|s| !s.on_ground);
            let to_radar = [self.dest.as_ref(), self.origin.as_ref()].into_iter().flatten()
                .any(|a| ["APP", "DEP"].iter().any(|k| a.freq_of(&[*k]).is_some_and(|f| (f - v).abs() < 0.004)));
            if after && in_air && to_radar { c.landing = false; }
            // « contactez la Tour » en arrivée : le transfert est donné, le radar ne le redemande plus
            if after && self.dest.as_ref().and_then(|a| a.freq_of(&["TWR"])).is_some_and(|t| (t - v).abs() < 0.004) {
                self.fired.insert("handoff_twr".into());
            }
        }
        if let Some(v) = n("altitude_ft") {
            if c.altitude_ft != Some(v as i64) {
                self.fired.retain(|f| !f.starts_with("alt"));
                self.dev_since = None;
                self.alt_set_at = Some(Instant::now());
                self.alt_at_clearance = self.s.as_ref().map(|s| s.alt_ft);
            }
            c.altitude_ft = Some(v as i64);
        }
        let sq = m.get("squawk").and_then(|v| v.as_str().map(String::from).or_else(|| v.as_i64().map(|i| i.to_string())));
        if let Some(sq) = sq {
            let sq = format!("{:0>4}", sq);
            if c.squawk.as_deref() != Some(sq.as_str()) {
                self.squawk_time = Some(Instant::now());
                self.fired.remove("squawk");
            }
            c.squawk = Some(sq);
        }
    }

    /// Reprend l'état du vol d'une session précédente (configuration enregistrée en plein vol).
    pub fn take_state(&mut self, old: &Tracker) {
        self.clr = old.clr.clone();
        self.phase = old.phase;
        self.been_airborne = old.been_airborne;
        self.fired = old.fired.clone();
        self.squawk_time = old.squawk_time;
        self.incidents = old.incidents.clone();
        self.returning = old.returning;
        self.max_dist_origin = old.max_dist_origin;
        self.airborne_at = old.airborne_at;
        self.seen_ground = old.seen_ground;
        self.parking = old.parking;
        self.reached_alt = old.reached_alt;
    }

    /// Autorisations déduites de ce que le contrôleur a DIT, au cas où l'IA aurait oublié de les noter dans "set"
    /// (sinon le radar accuse le pilote à tort : « décollage sans autorisation » après « autorisé décollage »).
    pub fn apply_from_text(&mut self, say: &str) {
        let low = say.to_lowercase();
        // refus ou attente : on ne déduit rien
        if ["négatif", "pas autorisé", "non autorisé", "ne pas ", "n'êtes pas"].iter().any(|k| low.contains(k)) { return; }
        let after = self.been_airborne;
        let c = &mut self.clr;
        let has = |k: &str| low.contains(k);
        if has("annulez") || has("annulé") {
            if has("décollage") { c.takeoff = false; }
            if has("atterrissage") { c.landing = false; }
            if has("approche") { c.approach = false; }
            return;
        }
        if after {
            if has("roulez") || has("roulage approuvé") || has("roulage autorisé") { c.taxi_in = true; }
        } else if has("repoussage approuvé") || has("repoussage autorisé") || has("mise en route approuvée") { c.pushback = true; }
        if !after && (has("roulez") || has("roulage approuvé") || has("roulage autorisé")) { c.taxi = true; c.pushback = true; }
        if has("alignez-vous") || has("alignez vous") || has("autorisé à vous aligner") { c.lineup = true; }
        if (has("autorisé décollage") || has("autorisé au décollage") || has("autorisé à décoller")) && !has("après") {
            c.takeoff = true; c.lineup = true;
        }
        if has("autorisé approche") || has("autorisé pour l'approche") || has("autorisé à l'approche")
            || has("autorisé ils") || has("autorisé pour l'ils") || has("cleared ils") || has("cleared for the ils")
            || has("cleared approach") { c.approach = true; }
        if has("descendez via") || has("descente via") || has("via la star") || has("via l'arrivée")
            || has("descend via") { c.via_star = true; }
        if has("autorisé atterrissage") || has("autorisé à l'atterrissage") || has("autorisé à atterrir") { c.landing = true; }
    }

    fn enrich(&self, r: &crate::xplane::Raw) -> State {
        let dist = |a: &Option<Airport>| a.as_ref().map(|a| crate::airport::haversine_m(r.lat, r.lon, a.lat, a.lon) * M_TO_NM);
        let (dorig, ddest) = (dist(&self.origin), dist(&self.dest));
        let near = if dorig.is_some_and(|d| d < 5.0) { self.origin.as_ref() }
                   else if ddest.is_some_and(|d| d < 5.0) { self.dest.as_ref() } else { None };
        State {
            // au sol selon X-Plane, ou immobile près du sol : au chargement d'un vol, X-Plane donne parfois
            // « pas au sol » quelques instants alors que l'avion est posé au parking (3.6.4)
            on_ground: r.on_ground > 0.5 || (r.gs_ms * 1.94384 < 5.0 && r.ias < 40.0 && r.agl_m * 3.28084 < 60.0),
            gs_kt: r.gs_ms * 1.94384,
            agl_ft: r.agl_m * 3.28084,
            alt_ft: r.alt_ft,
            ias: r.ias,
            vs_fpm: r.vs_fpm,
            hdg_mag: r.hdg_mag,
            com1_mhz: (r.com1_khz).round() / 1000.0,
            xpdr: format!("{:04}", r.xpdr.round() as i64),
            // frein de parking : seulement à l'arrêt (le Magknight laisse parfois la valeur à 1 en roulant)
            park_brake: r.park_brake > 0.5 && r.gs_ms * 1.94384 < 1.0,
            engines: r.eng1_running > 0.5,
            paused: r.paused > 0.5,
            dist_origin_nm: dorig,
            dist_dest_nm: ddest,
            near_airport: near.map(|a| a.icao.clone()),
            runway: near.and_then(|a| a.runway_at(r.lat, r.lon, None)),
            runway_aligned: near.and_then(|a| a.runway_at(r.lat, r.lon, Some(r.hdg_true))),
        }
    }

    fn compute_phase(&mut self, s: &State) -> Phase {
        if s.on_ground {
            self.seen_ground = true;
            self.lift_since = None;
            let on_ground_for = self.ground_since.get_or_insert_with(Instant::now).elapsed();
            // après le vol : il faut 3 s de contact continu pour parler d'atterrissage (rebond, toucher de queue)
            if self.been_airborne && on_ground_for < Duration::from_secs(3) { return self.phase; }
            if self.been_airborne {
                if s.gs_kt > 40.0 { return Phase::LandingRoll; }
                if s.gs_kt < 1.0 && s.park_brake { return Phase::Arrived; }
                return Phase::TaxiIn;
            }
            if s.runway_aligned.is_some() && s.ias > 40.0 { return Phase::TakeoffRoll; }
            if s.gs_kt > 2.0 { return Phase::TaxiOut; }
            return self.phase;
        }
        self.ground_since = None;
        if !self.been_airborne {
            // décollage confirmé seulement après 20 s en l'air ou 300 ft sol : avant, un contact (queue qui touche,
            // rebond à la rotation) n'est pas un atterrissage
            let lift = *self.lift_since.get_or_insert_with(Instant::now);
            if lift.elapsed() < Duration::from_secs(20) && s.agl_ft < 300.0 && self.seen_ground { return Phase::Departure; }
            self.been_airborne = true;
        }
        let flown = self.airborne_at.get_or_insert_with(Instant::now).elapsed();
        let same = matches!((&self.origin, &self.dest), (Some(o), Some(d)) if o.icao == d.icao);
        if same && !self.returning {
            // retour vers l'aéroport de départ. Pas sur une simple correction d'altitude après le décollage :
            // il faut s'être éloigné puis revenir, ou voler depuis 12 min et redescendre, ou une autorisation d'arrivée.
            let d = s.dist_origin_nm.unwrap_or(0.0);
            self.max_dist_origin = self.max_dist_origin.max(d);
            let came_back = self.max_dist_origin > 25.0 && d < self.max_dist_origin - 5.0;
            let long_descent = flown > Duration::from_secs(12 * 60) && s.vs_fpm < -500.0;
            // un tour de 15 minutes autour de l'aéroport : on est sur le retour (STAR, approche)
            let long_flight = flown > Duration::from_secs(15 * 60);
            let cleared = self.clr.approach || self.clr.via_star || self.clr.landing;
            if came_back || long_descent || long_flight || cleared || !self.seen_ground { self.returning = true; } else { return Phase::Departure; }
        }
        if s.dist_dest_nm.is_some_and(|d| d < 40.0) && s.alt_ft < 15000.0 { return Phase::Approach; }
        if s.dist_origin_nm.is_some_and(|d| d < 30.0) && s.agl_ft < 10000.0 { return Phase::Departure; }
        Phase::Enroute
    }

    /// Temps de vol depuis le décollage.
    pub fn flown(&self) -> Option<Duration> {
        self.airborne_at.map(|t| t.elapsed())
    }

    pub fn has_fired(&self, key: &str) -> bool { self.fired.contains(key) }

    /// Remise de gaz : l'approche recommence. Autorisations d'approche et d'atterrissage annulées, transfert à la
    /// Tour et alerte « courte finale » de nouveau possibles pour la prochaine approche.
    pub fn go_around(&mut self) {
        self.ga_at = Some(std::time::Instant::now());
        self.clr.approach = false;
        self.clr.landing = false;
        // un transfert au Sol donné au toucher (touch-and-go) ne vaut plus
        let gnd = self.dest.as_ref().and_then(|a| a.freq_of(&["GND"]));
        if let (Some(n), Some(g)) = (self.clr.next_frequency, gnd) { if (n - g).abs() < 0.004 { self.clr.next_frequency = None; } }
        for k in ["handoff_twr", "no_landing_clr", "landed"] { self.fired.remove(k); }
    }

    /// Événement déjà traité par le contrôleur lui-même (ex. transfert à la Tour déjà donné).
    pub fn mark_fired(&mut self, key: &str) { self.fired.insert(key.to_string()); }

    fn once(&mut self, key: String, msg: String, ev: &mut Vec<String>) -> bool {
        let new = self.fired.insert(key);
        if new { ev.push(msg); }
        new
    }

    /// Écart signalé de l'extérieur (alerte relief de TerrainRadar…), noté pour le débriefing.
    pub fn note_incident(&mut self, kind: &str, detail: String) { self.incident(kind, detail); }

    fn incident(&mut self, kind: &str, detail: String) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() % 86400).unwrap_or(0);
        self.incidents.push(Incident { kind: kind.into(), detail, heure: format!("{:02}:{:02}Z", t / 3600, (t / 60) % 60), traite: false });
        self.new_incidents.push(kind.into());
    }

    pub fn open_incidents(&self) -> Vec<&Incident> {
        self.incidents.iter().filter(|i| !i.traite).collect()
    }

    /// Met à jour l'état ; renvoie les événements que l'ATC doit traiter.
    pub fn update(&mut self, raw: &crate::xplane::Raw) -> Vec<String> {
        let s = self.enrich(raw);
        let prev = self.phase;
        if self.parking.is_none() && s.on_ground && !self.been_airborne && s.gs_kt < 1.0 {
            self.parking = Some((raw.g("lat"), raw.g("lon")));
        }
        self.phase = self.compute_phase(&s);
        self.s = Some(s.clone());
        let mut ev = vec![];
        if s.paused { return ev; }
        let c = self.clr.clone();
        let fmt_f = |f: Option<f64>| f.map(|f| format!(" sur {f:.3}.")).unwrap_or_else(|| ".".into());

        // --- au sol, avant le départ
        if !self.been_airborne && s.on_ground {
            // (vol commencé au point d'arrêt ou sur la piste : l'alignement ou le décollage autorisent le mouvement)
            if s.gs_kt > 5.0 && !(c.taxi || c.pushback || c.lineup || c.takeoff)
                && self.once("taxi_noclr".into(), "L'avion se déplace au sol SANS autorisation de repoussage ni de \
                    roulage. Réagis (arrêt immédiat, demande d'explication).".into(), &mut ev) {
                self.incident("roulage_sans_autorisation", "déplacement au sol sans autorisation de repoussage ni de roulage".into());
            }
            if let Some(r) = &s.runway {
                if !(c.lineup || c.takeoff) && s.gs_kt > 1.0
                    && self.once(format!("incursion_{r}"), format!("L'avion entre sur la piste {r} SANS \
                        autorisation d'alignement (incursion de piste). Réagis fermement."), &mut ev) {
                        self.incident("incursion_de_piste", format!("entrée sur la piste {r} sans autorisation d'alignement"));
                        // une incursion annule toute autorisation d'alignement ou de décollage
                        self.clr.lineup = false;
                        self.clr.takeoff = false;
                    }
            }
            if self.phase == Phase::TakeoffRoll && !c.takeoff {
                let r = s.runway_aligned.clone().unwrap_or_default();
                if self.once("to_noclr".into(), format!("L'avion décolle piste {r} SANS autorisation de décollage. Réagis."), &mut ev) {
                    self.incident("decollage_sans_autorisation", format!("décollage piste {r} sans autorisation"));
                }
            }
        }

        // --- après décollage : transfert au départ
        let dep = self.origin.as_ref().and_then(|a| a.freq_of(&["DEP", "APP"]));
        // déjà sur la fréquence du Départ (transfert fait) : rien à signaler
        let on_dep = dep.is_some_and(|f| (f - s.com1_mhz).abs() < 0.004);
        if self.phase == Phase::Departure && s.agl_ft > 1500.0 && !on_dep {
            self.once("handoff_dep".into(), format!("L'avion a décollé et passe {:.0} ft sol. La tour doit le \
                transférer au départ{}", s.agl_ft, fmt_f(dep)), &mut ev);
        }
        // Tour et Départ sur la même fréquence (Brest 120.100) : pas de transfert, mais le Départ doit identifier
        // l'avion et le faire monter (resté à 10 000 ft sans un mot de 21:23 à 21:47, 19/12)
        // seulement si la Tour et le Départ partagent vraiment la fréquence : COM1 sur le Départ après un transfert
        // normal n'est pas ce cas (déclenché à tort à LFPG, 124.355 ≠ 119.250, 27/12 11:42:03)
        let shared = self.origin.as_ref().and_then(|a| a.freq_of(&["TWR"])).zip(dep).is_some_and(|(t, d)| (t - d).abs() < 0.004);
        if self.phase == Phase::Departure && s.agl_ft > 1500.0 && on_dep && shared && !c.landing {
            self.once("dep_same_freq".into(), format!("L'avion a décollé et passe {:.0} ft sol, sur la fréquence commune \
                Tour/Départ. Comme Départ : annonce « contact radar » et donne-lui la montée (niveau de croisière du plan, \
                ou un niveau intermédiaire), avec la route (direct le premier point).", s.agl_ft), &mut ev);
        }

        // --- en vol : altitude
        if !s.on_ground && !c.approach {
            let arriving = self.phase == Phase::Approach;
            if let Some(alt) = c.altitude_ft {
                let diff = s.alt_ft - alt as f64;
                // « descendez via la STAR » : on peut être sous l'altitude donnée (contraintes publiées)
                let below_ok = c.via_star && diff < 0.0;
                if diff.abs() > 300.0 && s.vs_fpm.abs() < 400.0 && !below_ok {
                    let since = *self.dev_since.get_or_insert_with(Instant::now);
                    // une descente de croisière laisse le temps d'afficher, de programmer le FMC et d'engager
                    // (alerte 45 s après « descendez 9000 pieds » au niveau 360, 01/01 17:55:18) : 2 min 30
                    let grace = if diff > 5000.0 { 150 } else { 45 };
                    let fresh = self.alt_set_at.is_some_and(|t| t.elapsed().as_secs() < grace);
                    if since.elapsed().as_secs() > 20 && !fresh {
                        let msg = if arriving && diff < 0.0 {
                            format!("L'avion est stabilisé à {:.0} ft, sous l'altitude autorisée {alt} ft, en arrivée. \
                                NE LE FAIS PAS REMONTER : demande-lui de confirmer son altitude ou donne-lui une nouvelle \
                                altitude cohérente (la sienne, la contrainte de la STAR ou « descendez via l'arrivée »).", s.alt_ft)
                        } else {
                            format!("L'avion est stabilisé à {:.0} ft alors que l'altitude autorisée est {alt} ft. Signale l'écart.", s.alt_ft)
                        };
                        self.once(format!("altdev_{alt}"), msg, &mut ev);
                    }
                } else {
                    self.dev_since = None;
                }
                // dépassement en montée : seulement si l'avion était SOUS l'altitude quand il l'a reçue (au-dessus,
                // c'est une descente qui commence) et après un délai pour réagir
                let was_below = self.alt_at_clearance.is_none_or(|a| a < alt as f64 + 200.0);
                let fresh_clr = self.alt_set_at.is_some_and(|t| t.elapsed().as_secs() < 30);
                if diff > 400.0 && s.vs_fpm > 300.0 && was_below && !fresh_clr
                    && self.once(format!("altbust_{alt}"), format!("L'avion DÉPASSE l'altitude autorisée en montée \
                        ({:.0} ft pour {alt} ft autorisés).", s.alt_ft), &mut ev) {
                        self.incident("depassement_altitude", format!("{:.0} ft atteints pour {alt} ft autorisés", s.alt_ft));
                    }
                if diff.abs() < 300.0 { self.reached_alt = Some(alt); }
                let below_msg = if arriving {
                    format!("L'avion descend SOUS l'altitude autorisée ({:.0} ft pour {alt} ft autorisés), en arrivée. \
                        Ne le fais pas remonter de plusieurs milliers de pieds : donne-lui une altitude cohérente avec la \
                        STAR ou l'approche (« descendez via l'arrivée », « maintenez … »), ou demande-lui de confirmer.", s.alt_ft)
                } else {
                    format!("L'avion descend SOUS l'altitude autorisée ({:.0} ft pour {alt} ft autorisés).", s.alt_ft)
                };
                // une nouvelle alerte tous les 2000 ft de plus : un premier écart signalé (414 ft) ne rend plus
                // aveugle à une descente de 8000 ft sans autorisation (22:01–22:06, 19/12)
                let depth = ((-diff - 400.0) / 2000.0).floor().max(0.0) as i64;
                let key = if depth == 0 { format!("altbust_{alt}") } else { format!("altbust_{alt}_{depth}") };
                if diff < -400.0 && s.vs_fpm < -300.0 && self.reached_alt == Some(alt) && !below_ok
                    && self.once(key, below_msg, &mut ev) {
                        self.incident("depassement_altitude", format!("descente à {:.0} ft pour {alt} ft autorisés", s.alt_ft));
                    }
            }
        }
        // --- transpondeur
        if let (Some(sq), Some(t)) = (&c.squawk, self.squawk_time) {
            if &s.xpdr != sq && t.elapsed().as_secs() > 60 {
                self.once("squawk".into(), format!("Le transpondeur affiche {} au lieu du code assigné {sq}. \
                    Demande de vérifier.", s.xpdr), &mut ev);
            }
        }

        // --- arrivée
        let app_f = self.dest.as_ref().and_then(|a| a.freq_of(&["APP"]));
        // déjà sur l'Approche : pas de « contactez l'Approche » par l'Approche elle-même (22:06:06, 19/12)
        let on_app = app_f.is_some_and(|f| (f - s.com1_mhz).abs() < 0.004);
        if self.phase == Phase::Approach && prev == Phase::Enroute && !on_app {
            let app = app_f;
            self.once("handoff_app".into(), format!("L'avion est à {:.0} NM de destination à {:.0} ft. Le \
                contrôle en route doit le transférer à l'approche{}", s.dist_dest_nm.unwrap_or(0.0), s.alt_ft, fmt_f(app)), &mut ev);
        }
        // --- finale : transfert de l'approche à la tour, puis rappel s'il n'y a pas d'autorisation d'atterrissage
        if self.phase == Phase::Approach && self.been_airborne && !c.landing {
            let twr = self.dest.as_ref().and_then(|a| a.freq_of(&["TWR"]));
            // transfert à la Tour une fois l'approche autorisée (ou, sans autorisation, à 7 NM au plus tard)
            // déjà sur la fréquence de la Tour : le transfert est fait
            let on_twr = twr.is_some_and(|f| (f - s.com1_mhz).abs() < 0.004);
            if !on_twr && s.dist_dest_nm.is_some_and(|d| d < 15.0 && (c.approach || d < 7.0)) && s.agl_ft < 4500.0 {
                self.once("handoff_twr".into(), format!("L'avion est à {:.0} NM en finale, {:.0} ft. L'approche doit le \
                    transférer à la tour{}", s.dist_dest_nm.unwrap_or(0.0), s.agl_ft, fmt_f(twr)), &mut ev);
            }
            // en remontée (remise de gaz), ce n'est pas une courte finale
            let climbing_out = self.ga_at.is_some_and(|t| t.elapsed().as_secs() < 180) && s.vs_fpm > -300.0;
            if s.agl_ft < 1500.0 && s.vs_fpm < -200.0 && !climbing_out && s.dist_dest_nm.is_some_and(|d| d < 6.0) {
                self.once("no_landing_clr".into(), format!("L'avion est en courte finale ({:.0} ft) sans autorisation \
                    d'atterrissage. Si c'est la tour : autorise l'atterrissage ou fais remettre les gaz. Sinon : \
                    rappelle-lui de contacter la tour{} immédiatement.", s.agl_ft, fmt_f(twr)), &mut ev);
            }
        }
        // atterrissage complet seulement une fois ralenti : un touch-and-go ne reçoit pas « dégagez, contactez le Sol »
        if matches!(self.phase, Phase::LandingRoll | Phase::TaxiIn) && self.been_airborne && s.on_ground && s.gs_kt < 80.0
            && !self.fired.contains("landed") {
            let r = s.runway_aligned.clone().or(s.runway.clone()).unwrap_or("?".into());
            let mut msg = format!("L'avion vient d'atterrir piste {r}.");
            if !c.landing {
                msg += " ATTENTION : il n'avait PAS reçu l'autorisation d'atterrissage.";
                if !self.fired.contains("landed") {
                    self.incident("atterrissage_sans_autorisation", format!("atterrissage piste {r} sans autorisation"));
                }
            }
            let gnd = self.dest.as_ref().and_then(|a| a.freq_of(&["GND"]));
            msg += &format!(" La tour doit lui faire dégager la piste et le transférer au sol{}", fmt_f(gnd));
            self.once("landed".into(), msg, &mut ev);
        }
        ev
    }

    pub fn summary(&self) -> Value {
        let Some(s) = &self.s else { return json!({}) };
        json!({
            "phase": self.phase, "au_sol": s.on_ground,
            "altitude_ft": s.alt_ft.round(), "hauteur_sol_ft": s.agl_ft.round(),
            "cap_magnetique": (s.hdg_mag.round() as i64).rem_euclid(360),
            "vitesse_indiquee_kt": s.ias.round(), "vitesse_sol_kt": s.gs_kt.round(),
            "vario_fpm": s.vs_fpm.round(), "transpondeur": s.xpdr, "com1": format!("{:.3}", s.com1_mhz),
            "frein_parking": s.park_brake, "moteurs_en_route": s.engines,
            "aeroport_proche": s.near_airport, "sur_piste": s.runway,
            "distance_depart_nm": s.dist_origin_nm.map(|d| (d * 10.0).round() / 10.0),
            "distance_destination_nm": s.dist_dest_nm.map(|d| (d * 10.0).round() / 10.0),
        })
    }
}

#[cfg(test)]
mod text_tests {
    use super::*;
    #[test]
    fn autorisations_dites() {
        let mut t = Tracker::new(None, None);
        t.apply_from_text("TN 7, Tour, alignez-vous piste zéro six droite.");
        assert!(t.clr.lineup && !t.clr.takeoff);
        t.apply_from_text("TN 7, négatif, maintenez position, trafic à l'atterrissage.");
        t.apply_from_text("TN 7, autorisé au décollage piste zéro six droite, vent zéro un zéro à sept nœuds.");
        assert!(t.clr.takeoff);
        let mut t = Tracker::new(None, None);
        t.apply_from_text("TN 7, négatif, pas autorisé décollage, maintenez position.");
        assert!(!t.clr.takeoff);
        t.apply_from_text("TN 7, repoussage approuvé, roulez point d'arrêt piste 06R via E17.");
        assert!(t.clr.pushback && t.clr.taxi);
    }
}

#[cfg(test)]
mod ground_tests {
    use super::*;
    /// Valeurs brutes : `f` règle ce qui diffère d'un avion arrêté au parking.
    fn raw(f: impl Fn(&mut Vec<f64>)) -> crate::xplane::Raw {
        let mut v = vec![0.0; crate::xplane::DATAREFS.len()];
        v[0] = 33.94; v[1] = -118.40; v[2] = 125.0; v[3] = 5.2; // 787 posé : centre de gravité à ~5 m du sol
        f(&mut v);
        crate::xplane::Raw::from_values(&v)
    }
    #[test]
    fn immobile_au_parking_reste_au_sol() {
        // 5.12.2026 10:48:31 : au chargement du vol, X-Plane a dit « pas au sol » → ATC IA a cru l'avion en finale
        let t = Tracker::new(None, None);
        assert!(t.enrich(&raw(|_| {})).on_ground, "immobile près du sol : au sol");
        // en vol, même lent ou bas, l'avion n'est pas au sol
        assert!(!t.enrich(&raw(|v| { v[3] = 300.0; v[6] = 150.0; v[7] = 75.0; })).on_ground);
        assert!(!t.enrich(&raw(|v| { v[3] = 3.0; v[6] = 140.0; v[7] = 70.0; })).on_ground, "arrondi : pas encore au sol");
        let mut t = Tracker::new(None, None);
        let _ = t.update(&raw(|_| {}));
        assert_eq!(t.phase, Phase::Parked);
        assert!(!t.been_airborne);
    }
}
