//! Voix : Windows (voix « OneCore » Paul, Julie… et voix classiques) et Piper.
//!
//! Toute la parole passe par un fil dédié : le programme ne se bloque plus
//! pendant qu'une phrase est prononcée, et les phrases ne se chevauchent pas.
//! Chaque phrase est d'abord écrite dans un fichier WAV, puis (pour l'ATC)
//! passée dans l'effet radio, puis jouée.
//!
//! Un seul processus PowerShell reste ouvert pour les voix Windows et la
//! lecture du son ; le texte lui est envoyé par son entrée standard (jamais sur
//! une ligne de commande), ce qui évite toute injection de commande.
use crate::audio;
use crate::piper::{self, PiperProc};
use base64::Engine as _;
use serde::Serialize;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

const PS_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [System.Text.Encoding]::UTF8
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Speech
$sapi = New-Object System.Speech.Synthesis.SpeechSynthesizer
$onecore = $null
try {
  Add-Type -AssemblyName System.Runtime.WindowsRuntime
  $null = [Windows.Media.SpeechSynthesis.SpeechSynthesizer, Windows.Media.SpeechSynthesis, ContentType = WindowsRuntime]
  $asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
  $onecore = New-Object Windows.Media.SpeechSynthesis.SpeechSynthesizer
} catch { $onecore = $null }
function Await($op, $type) { $t = $asTask.MakeGenericMethod($type).Invoke($null, @($op)); $null = $t.Wait(-1); $t.Result }
function Say($s) { [Console]::Out.WriteLine($s); [Console]::Out.Flush() }
Say 'READY'
while ($true) {
  $l = [Console]::In.ReadLine()
  if ($l -eq $null) { break }
  $p = $l.Split("`t")
  try {
    switch ($p[0]) {
      'LIST' {
        if ($onecore) { foreach ($v in [Windows.Media.SpeechSynthesis.SpeechSynthesizer]::AllVoices) { Say ("V`t" + $v.DisplayName + "`t" + $v.Language) } }
        foreach ($v in $sapi.GetInstalledVoices()) { Say ("V`t" + $v.VoiceInfo.Name + "`t" + $v.VoiceInfo.Culture.Name) }
        Say 'END'
      }
      'SYNTH' {
        # SYNTH <voix> <vitesse %> <hauteur %> <fichier> <texte>
        $name = $p[1]; $rate = [int]$p[2]; $pitch = [int]$p[3]; $file = $p[4]; $text = $p[5]
        $v1 = $null
        if ($onecore) { $v1 = [Windows.Media.SpeechSynthesis.SpeechSynthesizer]::AllVoices | Where-Object { $_.DisplayName -eq $name } | Select-Object -First 1 }
        if ($v1) {
          $onecore.Voice = $v1
          $esc = [System.Security.SecurityElement]::Escape($text)
          $ssml = "<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='" + $v1.Language + "'><prosody rate='" + ('{0:+0;-0;+0}' -f $rate) + "%' pitch='" + ('{0:+0;-0;+0}' -f $pitch) + "%'>" + $esc + "</prosody></speak>"
          try { $st = Await ($onecore.SynthesizeSsmlToStreamAsync($ssml)) ([Windows.Media.SpeechSynthesis.SpeechSynthesisStream]) }
          catch { $st = Await ($onecore.SynthesizeTextToStreamAsync($text)) ([Windows.Media.SpeechSynthesis.SpeechSynthesisStream]) }
          $in = [System.IO.WindowsRuntimeStreamExtensions]::AsStreamForRead($st)
          $fs = [System.IO.File]::Create($file); $in.CopyTo($fs); $fs.Close(); $in.Close()
        } else {
          $sapi.SelectVoice($name)
          $sapi.Rate = [Math]::Max(-10, [Math]::Min(10, [int]($rate / 10)))
          $sapi.SetOutputToWaveFile($file); $sapi.Speak($text); $sapi.SetOutputToNull()
        }
        Say 'OK'
      }
      'PLAY' { $sp = New-Object System.Media.SoundPlayer $p[1]; $sp.PlaySync(); $sp.Dispose(); Say 'OK' }
      default { Say 'ERR commande inconnue' }
    }
  } catch { Say ('ERR ' + ($_.Exception.Message -replace "[`r`n`t]", ' ')) }
}
"#;

