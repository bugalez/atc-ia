//! Deuxième écran : page web (PC, tablette, téléphone) avec la radio,
//! l'instructeur et la configuration.
//!
//! Le programme garde un journal des messages et un « état » du vol ; la page
//! les interroge chaque seconde. Ce que l'on tape sur la page est envoyé dans
//! la même file que le clavier du terminal.
use crate::config::{self, Config};
use serde::Serialize;
use serde_json::{json, Value};
use std::io::Read;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

const PAGE: &str = include_str!("../ui/index.html");
const MAX_ENTRIES: usize = 600;

#[derive(Serialize, Clone)]
struct Entry {
    id: u64,
    time: String,
    role: &'static str,
    tag: String,
    text: String,
    /// détails pour la page : type de message ATC, éléments à collationner, réponse attendue
    #[serde(skip_serializing_if = "Option::is_none")]
    meta: Option<Value>,
}

#[derive(Default)]
struct Shared {
    entries: Vec<Entry>,
    next_id: u64,
    status: Value,
    /// change à chaque lancement et à chaque nouveau vol : la page efface alors sa conversation
    epoch: u64,
}

static SHARED: OnceLock<Arc<Mutex<Shared>>> = OnceLock::new();
static VOICES: OnceLock<Arc<crate::voice::Voices>> = OnceLock::new();
static WIN_VOICES: Mutex<Option<Vec<(String, String)>>> = Mutex::new(None);
static THINKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static INSTALLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Texte dicté à vérifier avant émission (n°, texte) : la page le met dans la zone de saisie.
static DRAFT: Mutex<(u64, String)> = Mutex::new((0, String::new()));

pub fn is_thinking() -> bool {
    THINKING.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn set_draft(text: &str) {
    let mut d = DRAFT.lock().unwrap();
    d.0 += 1;
    d.1 = text.to_string();
}

type MicShared = Arc<Mutex<crate::mic::MicRuntime>>;
static MIC: OnceLock<MicShared> = OnceLock::new();

pub fn init_mic(m: MicShared) {
    let _ = MIC.set(m);
}

pub fn mic_cfg() -> Option<MicShared> {
    MIC.get().cloned()
}

pub fn init_voices(v: crate::voice::Voices) {
    let _ = VOICES.set(Arc::new(v));
}

pub fn voices() -> Option<Arc<crate::voice::Voices>> {
    VOICES.get().cloned()
}

/// Voix Windows installées (demandées une fois, puis gardées en mémoire).
pub fn windows_voices() -> Vec<(String, String)> {
    let mut cache = WIN_VOICES.lock().unwrap();
    if cache.is_none() {
        *cache = Some(voices().map(|v| v.windows_voices()).unwrap_or_default());
    }
    cache.clone().unwrap_or_default()
}

/// L'IA est en train de répondre (affiché sur la page, bouton Émettre bloqué).
pub fn set_thinking(on: bool) {
    THINKING.store(on, std::sync::atomic::Ordering::SeqCst);
}

fn shared() -> &'static Arc<Mutex<Shared>> {
    SHARED.get_or_init(|| Arc::new(Mutex::new(Shared { next_id: 1,
        // à chaque lancement d'ATC IA un numéro différent : une page restée ouverte efface l'ancienne conversation
        epoch: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        ..Default::default() })))
}

fn role_of(tag: &str) -> &'static str {
    match tag {
        "PILOTE" => "pilot",
        "QUESTION" => "question",
        "INSTRUCTEUR" | "DÉBRIEFING" => "instructor",
        "radar" => "radar",
        "radio" => "radio",
        "Erreur IA" => "error",
        "COPILOTE" | "PNC" => "crew",
        "INTERPHONE" => "intercom",
        "TRAFIC" => "traffic",
        "PRÉVOL" | "SOL" | "TOUR" | "DÉPART" | "APPROCHE" | "CONTRÔLE" | "ATIS" | "UNICOM" | "DELIVERY"
        | "GROUND" | "TOWER" | "DEPARTURE" | "APPROACH" | "CONTROL" => "atc",
        _ => "system",
    }
}

