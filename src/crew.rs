//! Équipage et ambiance : annonces du PNC (chef de cabine) aux moments clés du vol, et trafic fictif
//! (d'autres avions qui parlent sur la fréquence). Textes fixes : aucun coût d'IA.
use crate::tracker::{Phase, Tracker};
use rand::seq::SliceRandom;
use rand::Rng;
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// Annonces du chef de cabine, déclenchées une fois chacune.
#[derive(Default, Clone)]
pub struct Cabin {
    done: HashSet<&'static str>,
}

impl Cabin {
    /// Renvoie l'annonce à faire maintenant, s'il y en a une.
    /// `parked` : arrêté au poste (frein de parc ou moteurs coupés) ; le débarquement n'est annoncé qu'à ce moment.
    pub fn update(&mut self, t: &Tracker, gear_down: bool, parked: bool) -> Option<&'static str> {
        let s = t.s.as_ref()?;
        let c = &t.clr;
        let (key, msg): (&'static str, &'static str) = if !t.been_airborne {
            if (c.pushback || c.taxi) && s.on_ground && !self.done.contains("portes") {
                ("portes", "Commandant, embarquement terminé, portes fermées et toboggans armés. Cabine prête pour le roulage.")
            } else if (c.lineup || c.takeoff || t.phase == Phase::TaxiOut && s.runway.is_some()) && !self.done.contains("decollage") {
                ("decollage", "Commandant, cabine parée pour le décollage.")
            } else { return None }
        } else if t.phase == Phase::Approach && gear_down && s.agl_ft < 4000.0 && !self.done.contains("atterrissage") {
            ("atterrissage", "Commandant, cabine parée pour l'atterrissage.")
        } else if t.phase == Phase::Arrived && parked && !self.done.contains("arrivee") {
            ("arrivee", "Commandant, portes désarmées, débarquement en cours. Merci pour ce vol !")
        } else { return None };
        self.done.insert(key);
        Some(msg)
    }
}

/// Un message de trafic : (indicatif de l'autre avion, phrase du contrôleur, réponse du pilote).
pub struct Chatter {
    /// indicatif de l'autre avion (pour lui garder la même voix)
    pub callsign: String,
    pub atc: String,
    pub pilot: String,
}

/// Trafic fictif : un échange de temps en temps sur la fréquence écoutée.
pub struct Traffic {
    next: Instant,
    /// position écoutée au dernier appel : en changeant de fréquence, on laisse un peu de calme
    last_kind: String,
    /// derniers échanges (pour que le contrôleur puisse faire attendre le pilote)
    pub recent: Vec<(Instant, String)>,
}

impl Default for Traffic {
    fn default() -> Self { Traffic { next: Instant::now() + Duration::from_secs(60), last_kind: String::new(), recent: vec![] } }
}

const AIRLINES_FR: [(&str, &str); 8] = [("Air France", "AFR"), ("Transavia", "TVF"), ("Easy", "EZY"), ("Hop", "HOP"),
    ("Corsair", "CRL"), ("Lufthansa", "DLH"), ("Speedbird", "BAW"), ("Swiss", "SWR")];
const AIRLINES_US: [(&str, &str); 8] = [("Delta", "DAL"), ("United", "UAL"), ("American", "AAL"), ("Southwest", "SWA"),
    ("Alaska", "ASA"), ("Jetblue", "JBU"), ("Air Canada", "ACA"), ("Qantas", "QFA")];

/// Préfixe OACI de la compagnie d'un indicatif du trafic (« Delta 412 » → DAL, « DAL412 » → DAL).
pub fn airline_icao(callsign: &str) -> Option<&'static str> {
    let c = callsign.trim();
    AIRLINES_FR.iter().chain(AIRLINES_US.iter())
        .find(|(name, icao)| {
            c.to_lowercase().starts_with(&name.to_lowercase())
                || (c.len() > 3 && c[..3].eq_ignore_ascii_case(icao) && c[3..].starts_with(|ch: char| ch.is_ascii_digit()))
        })
        .map(|(_, icao)| *icao)
}