/// Une voix précise : « windows:Microsoft Paul » ou « piper:fr_FR-upmc-medium#1 ».
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VoiceSpec {
    pub engine: String,
    pub name: String,
    pub speaker: usize,
    /// vitesse relative en % (0 = normale)
    pub rate: i32,
    /// hauteur relative en % (voix Windows uniquement)
    pub pitch: i32,
}

impl VoiceSpec {
    pub fn parse(s: &str) -> Option<VoiceSpec> {
        let (engine, rest) = s.split_once(':')?;
        let (name, speaker) = match rest.rsplit_once('#') {
            Some((n, sp)) => (n, sp.parse().ok()?),
            None => (rest, 0),
        };
        (matches!(engine, "windows" | "piper") && !name.is_empty())
            .then(|| VoiceSpec { engine: engine.into(), name: name.into(), speaker, rate: 0, pitch: 0 })
    }
    pub fn key(&self) -> String {
        if self.engine == "piper" { format!("piper:{}#{}", self.name, self.speaker) } else { format!("windows:{}", self.name) }
    }
}

/// Une voix disponible, pour les listes de la page Configuration.
#[derive(Clone, Debug, Serialize)]
pub struct VoiceOption {
    pub spec: String,
    pub label: String,
    pub lang: String,
}

pub struct Utterance {
    pub text: String,
    pub voice: VoiceSpec,
    pub radio: bool,
    /// volume relatif (1 = normal ; plus bas pour le contrôle pendant une check-list)
    pub gain: f32,
}

enum Msg {
    Say(Utterance),
    List(mpsc::Sender<Vec<(String, String)>>),
}

/// Le système de voix (fil de travail + file d'attente).
pub struct Voices {
    tx: mpsc::Sender<Msg>,
    pub busy: Arc<AtomicBool>,
}

struct Ps {
    child: Child,
    stdin: ChildStdin,
    lines: mpsc::Receiver<String>,
}

impl Ps {
    fn start() -> Option<Ps> {
        if !cfg!(windows) { return None; }
        let utf16: Vec<u8> = PS_SCRIPT.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let enc = base64::engine::general_purpose::STANDARD.encode(utf16);
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &enc])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        piper::hide_window(&mut cmd);
        let mut child = cmd.spawn().ok()?;
        let stdin = child.stdin.take()?;
        let stdout = child.stdout.take()?;
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for l in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(l).is_err() { break; }
            }
        });
        let ready = lines.recv_timeout(Duration::from_secs(20)).ok()?;
        ready.contains("READY").then_some(Ps { child, stdin, lines })
    }

    fn cmd(&mut self, fields: &[&str], timeout: u64) -> Result<Vec<String>, String> {
        let clean: Vec<String> = fields.iter().map(|f| f.replace(['\t', '\r', '\n'], " ")).collect();
        writeln!(self.stdin, "{}", clean.join("\t")).and_then(|_| self.stdin.flush()).map_err(|e| e.to_string())?;
        let mut out = vec![];
        let start = std::time::Instant::now();
        loop {
            // le pilote appuie sur l'alternat : on coupe la lecture en cours (le micro ne doit pas capter nos voix)
            if fields.first() == Some(&"PLAY") && STOP.swap(false, Ordering::SeqCst) {
                return Err(INTERRUPTED.into());
            }
            let l = match self.lines.recv_timeout(Duration::from_millis(150)) {
                Ok(l) => l,
                Err(mpsc::RecvTimeoutError::Timeout) if start.elapsed() < Duration::from_secs(timeout) => continue,
                Err(_) => return Err("PowerShell ne répond pas".to_string()),
            };
            if l == "OK" || l == "END" { return Ok(out); }
            if let Some(e) = l.strip_prefix("ERR ") { return Err(e.to_string()); }
            out.push(l);
        }
    }
}

/// Demande d'arrêt de la voix en cours (alternat pressé).
pub static STOP: AtomicBool = AtomicBool::new(false);
const INTERRUPTED: &str = "interrompu par l'alternat";

/// Coupe la phrase en train d'être lue (appelé quand le pilote appuie sur l'alternat).
pub fn stop_speaking() {
    STOP.store(true, Ordering::SeqCst);
}

