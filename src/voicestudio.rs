//! VoiceStudio : voix clonées générées sur le PC (modèle OmniVoice), par son API HTTP locale.
//!
//! - au démarrage : `GET /health` puis `GET /profiles` (nom du profil → identifiant), jamais d'identifiant en dur ;
//! - pour chaque phrase : `POST /v1/audio/speech` avec la langue et une graine fixes (voir AGENTS.md § 4) ;
//! - en cas d'erreur ou de délai dépassé, l'appelant passe à Piper : l'ATC ne devient jamais muet.
//!   Après un échec, VoiceStudio est laissé de côté 60 s pour ne pas retarder chaque phrase.
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::RwLock;
use std::time::{Duration, Instant};

struct Studio {
    url: String,
    timeout: Duration,
    seed: i64,
    /// nom du profil → identifiant
    ids: HashMap<String, String>,
    /// laissé de côté jusqu'à cet instant après un échec
    pause_until: Option<Instant>,
    /// une phrase a déjà été générée (modèle chargé) : avant, délai long
    warm: bool,
}

static STUDIO: RwLock<Option<Studio>> = RwLock::new(None);
const PAUSE_AFTER_FAILURE: Duration = Duration::from_secs(60);
/// délai de la première phrase : VoiceStudio charge alors son modèle sur la carte graphique
const FIRST_TIMEOUT: Duration = Duration::from_secs(60);

fn client(timeout: Duration) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder().timeout(timeout).connect_timeout(Duration::from_secs(2))
        .build().map_err(|e| e.to_string())
}

/// Adresse acceptée : http(s), sans identifiants ni chemin exotique.
fn valid_url(u: &str) -> bool {
    reqwest::Url::parse(u).is_ok_and(|x| matches!(x.scheme(), "http" | "https") && x.host_str().is_some() && x.username().is_empty())
}

/// Lit la liste des profils (`[{"id": …, "name": …}, …]`) en table nom → identifiant.
pub fn parse_profiles(v: &Value) -> HashMap<String, String> {
    v.as_array().map(|a| a.iter().filter_map(|p| {
        Some((p["name"].as_str()?.trim().to_string(), p["id"].as_str()?.trim().to_string()))
    }).filter(|(n, i)| !n.is_empty() && !i.is_empty()).collect()).unwrap_or_default()
}

/// Vérifie que VoiceStudio répond et lit ses profils. `Ok(nombre de profils)` ou la raison de l'absence.
pub fn connect(cfg: &crate::config::VoiceStudioCfg) -> Result<usize, String> {
    *STUDIO.write().unwrap() = None;
    let url = cfg.url.trim().trim_end_matches('/').to_string();
    if !valid_url(&url) { return Err(format!("adresse invalide « {url} »")); }
    let c = client(Duration::from_secs(4))?;
    let h = c.get(format!("{url}/health")).send().map_err(|e| format!("pas de réponse de {url} ({})", short(&e)))?;
    if !h.status().is_success() { return Err(format!("{url}/health répond {}", h.status())); }
    let profiles: Value = c.get(format!("{url}/profiles")).send().and_then(|r| r.error_for_status())
        .and_then(|r| r.json()).map_err(|e| format!("liste des profils illisible ({})", short(&e)))?;
    let ids = parse_profiles(&profiles);
    if ids.is_empty() { return Err("aucun profil de voix dans VoiceStudio".into()); }
    let n = ids.len();
    *STUDIO.write().unwrap() = Some(Studio {
        url, timeout: Duration::from_secs(cfg.timeout_s.clamp(2, 60)), seed: cfg.seed, ids, pause_until: None, warm: false });
    Ok(n)
}

fn short(e: &reqwest::Error) -> String {
    if e.is_timeout() { "délai dépassé".into() } else if e.is_connect() { "connexion refusée".into() } else { e.to_string() }
}

/// Le profil existe-t-il dans VoiceStudio (connecté) ?
pub fn has(name: &str) -> bool {
    STUDIO.read().unwrap().as_ref().is_some_and(|s| s.ids.contains_key(name))
}

/// VoiceStudio est-il utilisable maintenant (connecté, pas en pause après un échec) ?
pub fn available() -> bool {
    STUDIO.read().unwrap().as_ref().is_some_and(|s| s.pause_until.is_none_or(|t| Instant::now() >= t))
}

