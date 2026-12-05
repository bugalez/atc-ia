//! Ordre des communications radio d'un vol IFR, comme dans un vrai avion :
//! Prévol (clairance) → Sol (repoussage) → Sol (roulage) → Tour (départ) → Départ → Approche → Tour (atterrissage) → Sol.
//! On ne demande jamais l'étape suivante sans avoir obtenu la précédente.
use crate::tracker::{Phase, Tracker};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Clearance,
    Pushback,
    Taxi,
    Takeoff,
    Departure,
    Approach,
    Landing,
    TaxiIn,
    Done,
}

impl Step {
    /// Position à appeler pour cette étape.
    pub fn station(self) -> &'static str {
        match self {
            Step::Clearance => "DEL",
            Step::Pushback | Step::Taxi | Step::TaxiIn | Step::Done => "GND",
            Step::Takeoff | Step::Landing => "TWR",
            Step::Departure => "DEP",
            Step::Approach => "APP",
        }
    }

    /// Ce qu'il faut faire, en quelques mots (pour l'instructeur et le contrôleur).
    pub fn label(self) -> &'static str {
        match self {
            Step::Clearance => "demander la clairance IFR au Prévol",
            Step::Pushback => "demander le repoussage et la mise en route au Sol",
            Step::Taxi => "demander le roulage au Sol",
            Step::Takeoff => "appeler la Tour au point d'arrêt (prêt au départ)",
            Step::Departure => "contacter le Départ",
            Step::Approach => "contacter l'Approche",
            Step::Landing => "contacter la Tour pour l'atterrissage",
            Step::TaxiIn => "contacter le Sol pour rouler au parking",
            Step::Done => "vol terminé",
        }
    }
}

/// Étape radio attendue maintenant, d'après les autorisations obtenues et la phase du vol.
pub fn next(t: &Tracker) -> Step {
    let c = &t.clr;
    if !t.been_airborne {
        if !c.ifr_clearance { return Step::Clearance; }
        if !c.pushback && !c.taxi { return Step::Pushback; }
        if !c.taxi { return Step::Taxi; }
        // décollage autorisé mais encore au sol : on reste avec la Tour (le Départ, c'est en vol)
        return Step::Takeoff;
    }
    match t.phase {
        Phase::TakeoffRoll | Phase::Departure | Phase::Enroute => Step::Departure,
        // la Tour : après « autorisé approche » (ou à moins de 8 NM), pas à 35 NM
        Phase::Approach if c.landing => Step::Landing,
        Phase::Approach if c.approach || t.s.as_ref().and_then(|s| s.dist_dest_nm).is_some_and(|d| d < 8.0) => Step::Landing,
        Phase::Approach => Step::Approach,
        Phase::LandingRoll | Phase::TaxiIn if !c.taxi_in => Step::TaxiIn,
        Phase::LandingRoll | Phase::TaxiIn | Phase::Arrived => Step::Done,
        _ => Step::Departure,
    }
}

/// La demande du pilote saute-t-elle une étape ? Renvoie l'étape oubliée.
/// Seule la clairance est vérifiée ici, sans IA : c'est l'oubli le plus fréquent (et le plus grave).
pub fn skipped(t: &Tracker, message: &str) -> Option<Step> {
    if t.been_airborne || t.clr.ifr_clearance { return None; }
    let low = message.to_lowercase();
    let asks = ["repoussage", "mise en route", "roulage", "rouler", "prêt au départ", "décollage", "alignement", "aligner"]
        .iter().any(|k| low.contains(k));
    let is_readback = low.contains("clairance");
    (asks && !is_readback).then_some(Step::Clearance)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordre() {
        let mut t = Tracker::new(None, None);
        assert_eq!(next(&t), Step::Clearance);
        assert_eq!(skipped(&t, "Sol, TN7, demande repoussage et mise en route"), Some(Step::Clearance));
        assert_eq!(skipped(&t, "Prévol, TN7, demande clairance IFR"), None);
        t.clr.ifr_clearance = true;
        assert_eq!(next(&t), Step::Pushback);
        assert_eq!(skipped(&t, "Sol, TN7, demande repoussage"), None);
        t.clr.pushback = true;
        assert_eq!(next(&t), Step::Taxi);
        t.clr.taxi = true;
        assert_eq!(next(&t), Step::Takeoff);
        assert_eq!(Step::Takeoff.station(), "TWR");
    }
}
