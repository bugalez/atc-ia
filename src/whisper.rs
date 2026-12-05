//! Reconnaissance vocale Whisper (whisper.cpp), sur le PC, sans Internet.
//!
//! Installation guidée depuis les sources officielles (GitHub de whisper.cpp,
//! modèle sur Hugging Face), avec les mêmes protections que Piper.
//! Le serveur Whisper n'écoute que sur 127.0.0.1, sur un port choisi au hasard :
//! il est inaccessible depuis le réseau.
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub const DIR: &str = "whisper";
// Depuis la v1.9.5, les versions officielles ne contiennent plus de binaire Windows :
// on prend la dernière qui en publie un (v1.9.2), avec deux versions de secours.
const ENGINE_URLS: [&str; 3] = [
    "https://github.com/ggml-org/whisper.cpp/releases/download/v1.9.2/whisper-bin-x64.zip",
    "https://github.com/ggml-org/whisper.cpp/releases/download/v1.8.7/whisper-bin-x64.zip",
    "https://github.com/ggml-org/whisper.cpp/releases/download/v1.8.4/whisper-bin-x64.zip",
];
const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";
pub const MODELS: [(&str, &str); 2] = [("small", "≈ 470 Mo, précis (conseillé)"), ("base", "≈ 150 Mo, rapide")];

fn server_name() -> &'static str {
    if cfg!(windows) { "whisper-server.exe" } else { "whisper-server" }
}

/// Cherche l'exécutable du serveur (l'archive le range parfois dans un sous-dossier).
pub fn server_path() -> Option<PathBuf> {
    fn find(dir: &Path, depth: u32) -> Option<PathBuf> {
        let p = dir.join(server_name());
        if p.is_file() { return Some(p); }
        if depth == 0 { return None; }
        std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir())
            .find_map(|d| find(&d, depth - 1))
    }
    find(&crate::data::path(DIR), 3)
}

pub fn valid_model(m: &str) -> bool {
    MODELS.iter().any(|(n, _)| *n == m)
}

pub fn model_path(m: &str) -> Option<PathBuf> {
    valid_model(m).then(|| crate::data::path(DIR).join(format!("ggml-{m}.bin"))).filter(|p| p.is_file())
}

/// Linux : whisper.cpp ne publie pas de programme tout fait ; on le compile depuis le dépôt officiel
/// (git, cmake et un compilateur C++ : `sudo apt install git cmake build-essential`). Quelques minutes.
fn build_linux(progress: &dyn Fn(String)) -> Result<(), String> {
    let have = |exe: &str| Command::new(exe).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    for exe in ["git", "cmake", "c++"] {
        if !have(exe) { return Err(format!("{exe} manque : sudo apt install git cmake build-essential, puis recommence")); }
    }
    let src = crate::data::path(DIR).join("whisper.cpp");
    if !src.join("CMakeLists.txt").is_file() {
        progress("téléchargement des sources de whisper.cpp (GitHub)…".into());
        let st = Command::new("git").args(["clone", "--depth", "1", "--branch", "v1.8.4", "https://github.com/ggml-org/whisper.cpp"])
            .arg(&src).stdout(Stdio::null()).stderr(Stdio::null()).status().map_err(|e| format!("git : {e}"))?;
        if !st.success() { return Err("téléchargement de whisper.cpp impossible".into()); }
    }
    progress("compilation de Whisper (2 à 10 minutes, une seule fois)…".into());
    let build = src.join("build");
    let st = Command::new("cmake").arg("-S").arg(&src).arg("-B").arg(&build).args(["-DCMAKE_BUILD_TYPE=Release", "-DBUILD_SHARED_LIBS=OFF"])
        .stdout(Stdio::null()).stderr(Stdio::null()).status().map_err(|e| format!("cmake : {e}"))?;
    if !st.success() { return Err("préparation de la compilation de Whisper impossible".into()); }
    let jobs = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).to_string();
    let st = Command::new("cmake").arg("--build").arg(&build).args(["--config", "Release", "--target", "whisper-server", "-j", &jobs])
        .stdout(Stdio::null()).stderr(Stdio::null()).status().map_err(|e| format!("cmake : {e}"))?;
    if !st.success() { return Err("compilation de Whisper impossible".into()); }
    let bin = build.join("bin").join("whisper-server");
    if !bin.is_file() { return Err("whisper-server introuvable après la compilation".into()); }
    std::fs::copy(&bin, crate::data::path(DIR).join("whisper-server")).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(crate::data::path(DIR).join("whisper-server"), std::fs::Permissions::from_mode(0o755));
    }
    progress("moteur Whisper compilé".into());
    Ok(())
}