impl Drop for Ps {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

fn worker(rx: mpsc::Receiver<Msg>, busy: Arc<AtomicBool>, log: fn(&str, &str)) {
    let tmp = std::env::temp_dir().join("atc-ia-voix");
    let _ = std::fs::create_dir_all(&tmp);
    let mut ps = Ps::start();
    if cfg!(windows) && ps.is_none() { log("Voix", "PowerShell indisponible : voix Windows et lecture du son désactivées"); }
    let mut pipers: HashMap<(String, i32), PiperProc> = HashMap::new();
    let mut counter = 0u64;
    // un modèle Piper qui a planté une fois n'est plus relancé de la session (voix Windows à la place)
    let mut broken: std::collections::HashSet<String> = Default::default();
    for msg in rx {
        match msg {
            Msg::List(reply) => {
                let v = ps.as_mut().and_then(|p| p.cmd(&["LIST"], 20).ok()).unwrap_or_default().into_iter()
                    .filter_map(|l| { let f: Vec<&str> = l.split('\t').collect(); (f.len() == 3 && f[0] == "V").then(|| (f[1].to_string(), f[2].to_string())) })
                    .collect();
                let _ = reply.send(v);
            }
            Msg::Say(u) => {
                busy.store(true, Ordering::SeqCst);
                counter += 1;
                let raw = tmp.join(format!("phrase{counter}.wav"));
                // 1. synthèse (chiffres et abréviations écrits en mots, façon radio)
                let text = crate::speech::for_voice(&u.text, crate::speech::is_french_voice(&u.voice.engine, &u.voice.name));
                let mut made: Result<PathBuf, String> = Err("aucun moteur".into());
                if u.voice.engine == "piper" && !broken.contains(&u.voice.name) {
                    let key = (u.voice.name.clone(), u.voice.rate);
                    if !pipers.contains_key(&key) {
                        let scale = 100.0 / (100.0 + u.voice.rate as f32).max(50.0);
                        match PiperProc::start(&u.voice.name, scale, &tmp) {
                            Ok(p) => { pipers.insert(key.clone(), p); }
                            Err(e) => {
                                broken.insert(u.voice.name.clone());
                                log("Voix", &format!("Piper {} : {e} — voix Windows pour le reste de la session", u.voice.name));
                            }
                        }
                    }
                    if let Some(p) = pipers.get_mut(&key) {
                        made = p.synth(&text, u.voice.speaker, &raw);
                        if let Err(e) = &made {
                            pipers.remove(&key);
                            broken.insert(u.voice.name.clone());
                            log("Voix", &format!("Piper {} a échoué ({e}) — voix Windows pour le reste de la session", u.voice.name));
                        }
                    }
                }
                if made.is_err() {
                    if let Some(p) = ps.as_mut() {
                        let name = if u.voice.engine == "windows" { u.voice.name.clone() } else { String::new() };
                        let name = if name.is_empty() { "Microsoft Hortense".to_string() } else { name };
                        made = p.cmd(&["SYNTH", &name, &u.voice.rate.to_string(), &u.voice.pitch.to_string(),
                                       &raw.to_string_lossy(), &text], 60).map(|_| raw.clone());
                        if made.as_ref().is_err_and(|e| e.contains("ne répond pas")) { drop(ps.take()); ps = Ps::start(); }
                    }
                }
                let path = match made {
                    Ok(p) => p,
                    Err(e) => { log("Voix", &format!("synthèse impossible : {e}")); busy.store(false, Ordering::SeqCst); continue; }
                };
                // 2. court silence au début (la carte son se réveille sans couper la première syllabe), effet radio
                let play_path = match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| audio::read_wav(&b)) {
                    Ok(w) => {
                        let w = if u.radio { audio::radio_effect(&w, 0.3) } else { w };
                        let mut w = audio::pad_start(&w, 0.3);
                        if (u.gain - 1.0).abs() > 0.01 { for x in w.samples.iter_mut() { *x *= u.gain.clamp(0.0, 1.0); } }
                        let fx = tmp.join(format!("lecture{counter}.wav"));
                        if std::fs::write(&fx, audio::write_wav(&w)).is_ok() { fx } else { path.clone() }
                    }
                    Err(_) => path.clone(),
                };
                // 3. lecture
                if let Some(p) = ps.as_mut() {
                    // délai selon la durée réelle du son (un long message dépasse facilement 2 minutes)
                    let secs = std::fs::read(&play_path).ok().and_then(|b| audio::read_wav(&b).ok())
                        .map(|w| w.samples.len() as u64 / w.rate.max(1) as u64).unwrap_or(60);
                    STOP.store(false, Ordering::SeqCst);
                    if let Err(e) = p.cmd(&["PLAY", &play_path.to_string_lossy()], secs + 15) {
                        if e != INTERRUPTED { log("Voix", &format!("lecture impossible : {e} — je relance le lecteur")); }
                        // lecteur désynchronisé ou bloqué : on le remplace
                        drop(ps.take());
                        ps = Ps::start();
                    }
                } else if !cfg!(windows) && std::env::var("ATC_AUDIO_DUMP").is_err() {
                    // Linux : lecteur du système (PipeWire, PulseAudio ou ALSA), coupé par l'alternat
                    let secs = std::fs::read(&play_path).ok().and_then(|b| audio::read_wav(&b).ok())
                        .map(|w| w.samples.len() as u64 / w.rate.max(1) as u64).unwrap_or(60);
                    STOP.store(false, Ordering::SeqCst);
                    if let Err(e) = play_system(&play_path, secs + 10) {
                        if e != INTERRUPTED { log("Voix", &format!("lecture impossible : {e}")); }
                    }
                } else if let Ok(dir) = std::env::var("ATC_AUDIO_DUMP") {
                    let _ = std::fs::copy(&play_path, Path::new(&dir).join(format!("{counter:03}.wav")));
                }
                let _ = std::fs::remove_file(&path);
                if play_path != path { let _ = std::fs::remove_file(&play_path); }
                busy.store(false, Ordering::SeqCst);
            }
        }
    }
}

