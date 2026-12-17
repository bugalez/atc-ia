//! Bandeau ATC dans X-Plane : ATC IA écrit les derniers messages dans un petit fichier texte,
//! qu'un script FlyWithLua (livré avec ATC IA) relit chaque seconde et affiche dans une fenêtre
//! d'X-Plane, sur l'écran ou dans le casque VR.
//!
//! Fichier : `<X-Plane>/Output/atc_ia_bandeau.txt`, une ligne par élément :
//! `N|<numéro>` (change à chaque mise à jour), `M|<type>|<station>|<texte>` (3 derniers messages),
//! `F|<fréquence suivante>`, `R|<réponse attendue>` (souffleur), `K|<élément de check-list>|<réponse>|<explication>`. Les accents sont retirés :
//! la police de la fenêtre FlyWithLua ne les affiche pas toujours.
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

pub const SCRIPT: &str = include_str!("../xplane/atc_ia_bandeau.lua");
pub const SCRIPT_NAME: &str = "atc_ia_bandeau.lua";

pub struct Banner {
    file: PathBuf,
    msgs: VecDeque<(String, String, String)>,
    next_freq: Option<String>,
    reply: Option<String>,
    next_constraint: Option<String>,
    /// consigne de roulage (« Tu es sur E · Continue pendant 300 m, puis à gauche sur DD »)
    taxi: Option<String>,
    map_file: PathBuf,
    map_seq: u64,
    seq: u64,
    stand: Option<(String, f64, f64, f64)>,
    /// check-list : élément lu, réponse attendue, explication
    checklist: Option<(String, String, String)>,
    /// demande d'afficher / masquer le plan de roulage depuis la page (le script bascule quand le nombre change)
    map_toggle: u64,
}

impl Banner {
    pub fn new(xplane_path: &str) -> Self {
        Banner { file: Path::new(xplane_path).join("Output").join("atc_ia_bandeau.txt"), msgs: VecDeque::new(),
                 next_freq: None, reply: None, next_constraint: None, taxi: None,
                 map_file: Path::new(xplane_path).join("Output").join("atc_ia_roulage.txt"), map_seq: 0, seq: 0, stand: None, checklist: None, map_toggle: 0 }
    }

