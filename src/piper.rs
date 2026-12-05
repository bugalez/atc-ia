//! Voix Piper : moteur de synthèse vocale neuronal, gratuit, qui tourne sur le PC.
//!
//! Installation guidée depuis les sources officielles (GitHub de Piper, voix sur
//! Hugging Face), uniquement en https et vers une liste fermée de sites.
//! Les archives sont décompressées en refusant tout chemin qui sortirait du
//! dossier prévu (protection « zip slip »).
use serde::Serialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

pub const DIR: &str = "piper";
const ENGINE_URL: &str = "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_windows_amd64.zip";
const ENGINE_URL_LINUX: &str = "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_linux_x86_64.tar.gz";
const VOICES_URL: &str = "https://huggingface.co/rhasspy/piper-voices/resolve/main";
const MAX_DOWNLOAD: u64 = 250 * 1024 * 1024;

/// Voix proposées au téléchargement.
pub const CATALOG: &[(&str, &str, &str)] = &[
    ("fr_FR-upmc-medium", "fr", "Jessica (F) et Pierre (H) — conseillé"),
    ("fr_FR-tom-medium", "fr", "Tom (H)"),
    ("fr_FR-siwis-medium", "fr", "Siwis (F)"),
    ("fr_FR-gilles-low", "fr", "Gilles (H), qualité réduite"),
    ("fr_FR-mls-medium", "fr", "125 voix différentes (H/F) — idéal pour varier les contrôleurs"),
    ("en_US-ryan-medium", "en", "Ryan (H, américain)"),
    ("en_US-joe-medium", "en", "Joe (H, américain)"),
    ("en_US-lessac-medium", "en", "Lessac (F, américaine)"),
    ("en_GB-alan-medium", "en", "Alan (H, britannique)"),
    ("en_GB-alba-medium", "en", "Alba (F, britannique)"),
];

#[derive(Serialize, Clone, Debug)]
pub struct InstalledVoice {
    pub id: String,
    pub lang: String,
    pub speakers: Vec<String>,
}

pub fn exe_path() -> PathBuf {
    crate::data::path(DIR).join(if cfg!(windows) { "piper.exe" } else { "piper" })
}

pub fn engine_installed() -> bool {
    exe_path().is_file()
}

fn voices_dir() -> PathBuf {
    crate::data::path(DIR).join("voices")
}

/// Un identifiant de voix valide (lettres, chiffres, _ et -), pour ne jamais construire de chemin piégé.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() < 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn model_path(id: &str) -> Option<PathBuf> {
    valid_id(id).then(|| voices_dir().join(format!("{id}.onnx"))).filter(|p| p.is_file())
}