/// Lecture d'un WAV par le lecteur du système (Linux : pw-play, paplay ou aplay). Coupée par l'alternat.
fn play_system(path: &Path, timeout: u64) -> Result<(), String> {
    let players: [(&str, &[&str]); 3] = [("pw-play", &[]), ("paplay", &[]), ("aplay", &["-q"])];
    let mut last = String::from("aucun lecteur audio (installe pipewire-bin, pulseaudio-utils ou alsa-utils)");
    for (exe, args) in players {
        let mut child = match Command::new(exe).args(args).arg(path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            Ok(c) => c,
            Err(e) => { last = format!("{exe} : {e}"); continue; }
        };
        let start = std::time::Instant::now();
        loop {
            if STOP.swap(false, Ordering::SeqCst) { let _ = child.kill(); let _ = child.wait(); return Err(INTERRUPTED.into()); }
            match child.try_wait() {
                Ok(Some(st)) if st.success() => return Ok(()),
                Ok(Some(st)) => { last = format!("{exe} : code {st}"); break; }
                Ok(None) if start.elapsed() < Duration::from_secs(timeout) => std::thread::sleep(Duration::from_millis(80)),
                _ => { let _ = child.kill(); let _ = child.wait(); return Err(format!("{exe} ne répond pas")); }
            }
        }
    }
    Err(last)
}

impl Voices {
    pub fn start(log: fn(&str, &str)) -> Voices {
        let (tx, rx) = mpsc::channel();
        let busy = Arc::new(AtomicBool::new(false));
        let b = busy.clone();
        std::thread::spawn(move || worker(rx, b, log));
        Voices { tx, busy }
    }

    /// Met une phrase dans la file (ne bloque pas).
    pub fn say(&self, u: Utterance) {
        let _ = self.tx.send(Msg::Say(u));
    }

    /// Voix Windows installées (nom, langue).
    pub fn windows_voices(&self) -> Vec<(String, String)> {
        let (tx, rx) = mpsc::channel();
        if self.tx.send(Msg::List(tx)).is_err() { return vec![]; }
        let mut v: Vec<(String, String)> = rx.recv_timeout(Duration::from_secs(25)).unwrap_or_default();
        // une voix peut apparaître deux fois (OneCore et classique) : on garde la première
        let mut seen = std::collections::HashSet::new();
        v.retain(|(n, _)| seen.insert(n.replace(" Desktop", "")));
        v
    }
}

// ------------------------------------------------------------------ choix des voix
/// Voix installées d'office sous Linux (pas de voix Windows) : Pierre et Jessica, puis 125 voix pour varier.
pub const LINUX_DEFAULT_VOICE: &str = "fr_FR-upmc-medium";
pub const LINUX_VOICES: [&str; 3] = ["fr_FR-upmc-medium", "fr_FR-mls-medium", "en_US-ryan-medium"];