/// Installe le moteur (si besoin) et le modèle. Bloquant : à lancer dans un fil séparé.
pub fn install(model: &str, progress: &dyn Fn(String)) -> Result<(), String> {
    if !valid_model(model) { return Err(format!("modèle inconnu : {model}")); }
    std::fs::create_dir_all(crate::data::path(DIR)).map_err(|e| e.to_string())?;
    if server_path().is_none() && !cfg!(windows) {
        build_linux(progress)?;
    }
    if server_path().is_none() {
        progress("téléchargement du moteur Whisper (≈ 8 Mo)…".into());
        let zip = crate::data::path(DIR).join("whisper-bin-x64.zip");
        let mut last_err = String::new();
        let mut ok = false;
        for url in ENGINE_URLS {
            match crate::piper::download(url, &zip, progress, 50 << 20) {
                Ok(()) => { ok = true; break; }
                Err(e) => last_err = e,
            }
        }
        if !ok {
            return Err(format!("{last_err}. Solution manuelle : télécharge « whisper-bin-x64.zip » sur \
                github.com/ggml-org/whisper.cpp/releases et décompresse-le dans le dossier « whisper » du programme"));
        }
        let n = crate::piper::extract_zip(&zip, &crate::data::path(DIR))?;
        let _ = std::fs::remove_file(&zip);
        if server_path().is_none() { return Err("whisper-server introuvable après décompression".into()); }
        progress(format!("moteur Whisper installé ({n} fichiers)"));
    }
    if model_path(model).is_none() {
        progress(format!("téléchargement du modèle « {model} » (plusieurs centaines de Mo, patience)…"));
        crate::piper::download(&format!("{MODEL_URL}/ggml-{model}.bin"), &crate::data::path(DIR).join(format!("ggml-{model}.bin")),
                               progress, 700 << 20)?;
        progress(format!("modèle « {model} » installé"));
    }
    Ok(())
}

/// Serveur Whisper local, démarré à la demande et gardé ouvert.
pub struct Server {
    child: Child,
    port: u16,
    http: reqwest::blocking::Client,
    /// derniers messages du serveur (diagnostic en cas d'échec)
    stderr_tail: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<String>>>,
}

impl Server {
    pub fn start(model: &str, lang: &str) -> Result<Server, String> {
        // chemins complets : le serveur est lancé depuis son propre dossier (pour ses DLL)
        let exe = server_path().ok_or("moteur Whisper non installé")?;
        let exe = std::path::absolute(&exe).map_err(|e| e.to_string())?;
        let m = model_path(model).ok_or_else(|| format!("modèle Whisper « {model} » non installé"))?;
        let m = std::path::absolute(&m).map_err(|e| e.to_string())?;
        // port libre choisi par le système, uniquement sur 127.0.0.1
        let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map(|a| a.port())
            .map_err(|e| e.to_string())?;
        let threads = std::thread::available_parallelism().map(|n| n.get().clamp(2, 8)).unwrap_or(4);
        let mut cmd = Command::new(&exe);
        cmd.arg("-m").arg(&m).arg("--host").arg("127.0.0.1").arg("--port").arg(port.to_string())
            .arg("-l").arg(lang).arg("-t").arg(threads.to_string())
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        if let Some(dir) = exe.parent() { cmd.current_dir(dir); }
        crate::piper::hide_window(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| format!("Whisper ne démarre pas : {e}"))?;
        // on vide la sortie d'erreur pour que le processus ne se bloque jamais
        let stderr_tail = std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new()));
        if let Some(err) = child.stderr.take() {
            let tail = stderr_tail.clone();
            std::thread::spawn(move || for l in BufReader::new(err).lines().map_while(Result::ok) {
                let mut t = tail.lock().unwrap();
                t.push_back(l);
                if t.len() > 12 { t.pop_front(); }
            });
        }
        let http = reqwest::blocking::Client::builder().timeout(Duration::from_secs(180)).build().map_err(|e| e.to_string())?;
        // attendre que le modèle soit chargé
        let t0 = Instant::now();
        loop {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() { break; }
            if let Ok(Some(st)) = child.try_wait() { return Err(format!("Whisper s'est arrêté ({st})")); }
            if t0.elapsed() > Duration::from_secs(90) { let _ = child.kill(); return Err("Whisper ne répond pas".into()); }
            std::thread::sleep(Duration::from_millis(300));
        }
        Ok(Server { child, port, http, stderr_tail })
    }

    /// Transcrit un WAV 16 kHz mono. `prompt` : vocabulaire attendu (indicatif, balises…).
    pub fn transcribe(&self, wav: Vec<u8>, lang: &str, prompt: &str) -> Result<String, String> {
        let form = reqwest::blocking::multipart::Form::new()
            .part("file", reqwest::blocking::multipart::Part::bytes(wav).file_name("radio.wav").mime_str("audio/wav").unwrap())
            .text("response_format", "json")
            .text("language", lang.to_string())
            .text("temperature", "0.0")
            .text("prompt", prompt.to_string());
        let r = self.http.post(format!("http://127.0.0.1:{}/inference", self.port)).multipart(form).send()
            .map_err(|e| {
                // erreur détaillée + état du serveur, pour comprendre la panne
                let mut msg = format!("Whisper : {e}");
                let mut src = std::error::Error::source(&e);
                while let Some(s) = src { msg += &format!(" → {s}"); src = s.source(); }
                msg += if e.is_timeout() { " (délai dépassé : 3 minutes)" } else { "" };
                msg
            })?;
        let v: serde_json::Value = r.json().map_err(|e| format!("Whisper : réponse illisible ({e})"))?;
        Ok(clean(v["text"].as_str().unwrap_or("")))
    }
}

