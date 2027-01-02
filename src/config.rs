//! Lecture et enregistrement de config.yaml (modifiable depuis la page web).
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Default)]
pub struct Config {
    #[serde(default)]
    pub xplane: XplaneCfg,
    #[serde(default)]
    pub flight: FlightPlan,
    #[serde(default)]
    pub simbrief: SimbriefCfg,
    #[serde(default)]
    pub atc: AtcCfg,
    #[serde(default)]
    pub llm: LlmCfg,
    #[serde(default)]
    pub voice: VoiceCfg,
    #[serde(default)]
    pub instructor: InstructorCfg,
    #[serde(default)]
    pub web: WebCfg,
    #[serde(default)]
    pub mic: MicCfg,
    #[serde(default)]
    pub crew: CrewCfg,
    #[serde(default)]
    pub debug: DebugCfg,
}

/// Équipage et ambiance.
#[derive(Deserialize, Serialize, Clone)]
pub struct CrewCfg {
    /// copilote : agit sur l'avion à la voix (« Copilote, rentre le train »)
    #[serde(default = "d_true")]
    pub copilot: bool,
    /// annonces du chef de cabine (portes, cabine parée...)
    #[serde(default = "d_true")]
    pub cabin: bool,
    /// trafic fictif : d'autres avions sur la fréquence
    #[serde(default = "d_true")]
    pub traffic: bool,
    /// check-lists lues par le copilote (false : aucune check-list, aucun rappel)
    #[serde(default = "d_true")]
    pub checklists: bool,
    /// check-lists : lire aussi les éléments déjà confirmés par X-Plane
    #[serde(default)]
    pub checklist_read_all: bool,
    /// volume du contrôle et du trafic pendant une check-list, en % (100 = inchangé)
    #[serde(default = "d_duck")]
    pub checklist_atc_volume: u32,
    /// commande X-Plane qui lance le repoussage quand le Sol l'approuve (vide = rien), et celle qui l'arrête
    #[serde(default)]
    pub pushback_cmd: String,
    #[serde(default)]
    pub pushback_stop_cmd: String,
    /// commandes propres à l'avion pour le copilote : une par ligne « action = commande » ou « action = dataref=valeur »
    #[serde(default)]
    pub commands: String,
    /// prénom du copilote (« Marcel, rentre le train ») ; aussi changé à la voix : « je t'appellerai … »
    #[serde(default = "d_copilot_name")]
    pub copilot_name: String,
    /// prénom du chef de cabine, qui signe ses annonces
    #[serde(default = "d_cabin_name")]
    pub cabin_name: String,
    /// prénom du second PNC (fond de cabine : « cabine parée pour le décollage / l'atterrissage »)
    #[serde(default = "d_cabin_name2")]
    pub cabin_name2: String,
}
impl Default for CrewCfg {
    fn default() -> Self { Self { copilot: true, cabin: true, traffic: true, checklists: true, checklist_read_all: false, checklist_atc_volume: 50, pushback_cmd: String::new(),
                                  pushback_stop_cmd: String::new(), commands: String::new(),
                                  copilot_name: d_copilot_name(), cabin_name: d_cabin_name(), cabin_name2: d_cabin_name2() } }
}
fn d_copilot_name() -> String { "Marcel".into() }
fn d_cabin_name() -> String { "Hina".into() }
fn d_cabin_name2() -> String { "Moana".into() }

/// Débogage : lignes techniques affichées sur la page et dans la console (le journal.txt les garde toujours).
#[derive(Deserialize, Serialize, Clone, Default)]
pub struct DebugCfg {
    /// lignes [Finale] (ILS, axe, plan) toutes les 5 s
    #[serde(default)]
    pub finale: bool,
    /// messages [radar] envoyés à l'IA
    #[serde(default)]
    pub radar: bool,
    /// recalculs de l'itinéraire de roulage
    #[serde(default)]
    pub taxi: bool,
}

