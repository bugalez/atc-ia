//! Compteurs : coût de l'IA (jetons, secondes de reconnaissance vocale) et note radio du vol.
//! Les vols terminés sont gardés dans `vols.json` pour suivre les progrès d'un vol à l'autre.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};

static TOKENS_IN: AtomicU64 = AtomicU64::new(0);
static TOKENS_OUT: AtomicU64 = AtomicU64::new(0);
static ASR_MS: AtomicU64 = AtomicU64::new(0);
const FILE: &str = "vols.json";

/// Jetons consommés par un appel à l'IA.
pub fn add_tokens(input: u64, output: u64) {
    TOKENS_IN.fetch_add(input, Ordering::Relaxed);
    TOKENS_OUT.fetch_add(output, Ordering::Relaxed);
}

/// Durée de son envoyée à la reconnaissance en ligne.
pub fn add_asr(ms: u64) {
    ASR_MS.fetch_add(ms, Ordering::Relaxed);
}

/// Coût estimé depuis le lancement du programme, en dollars, selon le modèle.
/// Prix publics DeepSeek (deepseek-flash : 0,30 $ / 1,20 $ par million de jetons ; reconnaissance 0,116 $ / heure).
/// Prix plein tarif : la nuit (heures creuses de DeepSeek) le coût réel est environ moitié moindre.
pub fn cost(model: &str) -> Option<f64> {
    let (pin, pout) = match model {
        m if m.contains("deepseek") => (0.30, 1.20),
        m if m.contains("haiku") => (1.0, 5.0),
        m if m.contains("sonnet") => (3.0, 15.0),
        _ => return None,
    };
    let tin = TOKENS_IN.load(Ordering::Relaxed) as f64;
    let tout = TOKENS_OUT.load(Ordering::Relaxed) as f64;
    let asr = ASR_MS.load(Ordering::Relaxed) as f64 / 3_600_000.0 * 0.116;
    Some(tin / 1e6 * pin + tout / 1e6 * pout + asr)
}

pub fn usage() -> Value {
    json!({ "jetons_entree": TOKENS_IN.load(Ordering::Relaxed), "jetons_sortie": TOKENS_OUT.load(Ordering::Relaxed),
            "reconnaissance_s": ASR_MS.load(Ordering::Relaxed) / 1000 })
}

/// Bilan radio du vol en cours.
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Radio {
    /// autorisations à collationner reçues
    pub a_collationner: u32,
    /// collationnements faux ou incomplets (l'ATC a dû corriger)
    pub corriges: u32,
    /// « répétez » / messages incompris
    pub incompris: u32,
    /// remarques de phraséologie de l'instructeur
    pub remarques: u32,
    /// messages envoyés par le pilote
    pub messages: u32,
    /// check-lists faites / oubliées
    #[serde(default)]
    pub checklists_faites: u32,
    #[serde(default)]
    pub checklists_oubliees: u32,
}

impl Radio {
    /// Compte un message ATC selon son type.
    pub fn atc(&mut self, kind: &str, say: &str) {
        match kind {
            "collationner" => self.a_collationner += 1,
            "correction" => {
                let low = say.to_lowercase();
                if low.contains("répétez") || low.contains("say again") { self.incompris += 1 } else { self.corriges += 1 }
            }
            _ => {}
        }
    }
    /// Collationnements justes du premier coup, en %.
    pub fn score(&self) -> Option<u32> {
        (self.a_collationner > 0).then(|| {
            let ok = self.a_collationner.saturating_sub(self.corriges);
            (ok * 100 / self.a_collationner).min(100)
        })
    }
    pub fn summary(&self) -> Value {
        json!({ "a_collationner": self.a_collationner, "corriges": self.corriges, "incompris": self.incompris,
                "remarques": self.remarques, "messages": self.messages, "score": self.score(),
                "checklists_faites": self.checklists_faites, "checklists_oubliees": self.checklists_oubliees })
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Flight {
    pub date: String,
    pub trajet: String,
    pub radio: Radio,
    pub incidents: usize,
    #[serde(default)]
    pub cout: Option<f64>,
}

pub fn load_history() -> Vec<Flight> {
    std::fs::read_to_string(crate::data::path(FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Ajoute un vol à l'historique (50 derniers gardés).
pub fn save_flight(f: Flight) -> Result<(), String> {
    let mut v = load_history();
    v.push(f);
    let n = v.len();
    if n > 50 { v.drain(..n - 50); }
    std::fs::write(crate::data::path(FILE), serde_json::to_string_pretty(&v).unwrap()).map_err(|e| e.to_string())
}

/// Date du jour (UTC) au format AAAA-MM-JJ, sans dépendance.
pub fn today() -> String {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 86400).unwrap_or(0) as i64;
    // algorithme de Howard Hinnant (jours -> date civile)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{:02}-{:02}", if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn note_et_cout() {
        let mut r = Radio::default();
        for _ in 0..4 { r.atc("collationner", "x"); }
        r.atc("correction", "Négatif, transpondeur 3361");
        r.atc("correction", "Tahiti 7, répétez");
        assert_eq!((r.corriges, r.incompris, r.score()), (1, 1, Some(75)));
        add_tokens(1_000_000, 0);
        assert!(cost("deepseek-flash").unwrap() >= 0.30);
        assert!(cost("llama3").is_none());
        assert_eq!(today().len(), 10);
    }
}