/// Ajoute une ligne au journal affiché sur la page, avec ses détails éventuels (messages ATC).
pub fn push_meta(time: &str, tag: &str, text: &str, meta: Option<Value>) {
    let mut sh = shared().lock().unwrap();
    let id = sh.next_id;
    sh.next_id += 1;
    sh.entries.push(Entry { id, time: time.into(), role: role_of(tag), tag: tag.into(), text: text.into(), meta });
    let n = sh.entries.len();
    if n > MAX_ENTRIES { sh.entries.drain(..n - MAX_ENTRIES); }
}

/// Nouveau vol : la conversation de la page repart de zéro (le journal.txt garde tout).
pub fn new_flight() {
    let mut sh = shared().lock().unwrap();
    sh.entries.clear();
    sh.epoch += 1;
}

/// Met à jour l'état du vol affiché sur la page.
pub fn set_status(v: Value) {
    shared().lock().unwrap().status = v;
}

/// Adresse IP de ce PC sur le réseau local (pour la tablette).
pub fn local_ip() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.168.1.1:80").or_else(|_| s.connect("10.0.0.1:80")).ok()?; // aucun paquet n'est envoyé
    Some(s.local_addr().ok()?.ip().to_string())
}

fn respond(req: tiny_http::Request, code: u16, ctype: &str, body: String) {
    let h = tiny_http::Header::from_bytes("Content-Type", ctype).unwrap();
    let nc = tiny_http::Header::from_bytes("Cache-Control", "no-store").unwrap();
    let _ = req.respond(tiny_http::Response::from_string(body).with_status_code(code).with_header(h).with_header(nc));
}

fn json_resp(req: tiny_http::Request, code: u16, v: Value) {
    respond(req, code, "application/json; charset=utf-8", v.to_string());
}

/// Crée un code d'accès aléatoire (8 caractères, sans caractères ambigus).
pub fn new_token() -> String {
    use rand::Rng;
    const CH: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    let mut r = rand::thread_rng();
    (0..8).map(|_| CH[r.gen_range(0..CH.len())] as char).collect()
}

fn header<'a>(req: &'a tiny_http::Request, name: &str) -> Option<&'a str> {
    req.headers().iter().find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name)).map(|h| h.value.as_str())
}

/// Protection contre le « DNS rebinding » : on n'accepte que localhost ou une adresse IP.
fn host_ok(req: &tiny_http::Request) -> bool {
    let Some(host) = header(req, "Host") else { return false };
    let name = if host.starts_with('[') { host.split(']').next().unwrap_or("").trim_start_matches('[') }
               else { host.rsplit_once(':').map_or(host, |(h, _)| h) };
    name.eq_ignore_ascii_case("localhost") || name.parse::<std::net::IpAddr>().is_ok()
}

/// Comparaison en temps constant (ne révèle pas le code caractère par caractère).
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn cookie_token(req: &tiny_http::Request) -> Option<String> {
    header(req, "Cookie")?.split(';').find_map(|c| c.trim().strip_prefix("atc_token=").map(String::from))
}

fn config_for_page(cfg_path: &str) -> Value {
    let cfg = config::load(cfg_path).unwrap_or_default();
    let has_key = !cfg.llm.api_key.trim().is_empty();
    let mut v = serde_json::to_value(&cfg).unwrap_or(json!({}));
    v["llm"]["api_key"] = json!(""); // la clé n'est jamais renvoyée à la page
    v["llm"]["has_api_key"] = json!(has_key);
    v["llm"]["env_key_present"] = json!(std::env::var(&cfg.llm.api_key_env).is_ok());
    v["web"]["token"] = json!(""); // le code d'accès n'est pas modifiable depuis la page
    v
}