pub fn installed_voices() -> Vec<InstalledVoice> {
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir(voices_dir()) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
        let Some(id) = name.strip_suffix(".onnx.json") else { continue };
        if !valid_id(id) || !voices_dir().join(format!("{id}.onnx")).is_file() { continue; }
        let meta: Value = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(json!({}));
        let n = meta["num_speakers"].as_u64().unwrap_or(1).max(1) as usize;
        let mut speakers = vec![String::new(); n];
        if let Some(map) = meta["speaker_id_map"].as_object() {
            for (k, v) in map {
                if let Some(i) = v.as_u64().map(|i| i as usize).filter(|i| *i < n) { speakers[i] = k.clone(); }
            }
        }
        for (i, s) in speakers.iter_mut().enumerate() { if s.is_empty() { *s = format!("voix {}", i + 1); } }
        let lang = meta["language"]["code"].as_str().map(|c| c[..2.min(c.len())].to_string())
            .unwrap_or_else(|| id[..2.min(id.len())].to_string());
        out.push(InstalledVoice { id: id.to_string(), lang, speakers });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// Supprime une voix installée (ses deux fichiers).
pub fn remove_voice(id: &str) -> Result<(), String> {
    if !valid_id(id) { return Err("voix invalide".into()); }
    let dir = voices_dir();
    let (m, j) = (dir.join(format!("{id}.onnx")), dir.join(format!("{id}.onnx.json")));
    if !m.is_file() { return Err("voix non installée".into()); }
    std::fs::remove_file(&m).map_err(|_| "voix en cours d'utilisation : choisis une autre voix, enregistre, relance ATC IA puis réessaie".to_string())?;
    let _ = std::fs::remove_file(&j);
    Ok(())
}

// ------------------------------------------------------------------ téléchargement sécurisé
fn host_allowed(url: &reqwest::Url) -> bool {
    let Some(h) = url.host_str() else { return false };
    url.scheme() == "https" && (h == "github.com" || h == "huggingface.co" || h.ends_with(".githubusercontent.com")
        || h.ends_with(".huggingface.co") || h.ends_with(".hf.co"))
}

pub fn download(url: &str, dest: &Path, progress: &dyn Fn(String), max: u64) -> Result<(), String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(900))
        .user_agent("atc-ia/0.2")
        .redirect(reqwest::redirect::Policy::custom(|a| {
            if host_allowed(a.url()) && a.previous().len() < 10 { a.follow() } else { a.error("redirection refusée") }
        }))
        .build().map_err(|e| e.to_string())?;
    let start = reqwest::Url::parse(url).map_err(|e| e.to_string())?;
    if !host_allowed(&start) { return Err(format!("site non autorisé : {url}")); }
    let mut resp = client.get(start).send().map_err(|e| {
        // cause réelle (refus de connexion, certificat, délai...) : la première ligne ne dit souvent rien
        let mut why = e.to_string();
        let mut src = std::error::Error::source(&e);
        while let Some(c) = src { why = format!("{why} → {c}"); src = c.source(); }
        format!("téléchargement impossible : {why}. Un antivirus, un pare-feu ou un proxy bloque peut-être \
                 github.com : télécharge le fichier à la main depuis {url} et décompresse-le dans le dossier « piper » \
                 du programme")
    })?;
    if !resp.status().is_success() { return Err(format!("téléchargement refusé ({})", resp.status())); }
    let total = resp.content_length();
    if total.is_some_and(|t| t > max) { return Err("fichier anormalement gros, refusé".into()); }
    let tmp = dest.with_extension("part");
    let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let (mut done, mut buf, mut last) = (0u64, vec![0u8; 1 << 16], 0u64);
    loop {
        let n = match resp.read(&mut buf) {
            Ok(n) => n,
            Err(e) => { drop(f); let _ = std::fs::remove_file(&tmp); return Err(format!("téléchargement interrompu : {e}")); }
        };
        if n == 0 { break; }
        done += n as u64;
        if done > max { let _ = std::fs::remove_file(&tmp); return Err("fichier anormalement gros, refusé".into()); }
        f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        if done - last > 10 * 1024 * 1024 {
            last = done;
            progress(match total { Some(t) => format!("{} Mo / {} Mo", done >> 20, t >> 20), None => format!("{} Mo", done >> 20) });
        }
    }
    drop(f);
    std::fs::rename(&tmp, dest).map_err(|e| e.to_string())
}

/// Décompresse en refusant tout chemin absolu ou contenant « .. » (zip slip).
pub fn extract_zip(zip_path: &Path, dest: &Path) -> Result<usize, String> {
    let f = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| format!("archive invalide : {e}"))?;
    let mut n = 0;
    for i in 0..z.len() {
        let mut entry = z.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name() else {
            return Err(format!("archive refusée : chemin dangereux « {} »", entry.name().unwrap_or_default()));
        };
        if entry.is_symlink() {
            return Err(format!("archive refusée : lien symbolique « {} »", entry.name().unwrap_or_default()));
        }
        let out = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(p) = out.parent() { std::fs::create_dir_all(p).map_err(|e| e.to_string())?; }
        let mut w = std::fs::File::create(&out).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut w).map_err(|e| e.to_string())?;
        n += 1;
    }
    Ok(n)
}

/// Installe le moteur (si besoin) et les voix demandées. Bloquant : à lancer dans un fil séparé.
pub fn install(voices: &[String], progress: &dyn Fn(String)) -> Result<(), String> {
    std::fs::create_dir_all(voices_dir()).map_err(|e| e.to_string())?;
    if !engine_installed() && !cfg!(windows) {
        // Linux : archive .tar.gz officielle, décompressée par tar (dossier « piper/ » avec ses bibliothèques)
        progress("téléchargement du moteur Piper pour Linux (≈ 26 Mo)…".into());
        let tgz = crate::data::path(DIR).join("piper_linux_x86_64.tar.gz");
        download(ENGINE_URL_LINUX, &tgz, progress, MAX_DOWNLOAD)?;
        let st = Command::new("tar").arg("-xzf").arg(&tgz).arg("--no-same-owner").arg("-C").arg(crate::data::dir())
            .status().map_err(|e| format!("tar : {e}"))?;
        let _ = std::fs::remove_file(&tgz);
        if !st.success() || !engine_installed() { return Err("moteur Piper introuvable après décompression".into()); }
        progress("moteur Piper installé".into());
    }
    if !engine_installed() {
        progress("téléchargement du moteur Piper (≈ 22 Mo)…".into());
        let zip = crate::data::path(DIR).join("piper_windows_amd64.zip");
        download(ENGINE_URL, &zip, progress, MAX_DOWNLOAD)?;
        let n = extract_zip(&zip, Path::new("."))?; // l'archive contient déjà un dossier « piper/ »
        let _ = std::fs::remove_file(&zip);
        if !engine_installed() { return Err("moteur introuvable après décompression".into()); }
        progress(format!("moteur installé ({n} fichiers)"));
    }
    for id in voices {
        let Some((_, _, label)) = CATALOG.iter().find(|(c, _, _)| c == id) else {
            return Err(format!("voix inconnue : {id}"));
        };
        if model_path(id).is_some() { progress(format!("{id} déjà installée")); continue; }
        // fr_FR-upmc-medium -> fr/fr_FR/upmc/medium/
        let parts: Vec<&str> = id.splitn(3, '-').collect();
        let (loc, name, quality) = (parts[0], parts[1], parts[2]);
        let base = format!("{VOICES_URL}/{}/{loc}/{name}/{quality}/{id}", &loc[..2]);
        progress(format!("téléchargement de la voix {id} — {label}…"));
        download(&format!("{base}.onnx.json"), &voices_dir().join(format!("{id}.onnx.json")), progress, MAX_DOWNLOAD)?;
        download(&format!("{base}.onnx"), &voices_dir().join(format!("{id}.onnx")), progress, MAX_DOWNLOAD)?;
        progress(format!("voix {id} installée"));
    }
    Ok(())
}