/// Nom de commande ou de dataref X-Plane plausible (« BetterPushback/start », « sim/lights/strobe_lights_on »).
pub fn valid_xp_path(p: &str) -> bool {
    (3..=120).contains(&p.len()) && p.contains('/')
        && p.chars().all(|c| c.is_ascii_alphanumeric() || "_/.-[]".contains(c))
}

/// Lit les commandes personnalisées : « volets_plus = magknight/flaps_down », « frein_parking_serrer = 787/park=1 ».
pub fn parse_commands(s: &str) -> std::collections::HashMap<String, String> {
    s.lines().filter_map(|l| {
        let (id, cmd) = l.split_once('=')?;
        let (id, cmd) = (id.trim(), cmd.trim());
        let path = cmd.split('=').next().unwrap_or("");
        (!id.is_empty() && id.len() <= 40 && valid_xp_path(path)).then(|| (id.to_string(), cmd.to_string()))
    }).take(60).collect()
}

#[derive(Deserialize, Serialize, Clone)]
pub struct MicCfg {
    /// parler au micro (reconnaissance vocale Whisper)
    #[serde(default)]
    pub enabled: bool,
    /// moteur : « deepseek » (en ligne, avec ta clé DeepSeek) ou « local » (Whisper sur le PC)
    #[serde(default = "d_mic_engine")]
    pub engine: String,
    /// modèle Whisper local : small (précis) ou base (rapide)
    #[serde(default = "d_whisper")]
    pub model: String,
    /// touche d'alternat (code de touche Windows ; 163 = Ctrl droit ; 0 = aucune)
    #[serde(default = "d_ptt_key")]
    pub ptt_key: u32,
    /// joystick et bouton d'alternat (détectés depuis la page)
    #[serde(default)]
    pub joystick: Option<u32>,
    #[serde(default)]
    pub joystick_button: Option<u32>,
    /// alternat de l'instructeur (interphone) : touche (0 = aucune), joystick et bouton
    #[serde(default)]
    pub instr_key: u32,
    #[serde(default)]
    pub instr_joystick: Option<u32>,
    #[serde(default)]
    pub instr_joystick_button: Option<u32>,
    /// afficher ce qui a été compris dans la zone de saisie au lieu d'émettre tout de suite
    #[serde(default)]
    pub confirm: bool,
    /// corrections personnelles, une par ligne : « entendu = correct »
    #[serde(default)]
    pub corrections: String,
}

impl Default for MicCfg {
    fn default() -> Self { Self { enabled: false, engine: d_mic_engine(), model: d_whisper(), ptt_key: d_ptt_key(), joystick: None, joystick_button: None, instr_key: 0, instr_joystick: None, instr_joystick_button: None, confirm: false, corrections: String::new() } }
}
fn d_whisper() -> String { "small".into() }
fn d_mic_engine() -> String { "deepseek".into() }
fn d_ptt_key() -> u32 { 163 }

#[derive(Deserialize, Serialize, Clone)]
pub struct XplaneCfg {
    #[serde(default = "d_host")]
    pub host: String,
    #[serde(default = "d_port")]
    pub port: u16,
    #[serde(default)]
    pub path: String,
    /// liaison avec X-Plane : « auto » (FlyWithLua sous Linux, UDP sous Windows), « flywithlua » ou « udp »
    #[serde(default = "d_link")]
    pub link: String,
}

#[derive(Deserialize, Serialize, Clone, Default)]
pub struct FlightPlan {
    #[serde(default)]
    pub callsign_icao: Option<String>,
    #[serde(default)]
    pub callsign_spoken: String,
    #[serde(default)]
    pub aircraft: Option<String>,
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub destination: String,
    #[serde(default)]
    pub cruise_ft: Option<i64>,
    #[serde(default)]
    pub route: Option<String>,
    #[serde(default)]
    pub origin_rwy: Option<String>,
    #[serde(default)]
    pub destination_rwy: Option<String>,
    #[serde(default)]
    pub alternate: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Default)]