    /// Nouveau vol (ou lancement) : le bandeau et le plan de roulage repartent vides.
    pub fn clear(&mut self) {
        self.msgs.clear();
        (self.next_freq, self.reply, self.next_constraint, self.taxi) = (None, None, None, None);
        self.checklist = None;
        let _ = std::fs::remove_file(&self.map_file);
        // numéro différent de celui du fichier précédent, pour que le bandeau se mette à jour
        self.seq = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() % 100000).unwrap_or(0);
        self.write();
    }

    /// Nouveau message du contrôleur. `kind` : collationner, info, correction, correct.
    pub fn atc(&mut self, station: &str, kind: &str, text: &str, reply: Option<String>, next_freq: Option<f64>) {
        // un seul ATIS : le nouveau remplace l'ancien (Foxtrot et Golf collés l'un à l'autre le 15/12)
        if station.eq_ignore_ascii_case("ATIS") { self.msgs.retain(|(_, st, _)| !st.eq_ignore_ascii_case("ATIS")); }
        self.msgs.push_back((kind.to_string(), station.to_string(), text.to_string()));
        while self.msgs.len() > 3 { self.msgs.pop_front(); }
        self.reply = reply;
        if let Some(f) = next_freq { self.next_freq = Some(format!("{f:.3}")); }
        self.write();
    }

    #[cfg(test)]
    pub fn stations(&self) -> Vec<String> { self.msgs.iter().map(|m| m.1.clone()).collect() }

    /// Fréquence affichée réglée : plus besoin de la rappeler.
    pub fn freq_done(&mut self) {
        if self.next_freq.take().is_some() { self.write(); }
    }

    /// Le pilote a répondu : la réponse attendue disparaît.
    pub fn replied(&mut self) {
        if self.reply.take().is_some() { self.write(); }
    }

    /// Prochaine contrainte publiée (« WAKER : 6000 ft, 210 kt max (8 NM) »), ou rien.
    pub fn constraint(&mut self, c: Option<String>) {
        // la distance change tout le temps : on n'écrit que si le point change ou tous les ~5 NM
        let key = |s: &Option<String>| s.as_ref().map(|t| t.split(" (").next().unwrap_or("").to_string());
        let dist = |s: &Option<String>| s.as_ref().and_then(|t| t.rsplit('(').next()?.split(' ').next()?.parse::<f64>().ok());
        let changed = key(&c) != key(&self.next_constraint)
            || matches!((dist(&c), dist(&self.next_constraint)), (Some(a), Some(b)) if (a - b).abs() >= 5.0 || (a <= 3.0 && b > 3.0));
        if changed { self.next_constraint = c; self.write(); }
    }

    /// Check-list en cours : élément lu, réponse attendue (blancs remplis) et explication ; rien hors check-list.
    pub fn checklist(&mut self, item: Option<(String, String, String)>) {
        if item != self.checklist { self.checklist = item; self.write(); }
    }

    /// Roulage : consigne en clair (réécrite seulement si elle change) et plan autour de l'avion
    /// (fichier `Output/atc_ia_roulage.txt` : `N|n`, `H|cap vrai`, `E|x1|y1|x2|y2|genre`, `L|x|y|nom|sur l'itinéraire`, `R|x|y`, `T|consigne`,
    /// `G|côté|taxiway|distance` du prochain virage, `X|x|y` point d'arrivée, `D|reste|but`).
    /// Poste de l'arrivée pour le guide d'accostage du script (nom, lat, lon, cap) : le script calcule lui-même la
    /// distance restante et l'écart à chaque image, avec la position réelle de l'avion.
    pub fn set_stand(&mut self, stand: Option<(String, f64, f64, f64)>) { self.stand = stand; }

    /// Bouton « Plan de roulage » de la page : le script affiche ou masque le plan (ligne `V|n`).
    pub fn toggle_map(&mut self) { self.map_toggle += 1; }

    pub fn taxi(&mut self, line: Option<String>, map: Option<(serde_json::Value, f64, (f64, f64))>) {
        if line != self.taxi { self.taxi = line.clone(); self.write(); }
        let Some(dir) = self.map_file.parent().filter(|d| d.is_dir()) else { return };
        let _ = dir;
        match (line, map) {
            (None, _) => { let _ = std::fs::remove_file(&self.map_file); }
            (Some(t), Some((m, hdg, (lat0, lon0)))) => {
                self.map_seq += 1;
                // O| : point d'origine du plan (position de l'avion à l'écriture) ; le script y replace l'avion
                // avec sa position et son cap lus à chaque image, donc sans décalage
                let mut out = format!("N|{}\nH|{hdg:.1}\nO|{lat0:.7}|{lon0:.7}\nT|{}\n", self.map_seq, plain(&t));
                for e in m["aretes"].as_array().into_iter().flatten() {
                    let v: Vec<f64> = e.as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default();
                    if v.len() == 5 { out += &format!("E|{:.0}|{:.0}|{:.0}|{:.0}|{:.0}\n", v[0], v[1], v[2], v[3], v[4]); }
                }
                for l in m["noms"].as_array().into_iter().flatten() {
                    if let (Some(x), Some(y), Some(n)) = (l[0].as_f64(), l[1].as_f64(), l[2].as_str()) {
                        out += &format!("L|{x:.0}|{y:.0}|{}|{}\n", plain(n), if l[3].as_bool() == Some(true) { 1 } else { 0 });
                    }
                }
                // G| prochain virage (côté, taxiway, distance) ; X| point d'arrivée (point d'arrêt, poste) ; D| reste et but
                if let Some(g) = m["virage"].as_array() {
                    out += &format!("G|{}|{}|{:.0}\n", plain(g[0].as_str().unwrap_or("")), plain(g[1].as_str().unwrap_or("")), g[2].as_f64().unwrap_or(0.0));
                }
                if let Some(f) = m["fin"].as_array() {
                    if let (Some(x), Some(y)) = (f[0].as_f64(), f[1].as_f64()) { out += &format!("X|{x:.0}|{y:.0}\n"); }
                }
                if let Some(r) = m["reste"].as_f64() { out += &format!("D|{r:.0}|{}\n", plain(m["but"].as_str().unwrap_or(""))); }
                for p in m["route"].as_array().into_iter().flatten() {
                    if let (Some(x), Some(y)) = (p[0].as_f64(), p[1].as_f64()) { out += &format!("R|{x:.0}|{y:.0}\n"); }
                }
                if let Some((n, la, lo, h)) = &self.stand { out += &format!("S|{}|{la:.7}|{lo:.7}|{h:.1}\n", plain(n)); }
                out += &format!("V|{}\n", self.map_toggle);
                let tmp = self.map_file.with_extension("tmp");
                if std::fs::write(&tmp, out).is_ok() { let _ = std::fs::rename(&tmp, &self.map_file); }
            }
            _ => {}
        }
    }

    fn write(&mut self) {
        self.seq += 1;
        let mut out = format!("N|{}\n", self.seq);
        for (k, st, t) in &self.msgs { out += &format!("M|{k}|{}|{}\n", plain(st), plain(t)); }
        if let Some(f) = &self.next_freq { out += &format!("F|{f}\n"); }
        if let Some(r) = &self.reply { out += &format!("R|{}\n", plain(r)); }
        if let Some(c) = &self.next_constraint { out += &format!("C|{}\n", plain(c)); }
        if let Some(t) = &self.taxi { out += &format!("T|{}\n", plain(t)); }
        if let Some((c, r, x)) = &self.checklist { out += &format!("K|{}|{}|{}\n", plain(c), plain(r), plain(x)); }
        if let Some(dir) = self.file.parent() {
            if dir.is_dir() {
                // écriture puis renommage : le script ne lit jamais un fichier à moitié écrit
                let tmp = self.file.with_extension("tmp");
                if std::fs::write(&tmp, out).is_ok() { let _ = std::fs::rename(&tmp, &self.file); }
            }
        }
    }
}