fn save_from_page(cfg_path: &str, body: &str) -> Result<(), String> {
    let mut v: Value = serde_json::from_str(body).map_err(|e| format!("données invalides : {e}"))?;
    if let Some(llm) = v.get_mut("llm").and_then(|l| l.as_object_mut()) {
        llm.remove("has_api_key");
        llm.remove("env_key_present");
    }
    let mut new: Config = serde_json::from_value(v).map_err(|e| format!("configuration invalide : {e}"))?;
    // clé laissée vide sur la page = on garde la clé déjà enregistrée
    if new.llm.api_key.trim().is_empty() {
        if let Ok(old) = config::load(cfg_path) { new.llm.api_key = old.llm.api_key; }
    }
    // valeurs non modifiables depuis la page
    if let Ok(old) = config::load(cfg_path) { new.web = old.web; }
    let local = |u: &str| u.starts_with("http://localhost") || u.starts_with("http://127.0.0.1");
    if !new.llm.base_url.starts_with("https://") && !local(&new.llm.base_url) {
        return Err("l'adresse de l'API doit commencer par https:// (sinon ta clé circulerait en clair)".into());
    }
    new.flight.origin = new.flight.origin.trim().to_uppercase();
    new.flight.destination = new.flight.destination.trim().to_uppercase();
    for code in [&new.flight.origin, &new.flight.destination] {
        if !code.is_empty() && !crate::airport::valid_icao(code) {
            return Err(format!("code OACI invalide : « {code} » (lettres et chiffres uniquement)"));
        }
    }
    for c in [&mut new.crew.pushback_cmd, &mut new.crew.pushback_stop_cmd] {
        *c = c.trim().to_string();
        if !c.is_empty() && !config::valid_xp_path(c) {
            return Err(format!("commande de repoussage invalide : « {c} » (exemple : BetterPushback/start)"));
        }
    }
    if new.crew.commands.len() > 4000 { return Err("commandes de l'avion : texte trop long".into()); }
    config::save(cfg_path, &new)
}