pub struct SimbriefCfg {
    #[serde(default)]
    pub username: String,
    /// charger automatiquement le dernier plan SimBrief au démarrage
    #[serde(default)]
    pub auto_load: bool,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct AtcCfg {
    #[serde(default = "d_lang")]
    pub language: String,
    #[serde(default = "d_true")]
    pub strict_frequency: bool,
    /// true : le contrôleur IA diffuse l'ATIS ; false : on laisse celui de X-Plane
    #[serde(default)]
    pub atis_ia: bool,
    /// utiliser la piste prévue même avec du vent arrière
    #[serde(default)]
    pub force_planned_runway: bool,
    /// flèche de guidage au sol vers la piste ou le parking (onglet Radio)
    #[serde(default = "d_true")]
    pub taxi_guidance: bool,
    /// annonces vocales du copilote pendant le roulage (virages, pistes à traverser, point d'arrêt)
    #[serde(default = "d_true")]
    pub taxi_callouts: bool,
    /// le copilote demande l'accord du commandant avant chaque appel qu'il fait de lui-même
    /// (les collationnements restent automatiques)
    #[serde(default = "d_true")]
    pub copilot_ask: bool,
    /// le contrôle s'en tient aux altitudes des cartes (6000 à WAKER = 6000), sans annulation ni caps avant le dernier point
    #[serde(default = "d_true")]
    pub strict_charts: bool,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct LlmCfg {
    #[serde(default = "d_provider")]
    pub provider: String,
    #[serde(default = "d_model")]
    pub model: String,
    /// clé saisie dans la page de configuration (sinon variable d'environnement)
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "d_keyenv")]
    pub api_key_env: String,
    /// Adresse de l'API pour provider: openai (DeepSeek, Mistral, OpenAI, LM Studio...)
    #[serde(default = "d_base_url")]
    pub base_url: String,
    #[serde(default = "d_ollama_url")]
    pub ollama_url: String,
    #[serde(default = "d_ollama_model")]
    pub ollama_model: String,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct VoiceCfg {
    #[serde(default)]
    pub tts_enabled: bool,
    #[serde(default = "d_rate")]
    pub rate: i32,
    /// voix sous la forme « windows:Microsoft Paul » ou « piper:fr_FR-upmc-medium#1 » (vide = automatique)
    #[serde(default)]
    pub atc_fr: String,
    #[serde(default)]
    pub atc_en: String,
    #[serde(default)]
    pub instructor: String,
    /// une voix différente pour chaque position ATC (Prévol, Sol, Tour...)
    #[serde(default = "d_true")]
    pub per_station: bool,
    /// son « radio » (bande étroite, compression, souffle) sur la voix de l'ATC
    #[serde(default = "d_true")]
    pub radio_effect: bool,
    /// niveau du souffle de l'effet radio (0,04 par défaut ; 0 = aucun)
    #[serde(default = "d_radio_noise")]
    pub radio_noise: f32,
    /// moteur des voix du contrôle, du copilote et du trafic : « voicestudio » ou « piper »
    /// (VoiceStudio absent ou en erreur : Piper prend le relais tout seul)
    #[serde(default = "d_voice_engine")]
    pub engine: String,
    #[serde(default)]
    pub voicestudio: VoiceStudioCfg,
}

/// VoiceStudio : voix clonées, générées sur le PC (http://localhost:3900). Les voix sont désignées par le
/// nom de leur profil dans VoiceStudio ; ATC IA lit la liste des profils au démarrage (aucun identifiant en dur).
#[derive(Deserialize, Serialize, Clone)]
pub struct VoiceStudioCfg {
    /// adresse de VoiceStudio
    #[serde(default = "d_vs_url")]
    pub url: String,
    /// délai maximal pour une phrase, en secondes (au-delà : Piper)
    #[serde(default = "d_vs_timeout")]
    pub timeout_s: u64,
    /// graine fixe : une même voix sonne toujours pareil
    #[serde(default = "d_vs_seed")]
    pub seed: i64,
    /// voix de chaque position : prevol, sol, tour, depart, approche, controle, atis
    #[serde(default = "d_vs_controllers")]
    pub controllers: std::collections::BTreeMap<String, String>,
    /// contrôleur aux États-Unis (aéroports K…, P…) quand le contrôle parle anglais
    #[serde(default = "d_vs_us")]
    pub us_controller: String,
    #[serde(default = "d_vs_copilot")]
    pub copilot: String,
    /// chef de cabine (Hina) et second PNC : voix d'interphone, sans effet radio
    #[serde(default = "d_vs_cabin")]
    pub cabin: String,
    #[serde(default = "d_vs_cabin2")]
    pub cabin2: String,
    /// voix de l'instructeur dans VoiceStudio (vide : la voix Piper habituelle)
    #[serde(default)]
    pub instructor: String,
    /// pilotes du trafic : préfixe OACI de la compagnie → voix (une par avion, toujours la même)
    #[serde(default = "d_vs_airlines")]
    pub pilots_by_airline: std::collections::BTreeMap<String, Vec<String>>,
    /// compagnie inconnue : une voix de cette réserve, toujours la même pour un indicatif
    #[serde(default = "d_vs_reserve")]
    pub pilots_reserve: Vec<String>,
    /// lancer VoiceStudio au démarrage d'ATC IA s'il ne répond pas
    #[serde(default = "d_true")]
    pub autostart: bool,
    /// commande qui lance VoiceStudio (« voicestudio » : le programme installé dans ~/.local/bin)
    #[serde(default = "d_vs_start")]
    pub start_command: String,
    /// attente maximale de son démarrage, en secondes
    #[serde(default = "d_vs_wait")]
    pub start_wait_s: u64,
    /// fermer VoiceStudio en quittant ATC IA (seulement s'il a été lancé par ATC IA)
    #[serde(default = "d_true")]
    pub close_on_exit: bool,
}
impl Default for VoiceStudioCfg {
    fn default() -> Self {
        Self { instructor: String::new(), url: d_vs_url(), timeout_s: d_vs_timeout(), seed: d_vs_seed(), controllers: d_vs_controllers(),
               us_controller: d_vs_us(), copilot: d_vs_copilot(), cabin: d_vs_cabin(), cabin2: d_vs_cabin2(), pilots_by_airline: d_vs_airlines(), pilots_reserve: d_vs_reserve(),
               autostart: true, start_command: d_vs_start(), start_wait_s: d_vs_wait(), close_on_exit: true }
    }
}
fn d_radio_noise() -> f32 { 0.04 }
fn d_voice_engine() -> String { "voicestudio".into() }
fn d_vs_url() -> String { "http://localhost:3900".into() }
fn d_vs_timeout() -> u64 { 10 }
fn d_vs_start() -> String { "voicestudio".into() }
fn d_vs_wait() -> u64 { 120 }
fn d_vs_seed() -> i64 { 42 }
fn d_vs_us() -> String { "ATC_US_Approche".into() }
fn d_vs_copilot() -> String { "Copilote_FR_f".into() }
fn d_vs_cabin() -> String { "PNC_FR_f".into() }
fn d_vs_cabin2() -> String { "PNC_FR2_f".into() }
fn d_vs_controllers() -> std::collections::BTreeMap<String, String> {
    [("prevol", "ATC_FR_Sol"), ("sol", "ATC_FR_Sol"), ("tour", "ATC_FR_Tour_f"), ("depart", "ATC_FR_Approche"),
     ("approche", "ATC_FR_Approche"), ("controle", "ATC_FR_Controle"), ("atis", "ATC_FR_Controle")]
        .into_iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}
fn d_vs_airlines() -> std::collections::BTreeMap<String, Vec<String>> {
    let l: &[(&str, &[&str])] = &[
        ("AFR", &["Pilote_FR_1", "Pilote_FR_2", "Pilote_FR_3"]), ("TVF", &["Pilote_FR_2", "Pilote_FR_1"]),
        ("BAW", &["Pilote_UK_1", "Pilote_UK_2_f"]), ("VIR", &["Pilote_UK_2_f", "Pilote_UK_1"]), ("EZY", &["Pilote_UK_1", "Pilote_UK_2_f"]),
        ("UAL", &["Pilote_US_1", "Pilote_US_2_f"]), ("DAL", &["Pilote_US_2_f", "Pilote_US_1"]), ("AAL", &["Pilote_US_1", "Pilote_US_2_f"]),
        ("QFA", &["Pilote_AUS", "Pilote_AUS_f"]), ("AIC", &["Pilote_IND"]), ("CCA", &["Pilote_CHN"]), ("CES", &["Pilote_CHN"]),
        ("JAL", &["Pilote_JPN_f"]), ("ANA", &["Pilote_JPN_f"]), ("AFL", &["Pilote_RUS"])];
    l.iter().map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect())).collect()
}
fn d_vs_reserve() -> Vec<String> {
    ["Pilote_US_1", "Pilote_UK_1", "Pilote_AUS", "Pilote_IND", "Pilote_US_2_f", "Pilote_UK_2_f"].iter().map(|s| s.to_string()).collect()
}