// ------------------------------------------------------------------ synthèse
pub fn hide_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let _ = cmd;
}

/// Un processus Piper qui reste ouvert (une voix, une vitesse).
pub struct PiperProc {
    child: Child,
    stdin: ChildStdin,
    lines: mpsc::Receiver<String>,
}

impl PiperProc {
    pub fn start(id: &str, length_scale: f32, out_dir: &Path) -> Result<PiperProc, String> {
        let model = model_path(id).ok_or_else(|| format!("voix Piper {id} non installée"))?;
        let mut cmd = Command::new(exe_path());
        cmd.arg("--model").arg(&model).arg("--json-input").arg("--output_dir").arg(out_dir)
            .arg("--length_scale").arg(format!("{length_scale:.2}"))
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        hide_window(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| format!("Piper ne démarre pas : {e}"))?;
        let stdin = child.stdin.take().ok_or("Piper : entrée indisponible")?;
        let stdout = child.stdout.take().ok_or("Piper : sortie indisponible")?;
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for l in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(l).is_err() { break; }
            }
        });
        Ok(PiperProc { child, stdin, lines })
    }

    /// Synthétise une phrase ; renvoie le chemin du fichier WAV produit.
    pub fn synth(&mut self, text: &str, speaker: usize, out_file: &Path) -> Result<PathBuf, String> {
        let line = json!({ "text": text, "speaker_id": speaker, "output_file": out_file.to_string_lossy() });
        writeln!(self.stdin, "{line}").and_then(|_| self.stdin.flush()).map_err(|e| format!("Piper : {e}"))?;
        let got = self.lines.recv_timeout(Duration::from_secs(30)).map_err(|_| "Piper ne répond pas".to_string())?;
        let p = PathBuf::from(got.trim());
        Ok(if p.is_file() { p } else { out_file.to_path_buf() })
    }
}

impl Drop for PiperProc {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_hosts() {
        assert!(valid_id("fr_FR-upmc-medium"));
        assert!(!valid_id("../../windows/x"));
        assert!(!valid_id("a b"));
        let ok = |u: &str| host_allowed(&reqwest::Url::parse(u).unwrap());
        assert!(ok("https://huggingface.co/rhasspy/x"));
        assert!(ok("https://cas-bridge.xethub.hf.co/x"));
        assert!(ok("https://objects.githubusercontent.com/x"));
        assert!(!ok("http://huggingface.co/x"), "http refusé");
        assert!(!ok("https://evil.example.com/x"));
        assert!(!ok("https://huggingface.co.evil.com/x"));
    }

    #[test]
    fn zip_slip_refused() {
        let dir = std::env::temp_dir().join("atc_zip_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("bon.zip");
        let bad = dir.join("piege.zip");
        for (path, name) in [(&good, "piper/piper.exe"), (&bad, "../../evade.txt")] {
            let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
            w.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(b"contenu").unwrap();
            w.finish().unwrap();
        }
        let out = dir.join("sortie");
        assert_eq!(extract_zip(&good, &out).unwrap(), 1);
        assert!(out.join("piper/piper.exe").is_file());
        assert!(extract_zip(&bad, &out).is_err());
        assert!(!dir.join("evade.txt").exists() && !std::env::temp_dir().join("evade.txt").exists());
    }
}