pub const STATIONS: [&str; 7] = ["DEL", "GND", "TWR", "DEP", "APP", "CTR", "ATIS"];
const VARIATIONS: [(i32, i32); 7] = [(0, 0), (-4, -8), (5, 6), (-6, -4), (3, 10), (0, -12), (-8, 0)];

/// Toutes les voix disponibles, regroupées en options pour la page.
pub fn options(windows: &[(String, String)]) -> Vec<VoiceOption> {
    let mut out: Vec<VoiceOption> = windows.iter().map(|(n, l)| VoiceOption {
        spec: format!("windows:{n}"), label: format!("{n} (Windows)"), lang: l[..2.min(l.len())].to_lowercase() }).collect();
    for v in piper::installed_voices() {
        let many = v.speakers.len() > 8;
        for (i, s) in v.speakers.iter().enumerate().take(if many { 12 } else { usize::MAX }) {
            let label = if v.speakers.len() > 1 { format!("{} — {s} (Piper)", v.id) } else { format!("{} (Piper)", v.id) };
            out.push(VoiceOption { spec: format!("piper:{}#{i}", v.id), label, lang: v.lang.clone() });
        }
    }
    out
}

/// Voix d'un autre pilote : jamais celle du contrôleur qui vient de parler, et toujours la même pour un
/// indicatif donné. S'il n'existe qu'une voix, on change nettement sa hauteur et son débit.
pub fn traffic_voice(pool: &[VoiceSpec], atc: &VoiceSpec, callsign: &str) -> VoiceSpec {
    let h = callsign.bytes().fold(7u64, |a, b| a.wrapping_mul(31).wrapping_add(b as u64)) as usize;
    let others: Vec<&VoiceSpec> = pool.iter().filter(|v| v.name != atc.name || v.engine != atc.engine
        || (v.engine == "piper" && v.speaker != atc.speaker)).collect();
    match others.get(h % others.len().max(1)) {
        Some(v) => (*v).clone(),
        None => {
            let mut v = atc.clone();
            v.pitch = if atc.pitch >= 0 { -25 } else { 25 };
            v.rate = atc.rate + if h & 1 == 0 { 12 } else { -10 };
            v
        }
    }
}

/// Les voix utilisées pendant la session.
#[derive(Clone, Debug)]
pub struct VoicePlan {
    pub atc: HashMap<String, VoiceSpec>,
    pub instructor: VoiceSpec,
    /// copilote et hôtesse/steward (interphone, sans effet radio)
    pub copilot: VoiceSpec,
    pub cabin: VoiceSpec,
    /// pilotes des autres avions (trafic fictif)
    pub traffic: Vec<VoiceSpec>,
}