#[derive(Deserialize, Serialize, Clone)]
pub struct InstructorCfg {
    #[serde(default = "d_true")]
    pub enabled: bool,
    /// corriger la phraséologie du pilote après chaque message radio
    #[serde(default = "d_true")]
    pub phraseology: bool,
    /// vitesse d'approche (Vapp) ; modifiable en vol
    #[serde(default)]
    pub vapp_kt: Option<f64>,
    /// l'instructeur parle aussi à voix haute (portes 1000/500 ft, toucher)
    #[serde(default)]
    pub speak: bool,
    /// souffleur : après chaque message ATC, afficher la phrase à transmettre
    #[serde(default = "d_true")]
    pub prompter: bool,
    /// quand montrer la phrase : « toujours », « delai » (après 10 s sans réponse), « erreur » (après une correction)
    #[serde(default = "d_prompter_mode")]
    pub prompter_mode: String,
    /// vitesses maximales des volets (plaquette de l'avion) : « 1 = 250, 5 = 230, ... » (787-9 par défaut)
    #[serde(default = "d_flaps")]
    pub flap_limits: String,
}
fn d_flaps() -> String { "1 = 250, 5 = 230, 15 = 215, 20 = 210, 25 = 180, 30 = 170".into() }

/// Lit « 1 = 250, 5 = 230 » en [(\"1\", 250.0), (\"5\", 230.0)].
pub fn parse_flap_limits(s: &str) -> Vec<(String, f64)> {
    s.split([',', ';', '\n']).filter_map(|p| {
        let (c, v) = p.split_once('=')?;
        let v: f64 = v.trim().trim_end_matches("kt").trim().parse().ok()?;
        let c = c.trim();
        (!c.is_empty() && c.len() <= 6 && (60.0..400.0).contains(&v)).then(|| (c.to_string(), v))
    }).take(10).collect()
}
fn d_prompter_mode() -> String { "toujours".into() }