/// Fait dire `text` par le profil `name` dans `lang` (« fr » ou « en ») ; écrit un WAV dans `out`.
pub fn synth(name: &str, text: &str, lang: &str, out: &Path) -> Result<(), String> {
    let (url, id, timeout, seed) = {
        let g = STUDIO.read().unwrap();
        let s = g.as_ref().ok_or("VoiceStudio non connecté")?;
        let id = s.ids.get(name).ok_or_else(|| format!("profil « {name} » absent de VoiceStudio"))?;
        (s.url.clone(), id.clone(), if s.warm { s.timeout } else { s.timeout.max(FIRST_TIMEOUT) }, s.seed)
    };
    let body = json!({
        "model": "omnivoice",
        "voice": id,
        "input": text.chars().take(4000).collect::<String>(),
        "language": if lang == "en" { "English" } else { "French" },
        "response_format": "wav",
        "seed": seed,
    });
    let res = client(timeout).and_then(|c| {
        let r = c.post(format!("{url}/v1/audio/speech")).json(&body).send().map_err(|e| short(&e))?;
        if !r.status().is_success() { return Err(format!("VoiceStudio répond {}", r.status())); }
        let b = r.bytes().map_err(|e| short(&e))?;
        if b.len() < 44 || &b[0..4] != b"RIFF" { return Err("réponse qui n'est pas un son WAV".into()); }
        std::fs::write(out, &b).map_err(|e| e.to_string())
    });
    if let Some(s) = STUDIO.write().unwrap().as_mut() {
        if res.is_ok() { s.warm = true; } else { s.pause_until = Some(Instant::now() + PAUSE_AFTER_FAILURE); }
    }
    res
}

/// Préchauffage, dans un fil à part : une courte phrase générée (non jouée) pour que VoiceStudio charge son
/// modèle avant le premier vrai message. Le programme n'attend pas.
pub fn warm_up(log: fn(&str, &str)) {
    let Some(name) = STUDIO.read().unwrap().as_ref().and_then(|s| s.ids.keys().min().cloned()) else { return };
    std::thread::spawn(move || {
        let out = std::env::temp_dir().join(format!("atc-ia-prechauffage-{}.wav", std::process::id()));
        let t = Instant::now();
        match synth(&name, "Bonjour.", "fr", &out) {
            Ok(()) => log("Voix", &format!("VoiceStudio prêt ({:.1} s pour charger le modèle)", t.elapsed().as_secs_f32())),
            Err(e) => log("Voix", &format!("préchauffage de VoiceStudio : {e} → Piper en attendant (nouvel essai dans une minute)")),
        }
        let _ = std::fs::remove_file(out);
    });
}

// ------------------------------------------------------------------ lancement et fermeture (3.6.5)
/// VoiceStudio lancé par ATC IA : son processus (et son groupe), et s'il faut le fermer en quittant.
struct Launched {
    child: std::process::Child,
    close_on_exit: bool,
}
static LAUNCHED: std::sync::Mutex<Option<Launched>> = std::sync::Mutex::new(None);

/// VoiceStudio répond-il à `GET /health` ?
pub fn healthy(url: &str) -> bool {
    let url = url.trim().trim_end_matches('/');
    valid_url(url) && client(Duration::from_secs(2)).is_ok_and(|c| c.get(format!("{url}/health")).send().is_ok_and(|r| r.status().is_success()))
}

/// Découpe la commande de lancement ; « ~/ » = dossier personnel ; un nom seul introuvable dans le PATH
/// est cherché dans ~/.local/bin (là où VoiceStudio s'installe sous Linux).
pub fn start_command(cmd: &str) -> Option<(std::path::PathBuf, Vec<String>)> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let mut parts = cmd.split_whitespace().map(|p| match (p.strip_prefix("~/"), &home) {
        (Some(rest), Some(h)) => h.join(rest).to_string_lossy().into_owned(),
        _ => p.to_string(),
    });
    let exe = parts.next()?;
    let args: Vec<String> = parts.collect();
    let in_path = |name: &str| std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|f| f.is_file()));
    let path = if exe.contains('/') { std::path::PathBuf::from(&exe) }
        else { in_path(&exe).or_else(|| home.map(|h| h.join(".local/bin").join(&exe)).filter(|f| f.is_file()))? };
    path.is_file().then_some((path, args))
}