impl Server {
    /// Le serveur tourne-t-il encore ? Et ses derniers messages.
    pub fn diagnostic(&mut self) -> String {
        let state = match self.child.try_wait() {
            Ok(Some(st)) => format!("le serveur Whisper s'est ARRÊTÉ ({st})"),
            Ok(None) => "le serveur Whisper tourne toujours".to_string(),
            Err(e) => format!("état du serveur inconnu ({e})"),
        };
        let tail: Vec<String> = self.stderr_tail.lock().unwrap().iter().cloned().collect();
        format!("{state} ; derniers messages : {}", if tail.is_empty() { "aucun".into() } else { tail.join(" | ") })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// Reconnaissance en ligne par DeepSeek (POST /v1/tools/asr, WAV 16 bits, langue détectée seule).
/// La clé n'est envoyée qu'en https (ou au PC lui-même pour les tests).
pub fn transcribe_deepseek(base_url: &str, key: &str, wav: Vec<u8>) -> Result<String, String> {
    let base = base_url.trim_end_matches('/');
    if !base.starts_with("https://") && !base.starts_with("http://127.0.0.1") && !base.starts_with("http://localhost") {
        return Err("adresse DeepSeek non chiffrée : la clé n'est pas envoyée".into());
    }
    let client = reqwest::blocking::Client::builder().timeout(Duration::from_secs(60)).build().map_err(|e| e.to_string())?;
    let form = reqwest::blocking::multipart::Form::new()
        .part("file", reqwest::blocking::multipart::Part::bytes(wav).file_name("radio.wav").mime_str("audio/wav").unwrap());
    let r = client.post(format!("{base}/v1/tools/asr")).bearer_auth(key).multipart(form).send()
        .map_err(|e| format!("reconnaissance DeepSeek : {e}"))?;
    let status = r.status();
    let v: serde_json::Value = r.json().map_err(|e| format!("reconnaissance DeepSeek : réponse illisible ({e})"))?;
    if !status.is_success() {
        let msg = v["error"]["message"].as_str().or(v["message"].as_str()).unwrap_or("erreur inconnue");
        return Err(format!("reconnaissance DeepSeek : {status} — {msg}"));
    }
    Ok(clean(v["text"].as_str().unwrap_or("")))
}

/// Nettoie le texte, et écarte les « hallucinations » classiques de Whisper sur du silence.
pub fn clean(t: &str) -> String {
    let t = t.replace(['\n', '\r'], " ").trim().trim_matches(|c| c == '"' || c == '-').trim().to_string();
    let low = t.to_lowercase();
    const PARASITES: [&str; 6] = ["sous-titr", "merci d'avoir regardé", "abonnez-vous", "amara.org", "[musique]", "(musique)"];
    if t.chars().filter(|c| c.is_alphanumeric()).count() < 2 || PARASITES.iter().any(|p| low.contains(p)) {
        return String::new();
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nettoyage() {
        assert_eq!(clean(" Prévol, Tahiti 7, demande clairance.\n"), "Prévol, Tahiti 7, demande clairance.");
        assert_eq!(clean("Sous-titres réalisés par la communauté d'Amara.org"), "");
        assert_eq!(clean(" . "), "");
        assert!(valid_model("small") && !valid_model("../x"));
    }
}