#[derive(Deserialize, Serialize, Clone)]
pub struct WebCfg {
    #[serde(default = "d_web_port")]
    pub port: u16,
    /// true : page accessible depuis une tablette/un téléphone du réseau local
    #[serde(default = "d_true")]
    pub lan: bool,
    #[serde(default = "d_true")]
    pub open_browser: bool,
    /// code d'accès à la page (créé automatiquement)
    #[serde(default)]
    pub token: String,
}

fn d_host() -> String { "127.0.0.1".into() }
fn d_port() -> u16 { 49000 }
fn d_link() -> String { "auto".into() }
fn d_lang() -> String { "fr".into() }
fn d_true() -> bool { true }
fn d_duck() -> u32 { 50 }
fn d_provider() -> String { "anthropic".into() }
fn d_model() -> String { "claude-haiku-5-5".into() }
fn d_keyenv() -> String { "ANTHROPIC_API_KEY".into() }
fn d_base_url() -> String { "https://api.deepseek.com".into() }
fn d_ollama_url() -> String { "http://localhost:11434".into() }
fn d_ollama_model() -> String { "llama3.1:8b".into() }
fn d_rate() -> i32 { 1 }
fn d_web_port() -> u16 { 8080 }

impl Default for XplaneCfg {
    fn default() -> Self { Self { host: d_host(), port: d_port(), path: String::new(), link: d_link() } }
}
impl Default for AtcCfg {
    fn default() -> Self { Self { language: d_lang(), strict_frequency: true, atis_ia: false, force_planned_runway: false, taxi_guidance: true, taxi_callouts: true, copilot_ask: true, strict_charts: true } }
}
impl Default for LlmCfg {
    fn default() -> Self {
        Self { provider: d_provider(), model: d_model(), api_key: String::new(), api_key_env: d_keyenv(),
               base_url: d_base_url(), ollama_url: d_ollama_url(), ollama_model: d_ollama_model() }
    }
}
impl Default for VoiceCfg {
    fn default() -> Self { Self { tts_enabled: true, rate: 1, atc_fr: String::new(), atc_en: String::new(),
                                   instructor: String::new(), per_station: true, radio_effect: true,
                                   radio_noise: d_radio_noise(), engine: d_voice_engine(), voicestudio: VoiceStudioCfg::default() } }
}
impl Default for InstructorCfg {
    fn default() -> Self { Self { enabled: true, phraseology: true, vapp_kt: None, speak: false, prompter: true, prompter_mode: d_prompter_mode(), flap_limits: d_flaps() } }
}
impl Default for WebCfg {
    fn default() -> Self { Self { port: d_web_port(), lan: true, open_browser: true, token: String::new() } }
}