/// Au démarrage : si VoiceStudio ne répond pas, le lance et attend qu'il soit prêt. `Ok(true)` : lancé par ATC IA.
pub fn ensure_running(cfg: &crate::config::VoiceStudioCfg, log: fn(&str, &str)) -> Result<bool, String> {
    if healthy(&cfg.url) { return Ok(false); }
    if !cfg.autostart { return Err("VoiceStudio fermé (lancement automatique désactivé)".into()); }
    {
        let mut g = LAUNCHED.lock().unwrap();
        // déjà lancé par ATC IA (configuration rechargée) et toujours en vie : on attend seulement
        let alive = g.as_mut().is_some_and(|l| l.child.try_wait().is_ok_and(|s| s.is_none()));
        if !alive {
            let (exe, args) = start_command(&cfg.start_command)
                .ok_or_else(|| format!("commande de lancement introuvable : « {} » (voice.voicestudio.start_command)", cfg.start_command))?;
            let journal = std::fs::File::create(crate::data::path("voicestudio-demarrage.log")).ok();
            let mut cmd = std::process::Command::new(&exe);
            cmd.args(&args).stdin(std::process::Stdio::null());
            match journal.and_then(|f| f.try_clone().ok().map(|f2| (f, f2))) {
                Some((a, b)) => { cmd.stdout(a).stderr(b); }
                None => { cmd.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()); }
            }
            // groupe de processus à lui : Ctrl+C dans le terminal ne le tue pas en vrac, ATC IA le ferme proprement
            #[cfg(unix)]
            { use std::os::unix::process::CommandExt; cmd.process_group(0); }
            let child = cmd.spawn().map_err(|e| format!("lancement de {} impossible : {e}", exe.display()))?;
            log("Voix", &format!("VoiceStudio fermé : je le lance ({}), patiente…", exe.display()));
            *g = Some(Launched { child, close_on_exit: cfg.close_on_exit });
        }
    }
    let t = Instant::now();
    let wait = Duration::from_secs(cfg.start_wait_s.clamp(10, 600));
    let mut next_note = Duration::from_secs(20);
    while t.elapsed() < wait {
        std::thread::sleep(Duration::from_secs(1));
        if healthy(&cfg.url) {
            log("Voix", &format!("VoiceStudio démarré en {:.0} s", t.elapsed().as_secs_f32()));
            return Ok(true);
        }
        if t.elapsed() >= next_note {
            log("Voix", &format!("VoiceStudio démarre encore ({:.0} s)…", t.elapsed().as_secs_f32()));
            next_note += Duration::from_secs(20);
        }
    }
    Err(format!("VoiceStudio ne répond toujours pas après {} s (voir voicestudio-demarrage.log)", wait.as_secs()))
}