fn spoken(n: u32) -> String {
    const D: [&str; 10] = ["zéro", "un", "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "neuf"];
    n.to_string().chars().filter_map(|c| c.to_digit(10)).map(|d| D[d as usize]).collect::<Vec<_>>().join(" ")
}

impl Traffic {
    /// Échange à diffuser maintenant sur la position `kind` (DEL, GND, TWR, DEP, APP), s'il est temps.
    /// `us` : aéroport américain (indicatifs américains). `rwy` : piste en service.
    /// `runway_busy` : le pilote utilise la piste (finale, alignement, décollage) : pas d'autre avion autorisé dessus.
    pub fn update(&mut self, kind: &str, us: bool, rwy: Option<&str>, quiet: bool, runway_busy: bool) -> Option<Chatter> {
        self.recent.retain(|(t, _)| t.elapsed() < Duration::from_secs(120));
        let mut rng = rand::thread_rng();
        if kind != self.last_kind {
            self.last_kind = kind.to_string();
            self.recent.clear();
            self.next = self.next.max(Instant::now() + Duration::from_secs(rng.gen_range(25..60)));
        }
        if Instant::now() < self.next { return None; }
        // pas pendant que le pilote parle, que l'IA répond ou qu'une voix parle : on décale un peu
        if quiet { self.next = Instant::now() + Duration::from_secs(rng.gen_range(8..20)); return None; }
        self.next = Instant::now() + Duration::from_secs(rng.gen_range(70..200));
        let (name, _) = *(if us { &AIRLINES_US[..] } else { &AIRLINES_FR[..] }).choose(&mut rng)?;
        let cs = format!("{name} {}", rng.gen_range(12..990));
        let rwy = rwy.unwrap_or("en service");
        let alt = rng.gen_range(3..9) * 1000;
        let fl = rng.gen_range(8..25) * 10;
        let sq = format!("{}{}{}{}", rng.gen_range(1..7), rng.gen_range(0..8), rng.gen_range(0..8), rng.gen_range(0..8));
        let hdg = rng.gen_range(1..36) * 10;
        let (atc, pilot) = match kind {
            "DEL" => (format!("{cs}, autorisé à destination, départ selon plan de vol, montée {alt} pieds, transpondeur {}", spoken(sq.parse().unwrap_or(0))),
                      format!("Autorisé, montée {alt} pieds, transpondeur {}, {cs}", spoken(sq.parse().unwrap_or(0)))),
            "GND" => if rng.gen_bool(0.5) {
                (format!("{cs}, roulez point d'arrêt piste {rwy}"), format!("Roulons point d'arrêt piste {rwy}, {cs}"))
            } else {
                (format!("{cs}, repoussage approuvé"), format!("Repoussage approuvé, {cs}"))
            },
            "TWR" if runway_busy => (format!("{cs}, maintenez au point d'arrêt piste {rwy}"),
                                     format!("Maintenons au point d'arrêt piste {rwy}, {cs}")),
            "TWR" => match rng.gen_range(0..3) {
                0 => (format!("{cs}, piste {rwy}, autorisé décollage"), format!("Autorisé décollage piste {rwy}, {cs}")),
                1 => (format!("{cs}, piste {rwy}, autorisé atterrissage"), format!("Autorisé atterrissage piste {rwy}, {cs}")),
                _ => (format!("{cs}, alignez-vous piste {rwy} et attendez"), format!("Alignons piste {rwy} et attendons, {cs}")),
            },
            "DEP" | "CTR" => (format!("{cs}, montez niveau {}", spoken(fl)), format!("Montons niveau {}, {cs}", spoken(fl))),
            "APP" => if rng.gen_bool(0.5) {
                (format!("{cs}, descendez {alt} pieds"), format!("Descendons {alt} pieds, {cs}"))
            } else {
                (format!("{cs}, prenez le cap {}", spoken(hdg)), format!("Cap {}, {cs}", spoken(hdg)))
            },
            _ => return None,
        };
        self.recent.push((Instant::now(), atc.clone()));
        Some(Chatter { callsign: cs, atc, pilot })
    }

    /// Échanges des deux dernières minutes, pour le contexte du contrôleur.
    /// Un autre avion vient d'être autorisé à décoller ou atterrir (moins de `secs` secondes) : piste occupée.
    pub fn runway_busy(&self, secs: u64) -> bool {
        self.recent.iter().any(|(t, m)| t.elapsed() < Duration::from_secs(secs)
            && (m.contains("autorisé décollage") || m.contains("autorisé atterrissage")))
    }

    pub fn context(&self) -> Vec<String> {
        self.recent.iter().map(|(t, m)| format!("il y a {} s : {m}", t.elapsed().as_secs())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trafic() {
        let mut t = Traffic { next: Instant::now(), last_kind: "TWR".into(), recent: vec![] };
        let c = t.update("TWR", false, Some("27"), false, false).unwrap();
        assert!(c.atc.contains("27") && c.pilot.contains("27"));
        assert!(t.update("TWR", false, Some("27"), false, false).is_none()); // pas deux de suite
        assert_eq!(t.context().len(), 1);
        assert!(!t.runway_busy(60) || t.recent[0].1.contains("autorisé"));
        t.recent.push((Instant::now(), "Delta 1, piste 06R, autorisé décollage".into()));
        assert!(t.runway_busy(60));
        let mut t = Traffic { next: Instant::now(), last_kind: "TWR".into(), recent: vec![] };
        let c = t.update("TWR", false, Some("06R"), false, true).unwrap();
        assert!(c.atc.contains("maintenez"), "{}", c.atc);
        assert_eq!(spoken(4521), "quatre cinq deux un");
    }
}