/// Texte sans accents ni retours à la ligne ni « | ».
pub fn plain(s: &str) -> String {
    let s = s.replace("« ", "«").replace(" »", "»").replace('\u{a0}', " ");
    s.chars().map(|c| match c {
        'à' | 'â' | 'ä' => 'a', 'é' | 'è' | 'ê' | 'ë' => 'e', 'î' | 'ï' => 'i', 'ô' | 'ö' => 'o',
        'ù' | 'û' | 'ü' => 'u', 'ç' => 'c', 'À' | 'Â' => 'A', 'É' | 'È' | 'Ê' => 'E', 'Î' => 'I', 'Ô' => 'O',
        'Ù' | 'Û' => 'U', 'Ç' => 'C', '«' | '»' => '"', '’' => '\'', 'œ' => 'o', '|' | '\n' | '\r' => ' ', '·' | '→' => '-',
        c => c,
    }).collect::<String>().trim().to_string()
}

/// Installe le script dans FlyWithLua (Resources/plugins/FlyWithLua/Scripts).
pub fn install_script(xplane_path: &str) -> Result<PathBuf, String> {
    let dir = Path::new(xplane_path).join("Resources").join("plugins").join("FlyWithLua").join("Scripts");
    if !dir.is_dir() {
        return Err("FlyWithLua n'est pas installé dans X-Plane (dossier Resources/plugins/FlyWithLua/Scripts introuvable)".into());
    }
    let p = dir.join(SCRIPT_NAME);
    std::fs::write(&p, SCRIPT).map_err(|e| format!("écriture impossible : {e}"))?;
    Ok(p)
}

pub fn script_installed(xplane_path: &str) -> bool {
    Path::new(xplane_path).join("Resources/plugins/FlyWithLua/Scripts").join(SCRIPT_NAME).is_file()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fichier_du_bandeau() {
        let base = std::env::temp_dir().join(format!("atcia-banner-{}", std::process::id()));
        std::fs::create_dir_all(base.join("Output")).unwrap();
        let mut b = Banner::new(&base.to_string_lossy());
        for i in 0..4 { b.atc("Sol", "info", &format!("message {i}"), None, None); }
        b.atc("Tour", "collationner", "Tahiti 7, alignez-vous piste 27L | test", Some("Alignement 27L, Tahiti 7".into()), Some(118.7));
        let t = std::fs::read_to_string(base.join("Output/atc_ia_bandeau.txt")).unwrap();
        assert_eq!(t.lines().filter(|l| l.starts_with("M|")).count(), 3);
        assert!(t.contains("M|collationner|Tour|Tahiti 7, alignez-vous piste 27L   test"));
        assert!(t.contains("F|118.700") && t.contains("R|Alignement 27L, Tahiti 7"));
        // deux ATIS de suite : seul le dernier reste
        b.atc("ATIS", "info", "Information Foxtrot", None, None);
        b.atc("ATIS", "info", "Information Golf", None, None);
        assert_eq!(b.stations().iter().filter(|s| *s == "ATIS").count(), 1);
        b.replied(); b.freq_done();
        let t = std::fs::read_to_string(base.join("Output/atc_ia_bandeau.txt")).unwrap();
        assert!(!t.contains("R|") && !t.contains("F|"));
        assert_eq!(plain("Délai « 2 min »"), "Delai \"2 min\"");
        let _ = std::fs::remove_dir_all(&base);
    }
}