impl VoicePlan {
    pub fn build(cfg: &crate::config::VoiceCfg, lang: &str, opts: &[VoiceOption]) -> VoicePlan {
        let of_lang = |l: &str| opts.iter().filter(|o| o.lang == l).map(|o| o.spec.clone()).collect::<Vec<_>>();
        let pick = |wanted: &str, prefs: &[&str], l: &str, avoid: &[String]| -> VoiceSpec {
            // (sous Linux, une voix Windows reprise d'une ancienne configuration est ignorée)
            if let Some(s) = VoiceSpec::parse(wanted).filter(|s| cfg!(windows) || s.engine != "windows") { return s; }
            let pool = of_lang(l);
            // les voix Windows dans l'ordre conseillé ; Piper seulement s'il est choisi dans la configuration
            // (piper.exe plante sur certains PC : on ne le prend plus de lui-même)
            // Linux : pas de voix Windows, les voix Piper (voix d'IA, sur le PC) sont prises d'office
            let found = if !cfg!(windows) {
                pool.iter().find(|s| !avoid.contains(s)).or_else(|| pool.first()).cloned()
                    .unwrap_or_else(|| format!("piper:{}#1", LINUX_DEFAULT_VOICE))
            } else {
                prefs.iter().map(|p| format!("windows:{p}")).find(|s| pool.contains(s) && !avoid.contains(s))
                    .or_else(|| pool.iter().find(|s| !s.starts_with("piper:") && !avoid.contains(s)).cloned())
                    .unwrap_or_else(|| format!("windows:{}", prefs[0]))
            };
            VoiceSpec::parse(&found).unwrap()
        };
        let (atc_wanted, atc_prefs): (&str, &[&str]) = if lang == "en" {
            (&cfg.atc_en, &["Microsoft David", "Microsoft Mark", "Microsoft Zira"])
        } else {
            (&cfg.atc_fr, &["Microsoft Paul", "Microsoft Hortense", "Microsoft Julie"])
        };
        let base = pick(atc_wanted, atc_prefs, lang, &[]);
        // l'instructeur parle toujours français, avec une voix différente de l'ATC
        let instructor = pick(&cfg.instructor,
                              &["Microsoft Julie", "Microsoft Hortense", "Microsoft Paul"], "fr", &[base.key()]);
        let rate = cfg.rate.clamp(-10, 10) * 5;
        let mut atc = HashMap::new();
        // voix candidates pour les positions : celles de la langue, sauf celle de l'instructeur
        let piper_chosen = !cfg!(windows) || base.engine == "piper" || instructor.engine == "piper";
        let mut pool: Vec<String> = of_lang(lang).into_iter()
            .filter(|s| *s != instructor.key() && (piper_chosen || !s.starts_with("piper:"))).collect();
        if let Some(i) = pool.iter().position(|s| *s == base.key()) { pool.rotate_left(i); } else { pool.insert(0, base.key()); }
        // un modèle Piper à plusieurs voix (ex. 125 voix) donne une voix par position
        if base.engine == "piper" {
            if let Some(v) = piper::installed_voices().into_iter().find(|v| v.id == base.name && v.speakers.len() >= STATIONS.len()) {
                pool = (0..STATIONS.len()).map(|k| format!("piper:{}#{}", v.id, (base.speaker + k * 7) % v.speakers.len())).collect();
            }
        }
        for (k, st) in STATIONS.iter().enumerate() {
            let mut v = if cfg.per_station { VoiceSpec::parse(&pool[k % pool.len()]).unwrap_or(base.clone()) } else { base.clone() };
            if cfg.per_station && k >= pool.len() { (v.rate, v.pitch) = VARIATIONS[k]; }
            v.rate += rate;
            atc.insert(st.to_string(), v);
        }
        let mut instructor = instructor;
        instructor.rate += rate;
        // copilote : jamais la voix d'une position de contrôle (on doit l'entendre tout de suite)
        let atc_keys: Vec<String> = atc.values().map(|v| v.key()).collect();
        let mut avoid = atc_keys.clone();
        avoid.push(instructor.key());
        let mut copilot = pick("", &["Microsoft Paul", "Microsoft Hortense", "Microsoft Julie"], "fr", &avoid);
        copilot.rate += rate;
        if atc_keys.contains(&copilot.key()) {
            // plus de voix libre : même voix, mais nettement plus grave et plus posée
            copilot.pitch -= 25;
            copilot.rate -= 10;
        } else {
            copilot.pitch -= 5;
        }
        let mut cabin = pick("", &["Microsoft Hortense", "Microsoft Julie", "Microsoft Paul"], "fr", &[instructor.key(), copilot.key()]);
        cabin.rate += rate; cabin.pitch += 8;
        // autres pilotes : toutes les voix de la langue, avec des variations de débit et de hauteur
        let mut traffic: Vec<VoiceSpec> = of_lang(lang).iter()
            .filter(|k| piper_chosen || !k.starts_with("piper:")).filter_map(|k| VoiceSpec::parse(k)).collect();
        if traffic.is_empty() { traffic.push(base.clone()); }
        let n = traffic.len();
        for k in 0..VARIATIONS.len() {
            let mut v = traffic[k % n].clone();
            (v.rate, v.pitch) = VARIATIONS[(k + 2) % VARIATIONS.len()];
            v.rate += rate;
            traffic.push(v);
        }
        VoicePlan { atc, instructor, copilot, cabin, traffic }
    }

    pub fn for_station(&self, kind: &str) -> VoiceSpec {
        self.atc.get(kind).or_else(|| self.atc.get("CTR")).cloned().unwrap()
    }
}