pub fn load(path: &str) -> Result<Config, String> {
    let txt = std::fs::read_to_string(path).map_err(|e| format!("lecture de {path} : {e}"))?;
    serde_yaml::from_str(&txt).map_err(|e| format!("erreur dans {path} : {e}"))
}

pub fn save(path: &str, cfg: &Config) -> Result<(), String> {
    let body = serde_yaml::to_string(cfg).map_err(|e| e.to_string())?;
    let txt = format!("# Configuration du contrôleur aérien IA.\n\
                       # Ce fichier est modifié par la page de configuration (onglet « Configuration »).\n{body}");
    std::fs::write(path, txt).map_err(|e| format!("écriture de {path} : {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exemple_et_ancienne_configuration() {
        // le modèle livré se lit, avec les réglages VoiceStudio
        let c: Config = serde_yaml::from_str(include_str!("../config.example.yaml")).unwrap();
        assert_eq!(c.voice.engine, "voicestudio");
        assert_eq!(c.voice.voicestudio.controllers["tour"], "ATC_FR_Tour_f");
        assert_eq!(c.voice.voicestudio.pilots_by_airline["BAW"], vec!["Pilote_UK_1", "Pilote_UK_2_f"]);
        // une configuration d'avant la 3.6.3 (sans ces réglages) prend les valeurs par défaut
        let old: Config = serde_yaml::from_str("voice:\n  tts_enabled: true\n  rate: 1\n").unwrap();
        assert_eq!((old.voice.engine.as_str(), old.voice.voicestudio.url.as_str(), old.voice.voicestudio.seed), ("voicestudio", "http://localhost:3900", 42));
        assert!((old.voice.radio_noise - 0.04).abs() < 1e-6);
    }
}