/// Démarre la page ; si le port est pris (autre logiciel, ou programme déjà lancé),
/// essaie les 9 ports suivants. Renvoie le port réellement utilisé.
pub fn start(cfg_path: String, port: u16, lan: bool, token: String, tx: Sender<String>) -> Result<u16, String> {
    let host = if lan { "0.0.0.0" } else { "127.0.0.1" };
    let (server, port) = (port..port.saturating_add(10))
        .find_map(|p| tiny_http::Server::http((host, p)).ok().map(|s| (s, p)))
        .ok_or_else(|| format!("ports {port} à {} tous occupés", port.saturating_add(9)))?;
    thread::spawn(move || {
        for mut req in server.incoming_requests() {
            let url = req.url().to_string();
            let (path, query) = url.split_once('?').unwrap_or((&url, ""));
            if path == "/favicon.ico" {
                let _ = req.respond(tiny_http::Response::empty(204));
                continue;
            }
            if !host_ok(&req) {
                respond(req, 403, "text/plain; charset=utf-8", "accès refusé".into());
                continue;
            }
            let url_token = query.split('&').find_map(|kv| kv.strip_prefix("t=")).map(String::from);
            let authorized = url_token.as_deref().or(cookie_token(&req).as_deref()).is_some_and(|t| same(t, &token));
            if !authorized {
                respond(req, 401, "text/html; charset=utf-8", "<!doctype html><meta charset=utf-8>\
                    <body style='font-family:sans-serif;background:#111;color:#eee;padding:2em'>\
                    <h2>Code d'accès requis</h2><form>Code affiché dans la console du programme : \
                    <input name=t autofocus> <button>Entrer</button></form>".into());
                continue;
            }
            let mut body = String::new();
            let _ = req.as_reader().take(1 << 20).read_to_string(&mut body);
            match (req.method(), path) {
                (tiny_http::Method::Get, "/") => {
                    // le code est mémorisé dans un cookie réservé à cette page (SameSite=Strict : anti-CSRF)
                    let ck = tiny_http::Header::from_bytes("Set-Cookie",
                        format!("atc_token={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age=31536000")).unwrap();
                    let h = tiny_http::Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap();
                    let csp = tiny_http::Header::from_bytes("Content-Security-Policy",
                        "default-src 'self'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' data:; \
                         connect-src 'self'; frame-ancestors 'none'; form-action 'self'").unwrap();
                    let nosniff = tiny_http::Header::from_bytes("X-Content-Type-Options", "nosniff").unwrap();
                    let _ = req.respond(tiny_http::Response::from_string(PAGE).with_header(h).with_header(ck)
                        .with_header(csp).with_header(nosniff));
                }
                (tiny_http::Method::Get, "/api/state") => {
                    let since: u64 = query.split('&').find_map(|kv| kv.strip_prefix("since="))
                        .and_then(|v| v.parse().ok()).unwrap_or(0);
                    let sh = shared().lock().unwrap();
                    let entries: Vec<&Entry> = sh.entries.iter().filter(|e| e.id > since).collect();
                    let draft = { let d = DRAFT.lock().unwrap(); json!({ "id": d.0, "text": d.1 }) };
                    let speaking = voices().is_some_and(|v| v.busy.load(std::sync::atomic::Ordering::SeqCst));
                    let v = json!({ "entries": entries, "status": sh.status, "epoch": sh.epoch,
                                    "thinking": THINKING.load(std::sync::atomic::Ordering::SeqCst), "speaking": speaking,
                                    "installing": INSTALLING.load(std::sync::atomic::Ordering::SeqCst),
                                    "version": env!("CARGO_PKG_VERSION"),
                                    "mic": crate::mic::STATE.load(std::sync::atomic::Ordering::SeqCst),
                                    "level": crate::mic::LEVEL.load(std::sync::atomic::Ordering::SeqCst),
                                    "mic_to": crate::mic::TARGET.load(std::sync::atomic::Ordering::SeqCst),
                                    "draft": draft });
                    drop(sh);
                    json_resp(req, 200, v);
                }
                (tiny_http::Method::Post, "/api/send") => {
                    let text = serde_json::from_str::<Value>(&body).ok()
                        .and_then(|v| v["text"].as_str().map(String::from)).unwrap_or_default();
                    let ok = !text.trim().is_empty() && tx.send(text).is_ok();
                    json_resp(req, if ok { 200 } else { 400 }, json!({ "ok": ok }));
                }
                (tiny_http::Method::Get, "/api/copilot/actions") => {
                    let list: Vec<Value> = crate::copilot::ACTIONS.iter()
                        .map(|a| json!({ "id": a.id, "label": a.label, "param": a.param })).collect();
                    json_resp(req, 200, json!(list));
                }
                (tiny_http::Method::Post, "/api/copilot/test") => {
                    // seulement un identifiant de la liste fermée
                    let id = serde_json::from_str::<Value>(&body).ok().and_then(|v| v["id"].as_str().map(String::from)).unwrap_or_default();
                    let ok = crate::copilot::find(&id).is_some() && tx.send(format!("/copilote-test {id}")).is_ok();
                    json_resp(req, if ok { 200 } else { 400 }, json!({ "ok": ok }));
                }
                (tiny_http::Method::Post, "/api/replay") => {
                    let ok = tx.send("/repeter".into()).is_ok();
                    json_resp(req, 200, json!({ "ok": ok }));
                }
                (tiny_http::Method::Get, "/api/config") => json_resp(req, 200, config_for_page(&cfg_path)),
                // X-Plane 11 et 12 trouvés sur l'ordinateur, pour le choix rapide « Simulateur » (3.7.0)
                (tiny_http::Method::Get, "/api/xplanes") => json_resp(req, 200, json!({ "installs":
                    crate::airport::find_xplane_installs().into_iter().map(|(p, v)| json!({ "path": p, "version": v })).collect::<Vec<_>>() })),
                (tiny_http::Method::Post, "/api/config") => match save_from_page(&cfg_path, &body) {
                    Ok(()) => {
                        let _ = tx.send("/reload".into());
                        json_resp(req, 200, json!({ "ok": true }));
                    }
                    Err(e) => json_resp(req, 400, json!({ "ok": false, "error": e })),
                },
                (tiny_http::Method::Post, "/api/simbrief") => {
                    let user = serde_json::from_str::<Value>(&body).ok()
                        .and_then(|v| v["username"].as_str().map(String::from)).unwrap_or_default();
                    let mut fp = config::FlightPlan::default();
                    match crate::briefing::apply_simbrief(&mut fp, user.trim()) {
                        Ok(()) => json_resp(req, 200, json!({ "ok": true, "flight": fp })),
                        Err(e) => json_resp(req, 400, json!({ "ok": false, "error": e })),
                    }
                }
                (tiny_http::Method::Get, "/api/voices") => {
                    let win = windows_voices();
                    let installed = crate::piper::installed_voices();
                    let catalog: Vec<Value> = crate::piper::CATALOG.iter().map(|(id, lang, label)| json!({
                        "id": id, "lang": lang, "label": label, "installed": installed.iter().any(|v| v.id == *id) })).collect();
                    json_resp(req, 200, json!({ "options": crate::voice::options(&win), "piper_engine": crate::piper::engine_installed(),
                        "catalog": catalog, "windows_count": win.len() }));
                }
                (tiny_http::Method::Post, "/api/voice/test") => {
                    let v: Value = serde_json::from_str(&body).unwrap_or(json!({}));
                    let spec = v["spec"].as_str().and_then(crate::voice::VoiceSpec::parse);
                    let text: String = v["text"].as_str().unwrap_or("Tahiti 7, piste 25 droite, autorisé décollage, vent 250 degrés 8 nœuds.")
                        .chars().take(300).collect();
                    match (spec, voices()) {
                        (Some(spec), Some(vs)) => {
                            vs.say(crate::voice::Utterance { text, voice: spec, radio: v["radio"].as_bool().unwrap_or(false), gain: 1.0 });
                            json_resp(req, 200, json!({ "ok": true }));
                        }
                        _ => json_resp(req, 400, json!({ "ok": false, "error": "voix invalide" })),
                    }
                }
                (tiny_http::Method::Post, "/api/piper/remove") => {
                    let v: Value = serde_json::from_str(&body).unwrap_or(json!({}));
                    match crate::piper::remove_voice(v["voice"].as_str().unwrap_or("")) {
                        Ok(()) => { crate::log("Piper", &format!("voix supprimée : {}", v["voice"].as_str().unwrap_or(""))); json_resp(req, 200, json!({ "ok": true })) }
                        Err(e) => json_resp(req, 400, json!({ "ok": false, "error": e })),
                    }
                }
                (tiny_http::Method::Post, "/api/piper/install") => {
                    let v: Value = serde_json::from_str(&body).unwrap_or(json!({}));
                    let ids: Vec<String> = v["voices"].as_array().into_iter().flatten()
                        .filter_map(|x| x.as_str()).filter(|x| crate::piper::valid_id(x)).map(String::from).collect();
                    if ids.is_empty() || ids.iter().any(|i| !crate::piper::CATALOG.iter().any(|(c, _, _)| c == i)) {
                        json_resp(req, 400, json!({ "ok": false, "error": "voix inconnue" }));
                    } else if INSTALLING.swap(true, std::sync::atomic::Ordering::SeqCst) {
                        json_resp(req, 409, json!({ "ok": false, "error": "installation déjà en cours" }));
                    } else {
                        thread::spawn(move || {
                            let res = crate::piper::install(&ids, &|m| crate::log("Piper", &m));
                            match res {
                                Ok(()) => crate::log("Piper", "installation terminée : choisis tes voix dans Configuration, puis enregistre"),
                                Err(e) => crate::log("Piper", &format!("échec de l'installation : {e}")),
                            }
                            INSTALLING.store(false, std::sync::atomic::Ordering::SeqCst);
                        });
                        json_resp(req, 200, json!({ "ok": true }));
                    }
                }
                (tiny_http::Method::Post, "/api/ptt") => {
                    let v = serde_json::from_str::<Value>(&body).unwrap_or(Value::Null);
                    let down = v["down"].as_bool().unwrap_or(false);
                    let target = if v["to"] == "instructeur" { &crate::mic::PAGE_PTT_INSTR }
                                 else if v["to"] == "copilote" { &crate::mic::PAGE_PTT_COPILOT }
                                 else if v["to"] == "cabine" { &crate::mic::PAGE_PTT_CABIN } else { &crate::mic::PAGE_PTT };
                    target.store(down, std::sync::atomic::Ordering::SeqCst);
                    json_resp(req, 200, json!({ "ok": true }));
                }
                (tiny_http::Method::Post, "/api/ptt/learn") => {
                    // l'utilisateur appuie sur le bouton de son joystick dans les 10 secondes
                    // (dans un fil à part : la page continue de se mettre à jour pendant l'attente)
                    thread::spawn(move || match crate::mic::learn_joystick(std::time::Duration::from_secs(10)) {
                        Some((j, b)) => json_resp(req, 200, json!({ "ok": true, "joystick": j, "button": b })),
                        None => json_resp(req, 200, json!({ "ok": false,
                            "error": "aucun bouton détecté (joystick branché ? appuie dans les 10 secondes)" })),
                    });
                }
                (tiny_http::Method::Get, "/api/mic") => {
                    let models: Vec<Value> = crate::whisper::MODELS.iter().map(|(m, l)| json!({
                        "id": m, "label": l, "installed": crate::whisper::model_path(m).is_some() })).collect();
                    json_resp(req, 200, json!({ "engine": crate::whisper::server_path().is_some(), "models": models }));
                }
                (tiny_http::Method::Post, "/api/whisper/install") => {
                    let model = serde_json::from_str::<Value>(&body).ok().and_then(|v| v["model"].as_str().map(String::from))
                        .unwrap_or_default();
                    if !crate::whisper::valid_model(&model) {
                        json_resp(req, 400, json!({ "ok": false, "error": "modèle inconnu" }));
                    } else if INSTALLING.swap(true, std::sync::atomic::Ordering::SeqCst) {
                        json_resp(req, 409, json!({ "ok": false, "error": "installation déjà en cours" }));
                    } else {
                        thread::spawn(move || {
                            match crate::whisper::install(&model, &|m| crate::log("Whisper", &m)) {
                                Ok(()) => crate::log("Whisper", "installation terminée : coche « Parler au micro » dans Configuration, puis enregistre"),
                                Err(e) => crate::log("Whisper", &format!("échec de l'installation : {e}")),
                            }
                            INSTALLING.store(false, std::sync::atomic::Ordering::SeqCst);
                        });
                        json_resp(req, 200, json!({ "ok": true }));
                    }
                }
                (tiny_http::Method::Get, "/api/fms") => {
                    let path = config::load(&cfg_path).map(|c| c.xplane.path).unwrap_or_default();
                    json_resp(req, 200, json!({ "files": crate::fms::list(&path),
                        "folder": crate::fms::folder(&path).to_string_lossy() }));
                }
                (tiny_http::Method::Post, "/api/fms/import") => {
                    let path = config::load(&cfg_path).map(|c| c.xplane.path).unwrap_or_default();
                    let name = serde_json::from_str::<Value>(&body).ok().and_then(|v| v["name"].as_str().map(String::from)).unwrap_or_default();
                    match crate::fms::load(&path, &name) {
                        Ok(p) => json_resp(req, 200, json!({ "ok": true, "plan": p })),
                        Err(e) => json_resp(req, 400, json!({ "ok": false, "error": e })),
                    }
                }
                _ => respond(req, 404, "text/plain", "introuvable".into()),
            }
        }
    });
    Ok(port)
}

pub fn open_browser(url: &str) {
    if cfg!(windows) {
        let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    } else if cfg!(target_os = "linux") {
        // le navigateur par défaut d'Ubuntu (l'adresse est passée telle quelle, jamais à un shell)
        let _ = std::process::Command::new("xdg-open").arg(url)
            .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
    }
}