#[cfg(test)]
mod copilot_voice_tests {
    use super::*;
    #[test]
    fn copilote_jamais_comme_le_controle() {
        let cfg = crate::config::VoiceCfg::default();
        let opt = |n: &str| VoiceOption { spec: format!("windows:{n}"), label: n.into(), lang: "fr".into() };
        // les trois voix Windows françaises : toutes prises par le contrôle et l'instructeur
        let opts = vec![opt("Microsoft Paul"), opt("Microsoft Hortense"), opt("Microsoft Julie")];
        let plan = VoicePlan::build(&cfg, "fr", &opts);
        for v in plan.atc.values() {
            assert!(v.key() != plan.copilot.key() || (plan.copilot.pitch - v.pitch).abs() >= 20,
                    "copilote {:?} = contrôle {:?}", plan.copilot, v);
        }
    }
}

#[cfg(test)]
mod traffic_voice_tests {
    use super::*;
    fn w(n: &str) -> VoiceSpec { VoiceSpec { engine: "windows".into(), name: n.into(), speaker: 0, rate: 0, pitch: 0 } }
    #[test]
    fn jamais_la_voix_du_controleur() {
        let pool = vec![w("Microsoft Paul"), w("Microsoft Hortense"), w("Microsoft Julie"), w("Microsoft Paul")];
        for cs in ["Delta 765", "Air France 12", "Alaska 420", "Jetblue 716"] {
            let v = traffic_voice(&pool, &w("Microsoft Paul"), cs);
            assert_ne!(v.name, "Microsoft Paul");
            assert_eq!(v, traffic_voice(&pool, &w("Microsoft Paul"), cs)); // toujours la même
        }
        let v = traffic_voice(&[w("Microsoft Paul")], &w("Microsoft Paul"), "Delta 1");
        assert!(v.pitch.abs() >= 25);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::VoiceCfg;

    #[test]
    #[cfg(not(windows))]
    fn plan_linux_piper() {
        // sous Linux : que des voix Piper, une voix différente pour l'instructeur et le copilote
        let opts: Vec<VoiceOption> = (0..6).map(|i| VoiceOption { spec: format!("piper:fr_FR-mls-medium#{i}"), label: String::new(), lang: "fr".into() }).collect();
        let p = VoicePlan::build(&VoiceCfg::default(), "fr", &opts);
        assert_eq!(p.for_station("DEL").engine, "piper");
        assert_ne!(p.instructor.key(), p.for_station("DEL").key());
        assert_eq!(p.copilot.engine, "piper");
        let none = VoicePlan::build(&VoiceCfg::default(), "fr", &[]);
        assert_eq!(none.for_station("TWR").engine, "piper", "sans voix installée : la voix Piper par défaut");
    }

    fn win() -> Vec<VoiceOption> {
        options(&[("Microsoft Hortense".into(), "fr-FR".into()), ("Microsoft Julie".into(), "fr-FR".into()),
                  ("Microsoft Paul".into(), "fr-FR".into()), ("Microsoft David".into(), "en-US".into()),
                  ("Microsoft Mark".into(), "en-US".into())])
    }

    #[test]
    #[cfg(windows)]
    fn plan_windows_fr() {
        let p = VoicePlan::build(&VoiceCfg::default(), "fr", &win());
        assert_eq!(p.for_station("DEL").name, "Microsoft Paul", "ATC français : Paul");
        assert_eq!(p.instructor.name, "Microsoft Julie", "instructeur : Julie");
        let gnd = p.for_station("GND");
        assert_ne!(gnd, p.for_station("DEL"), "le Sol ne doit pas parler comme la Prévol");
        assert_ne!(p.for_station("TWR"), gnd);
        // l'instructeur n'est jamais une voix de contrôleur
        assert!(STATIONS.iter().all(|s| p.for_station(s).name != "Microsoft Julie" || p.for_station(s).pitch != 0));
    }

    #[test]
    fn plan_en_and_choice() {
        let p = VoicePlan::build(&VoiceCfg::default(), "en", &win());
        assert_eq!(p.for_station("TWR").engine, "windows");
        assert!(p.for_station("DEL").name.starts_with("Microsoft D") || p.for_station("DEL").name.starts_with("Microsoft M"));
        let cfg = VoiceCfg { per_station: false, atc_fr: "windows:Microsoft Hortense".into(), ..VoiceCfg::default() };
        let p = VoicePlan::build(&cfg, "fr", &win());
        assert!(STATIONS.iter().all(|s| p.for_station(s).name == "Microsoft Hortense"));
        assert_eq!(VoiceSpec::parse("piper:fr_FR-upmc-medium#1").unwrap().speaker, 1);
        assert!(VoiceSpec::parse("autre:x").is_none());
    }
}