/// En quittant ATC IA : ferme VoiceStudio s'il a été lancé par ATC IA (et que la configuration le demande).
pub fn shutdown(url: &str, log: fn(&str, &str)) {
    let Some(mut l) = LAUNCHED.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    if !l.close_on_exit { return; }
    log("Voix", "fermeture de VoiceStudio (lancé par ATC IA)");
    #[cfg(unix)]
    {
        // tout son groupe : le lanceur et l'application qu'il a ouverte
        let pg = format!("-{}", l.child.id());
        let _ = std::process::Command::new("kill").args(["-TERM", "--", &pg]).status();
        for _ in 0..30 {
            if !healthy(url) { break; }
            std::thread::sleep(Duration::from_millis(200));
        }
        if healthy(url) {
            // l'application s'est détachée de son lanceur : on la retrouve par son nom
            let _ = std::process::Command::new("pkill").args(["-TERM", "-f", "voicestudio-desktop"]).status();
        }
    }
    let _ = l.child.kill();
    let _ = l.child.wait();
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// Faux VoiceStudio : /health, /profiles et /v1/audio/speech (WAV 24 kHz) ; note les requêtes reçues.
    pub fn fake_studio(delay_ms: u64) -> (String, Arc<Mutex<Vec<Value>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(vec![]));
        let s2 = seen.clone();
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut first = String::new();
                if r.read_line(&mut first).is_err() { continue; }
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).is_err() || h.trim().is_empty() { break; }
                    if let Some(v) = h.to_lowercase().strip_prefix("content-length:") { len = v.trim().parse().unwrap_or(0); }
                }
                let mut body = vec![0u8; len];
                let _ = r.read_exact(&mut body);
                let (ctype, out): (&str, Vec<u8>) = if first.starts_with("GET /health") {
                    ("application/json", b"{\"ok\":true}".to_vec())
                } else if first.starts_with("GET /profiles") {
                    ("application/json", br#"[{"id":"ab7aa8d3","name":"Pilote_US_2_f"},{"id":"a1","name":"ATC_FR_Tour_f"},{"id":"a2","name":"ATC_FR_Sol"},{"id":"a3","name":"Pilote_UK_1"},{"id":"a4","name":"Pilote_UK_2_f"},{"id":"a5","name":"Copilote_FR_f"},{"id":"a6","name":"Pilote_US_1"},{"id":"a7","name":"PNC_FR_f"}]"#.to_vec())
                } else {
                    s2.lock().unwrap().push(serde_json::from_slice(&body).unwrap_or(Value::Null));
                    std::thread::sleep(Duration::from_millis(delay_ms));
                    let w = crate::audio::Wav { rate: 24000, samples: (0..2400).map(|i| (i as f32 * 0.1).sin() * 0.5).collect() };
                    ("audio/wav", crate::audio::write_wav(&w))
                };
                let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", out.len());
                let _ = c.write_all(&out);
            }
        });
        (url, seen)
    }

    /// Les tests qui touchent à la connexion (globale) passent l'un après l'autre.
    pub static SERIAL: Mutex<()> = Mutex::new(());

    #[test]
    fn profils_et_synthese() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let (url, seen) = fake_studio(0);
        let cfg = crate::config::VoiceStudioCfg { url, ..Default::default() };
        assert_eq!(connect(&cfg).unwrap(), 8);
        assert!(has("ATC_FR_Tour_f") && !has("Inconnu"));
        let out = std::env::temp_dir().join(format!("atcia-vs-{}.wav", std::process::id()));
        synth("ATC_FR_Tour_f", "autorisé décollage", "fr", &out).unwrap();
        let w = crate::audio::read_wav(&std::fs::read(&out).unwrap()).unwrap();
        assert_eq!(w.rate, 24000);
        let req = seen.lock().unwrap()[0].clone();
        assert_eq!((req["voice"].as_str(), req["language"].as_str(), req["seed"].as_i64(), req["model"].as_str()),
                   (Some("a1"), Some("French"), Some(42), Some("omnivoice")));
        assert!(req.get("num_step").is_none() && req.get("guidance_scale").is_none());
        assert!(synth("Inconnu", "x", "en", &out).is_err());
        let _ = std::fs::remove_file(out);
    }

    /// Lancement automatique d'un « VoiceStudio » (ici un petit serveur Python), puis fermeture en quittant.
    #[test]
    #[cfg(unix)]
    fn lancement_et_fermeture() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        if std::process::Command::new("python3").arg("-V").output().is_err() { eprintln!("python3 absent : test ignoré"); return; }
        let dir = std::env::temp_dir().join(format!("atcia-vs-lance-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let script = dir.join("faux_voicestudio");
        std::fs::write(&script, format!("#!/bin/sh\nsleep 2\nexec python3 -c \"import http.server as h\nclass H(h.BaseHTTPRequestHandler):\n  def do_GET(s): s.send_response(200); s.end_headers(); s.wfile.write(b'ok')\n  def log_message(s,*a): pass\nh.HTTPServer(('127.0.0.1',{port}),H).serve_forever()\"\n")).unwrap();
        std::process::Command::new("chmod").arg("+x").arg(&script).status().unwrap();
        let url = format!("http://127.0.0.1:{port}");
        let cfg = crate::config::VoiceStudioCfg { url: url.clone(), start_command: script.to_string_lossy().into(), start_wait_s: 20, ..Default::default() };
        fn nolog(_: &str, _: &str) {}
        assert!(!healthy(&url));
        assert_eq!(ensure_running(&cfg, nolog), Ok(true), "lancé puis prêt");
        assert!(healthy(&url));
        assert_eq!(ensure_running(&cfg, nolog), Ok(false), "déjà ouvert : rien à lancer");
        shutdown(&url, nolog);
        std::thread::sleep(Duration::from_millis(300));
        assert!(!healthy(&url), "fermé en quittant");
        // commande introuvable : erreur claire
        let bad = crate::config::VoiceStudioCfg { url, start_command: "programme-inexistant-xyz".into(), ..Default::default() };
        assert!(ensure_running(&bad, nolog).unwrap_err().contains("introuvable"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn absent_ou_lent() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // port fermé : erreur claire, pas de plantage
        let cfg = crate::config::VoiceStudioCfg { url: "http://127.0.0.1:9".into(), ..Default::default() };
        assert!(connect(&cfg).is_err());
        assert!(!available());
        assert!(connect(&crate::config::VoiceStudioCfg { url: "file:///etc".into(), ..Default::default() }).is_err());
        // trop lent : délai dépassé, puis mis de côté
        let (url, _) = fake_studio(3500);
        connect(&crate::config::VoiceStudioCfg { url, timeout_s: 2, ..Default::default() }).unwrap();
        let out = std::env::temp_dir().join(format!("atcia-vs-lent-{}.wav", std::process::id()));
        // première phrase (modèle à charger) : délai long, elle passe malgré ses 3,5 s
        synth("ATC_FR_Sol", "bonjour", "fr", &out).unwrap();
        // ensuite, le délai normal (2 s) s'applique
        let t = Instant::now();
        assert!(synth("ATC_FR_Sol", "test", "fr", &out).is_err());
        assert!(t.elapsed() < Duration::from_secs(4));
        assert!(!available(), "mis de côté après un échec");
        *STUDIO.write().unwrap() = None;
    }
}
