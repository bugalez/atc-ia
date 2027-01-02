//! Voix : Windows (voix « OneCore » Paul, Julie… et voix classiques), Piper et VoiceStudio (voix clonées).
//! VoiceStudio passe en premier pour le contrôle, le copilote et le trafic ; en cas d'absence, d'erreur ou de
//! délai dépassé, la phrase est dite par la voix Piper de secours (jamais de silence).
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
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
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
    /// langue de la phrase pour VoiceStudio : « fr » ou « en » (vide pour les autres moteurs)
    pub lang: String,
    /// voix de secours si celle-ci échoue (VoiceStudio absent → Piper)
    #[serde(skip_serializing)]
    pub fallback: Option<Box<VoiceSpec>>,
}

impl VoiceSpec {
    pub fn parse(s: &str) -> Option<VoiceSpec> {
        let (engine, rest) = s.split_once(':')?;
        let (name, speaker) = match rest.rsplit_once('#') {
            Some((n, sp)) => (n, sp.parse().ok()?),
            None => (rest, 0),
        };
        (matches!(engine, "windows" | "piper" | "voicestudio") && !name.is_empty())
            .then(|| VoiceSpec { engine: engine.into(), name: name.into(), speaker, rate: 0, pitch: 0, lang: String::new(), fallback: None })
    }
    pub fn key(&self) -> String {
        match self.engine.as_str() {
            "piper" => format!("piper:{}#{}", self.name, self.speaker),
            "voicestudio" => format!("voicestudio:{}", self.name),
            _ => format!("windows:{}", self.name),
        }
    }

    /// Voix VoiceStudio (profil `name`, langue `lang`), avec `fallback` si VoiceStudio échoue.
    pub fn studio(name: &str, lang: &str, fallback: VoiceSpec) -> VoiceSpec {
        VoiceSpec { engine: "voicestudio".into(), name: name.into(), speaker: 0, rate: 0, pitch: 0,
                    lang: lang.into(), fallback: Some(Box::new(fallback)) }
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

/// Niveau du souffle de l'effet radio (configuration voice.radio_noise), en millièmes.
static RADIO_NOISE: AtomicU32 = AtomicU32::new(40);
pub fn set_radio_noise(n: f32) { RADIO_NOISE.store((n.clamp(0.0, 0.5) * 1000.0) as u32, Ordering::Relaxed); }
fn radio_noise() -> f32 { RADIO_NOISE.load(Ordering::Relaxed) as f32 / 1000.0 }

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
                let mut made: Result<PathBuf, String> = Err("aucun moteur".into());
                // 0. VoiceStudio ; en cas d'échec, la voix de secours (Piper) dit la phrase
                let mut voice_used = u.voice.clone();
                if voice_used.engine == "voicestudio" {
                    let text = crate::speech::for_voice(&u.text, voice_used.lang != "en");
                    let res = if crate::voicestudio::available() {
                        crate::voicestudio::synth(&voice_used.name, &text, &voice_used.lang, &raw).map(|_| raw.clone())
                    } else { Err("en pause après un échec".into()) };
                    match res {
                        Ok(p) => made = Ok(p),
                        Err(e) => {
                            if e != "en pause après un échec" {
                                log("Voix", &format!("VoiceStudio ({}) : {e} → Piper (nouvel essai dans une minute)", voice_used.name));
                            }
                            voice_used = voice_used.fallback.as_deref().cloned()
                                .unwrap_or_else(|| VoiceSpec::parse(&format!("piper:{}#1", LINUX_DEFAULT_VOICE)).unwrap());
                        }
                    }
                }
                let u = Utterance { voice: voice_used, ..u };
                // 1. synthèse (chiffres et abréviations écrits en mots, façon radio)
                let text = crate::speech::for_voice(&u.text, crate::speech::is_french_voice(&u.voice.engine, &u.voice.name));
                if made.is_err() && u.voice.engine == "piper" && !broken.contains(&u.voice.name) {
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
                if made.is_err() && u.voice.engine != "voicestudio" {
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
                        // l'effet radio commence par 250 ms de silence ; sans lui, 300 ms
                        let mut w = if u.radio { audio::radio_effect(&w, radio_noise()) } else { audio::pad_start(&w, 0.3) };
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
    let h = stable_hash(callsign);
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
    /// second PNC (fond de cabine)
    pub cabin2: VoiceSpec,
    /// pilotes des autres avions (trafic fictif)
    pub traffic: Vec<VoiceSpec>,
    /// VoiceStudio : voix des pilotes du trafic selon la compagnie (préfixe OACI), et la réserve
    pub studio_pilots: Option<StudioPilots>,
}

#[derive(Clone, Debug)]
pub struct StudioPilots {
    pub by_airline: std::collections::BTreeMap<String, Vec<String>>,
    pub reserve: Vec<String>,
    pub lang: String,
}

/// Hachage stable d'un indicatif : un même avion garde toujours la même voix.
fn stable_hash(s: &str) -> usize {
    s.bytes().fold(7u64, |a, b| a.wrapping_mul(31).wrapping_add(b as u64)) as usize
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
        // second PNC (Piper) : même voix, un peu plus grave, pour qu'on les distingue
        let mut cabin2 = cabin.clone();
        cabin2.pitch -= 12;
        VoicePlan { atc, instructor, copilot, cabin, cabin2, traffic, studio_pilots: None }
    }

    /// Remplace par les voix VoiceStudio (déjà connecté) celles du contrôle, du copilote et du trafic ;
    /// chaque voix garde sa voix Piper en secours. `us` : aéroport aux États-Unis (K…, P…).
    /// Renvoie les profils demandés mais absents de VoiceStudio (ces rôles restent en Piper).
    pub fn apply_voicestudio(&mut self, cfg: &crate::config::VoiceStudioCfg, lang: &str, us: bool, has: &dyn Fn(&str) -> bool) -> Vec<String> {
        let lang = if lang == "en" { "en" } else { "fr" };
        let mut missing = vec![];
        let use_profile = |name: &str, lang: &str, old: &VoiceSpec, missing: &mut Vec<String>| -> VoiceSpec {
            let name = name.trim();
            if name.is_empty() { return old.clone(); }
            if !has(name) { if !missing.iter().any(|m| m == name) { missing.push(name.to_string()); } return old.clone(); }
            VoiceSpec::studio(name, lang, old.clone())
        };
        for (k, st) in STATIONS.iter().enumerate() {
            let key = ["prevol", "sol", "tour", "depart", "approche", "controle", "atis"][k];
            let name = if lang == "en" && us && !cfg.us_controller.trim().is_empty() { cfg.us_controller.clone() }
                       else { cfg.controllers.get(key).cloned().unwrap_or_default() };
            let old = self.atc[*st].clone();
            let v = use_profile(&name, lang, &old, &mut missing);
            self.atc.insert(st.to_string(), v);
        }
        let old = self.copilot.clone();
        self.copilot = use_profile(&cfg.copilot, "fr", &old, &mut missing);
        let old = self.cabin.clone();
        self.cabin = use_profile(&cfg.cabin, "fr", &old, &mut missing);
        let old = self.cabin2.clone();
        self.cabin2 = use_profile(&cfg.cabin2, "fr", &old, &mut missing);
        // instructeur : voix VoiceStudio si elle est donnée (voix Piper inaudible chez certains, 01/01)
        let old = self.instructor.clone();
        self.instructor = use_profile(&cfg.instructor, "fr", &old, &mut missing);
        let all: Vec<String> = cfg.pilots_by_airline.values().flatten().chain(cfg.pilots_reserve.iter()).cloned().collect();
        for n in all { if !has(n.trim()) && !n.trim().is_empty() && !missing.contains(&n) { missing.push(n); } }
        let keep = |l: &Vec<String>| l.iter().map(|s| s.trim().to_string()).filter(|s| has(s)).collect::<Vec<_>>();
        let by_airline = cfg.pilots_by_airline.iter().map(|(k, v)| (k.trim().to_uppercase(), keep(v)))
            .filter(|(_, v)| !v.is_empty()).collect();
        self.studio_pilots = Some(StudioPilots { by_airline, reserve: keep(&cfg.pilots_reserve), lang: lang.into() });
        missing
    }

    /// Voix du pilote d'un autre avion : VoiceStudio selon sa compagnie (sinon la réserve), toujours la même
    /// pour un indicatif ; voix Piper habituelle en secours.
    pub fn pilot_voice(&self, atc: &VoiceSpec, callsign: &str) -> VoiceSpec {
        let piper_atc = atc.fallback.as_deref().unwrap_or(atc);
        let old = traffic_voice(&self.traffic, piper_atc, callsign);
        let Some(sp) = &self.studio_pilots else { return old };
        let list = crate::crew::airline_icao(callsign).and_then(|c| sp.by_airline.get(c)).filter(|l| !l.is_empty())
            .unwrap_or(&sp.reserve);
        match list.get(stable_hash(callsign) % list.len().max(1)) {
            Some(name) => VoiceSpec::studio(name, &sp.lang, old),
            None => old,
        }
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
    fn w(n: &str) -> VoiceSpec { VoiceSpec { engine: "windows".into(), name: n.into(), speaker: 0, rate: 0, pitch: 0, lang: String::new(), fallback: None } }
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

#[cfg(test)]
mod voicestudio_tests {
    use super::*;
    use crate::voicestudio::tests::{fake_studio, SERIAL};
    use std::sync::Mutex;

    fn piper_opts() -> Vec<VoiceOption> {
        (0..8).map(|i| VoiceOption { spec: format!("piper:fr_FR-mls-medium#{i}"), label: String::new(), lang: "fr".into() }).collect()
    }

    #[test]
    fn plan_voicestudio() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let (url, _) = fake_studio(0);
        let cfg = crate::config::VoiceCfg { voicestudio: crate::config::VoiceStudioCfg { url, ..Default::default() }, ..Default::default() };
        crate::voicestudio::connect(&cfg.voicestudio).unwrap();
        let mut plan = VoicePlan::build(&cfg, "fr", &piper_opts());
        let piper_twr = plan.for_station("TWR");
        let missing = plan.apply_voicestudio(&cfg.voicestudio, "fr", true, &crate::voicestudio::has);
        // la Tour parle avec ATC_FR_Tour_f, en français, avec sa voix Piper en secours
        let twr = plan.for_station("TWR");
        assert_eq!((twr.engine.as_str(), twr.name.as_str(), twr.lang.as_str()), ("voicestudio", "ATC_FR_Tour_f", "fr"));
        assert_eq!(twr.fallback.as_deref(), Some(&piper_twr));
        assert_eq!(plan.for_station("DEL").name, "ATC_FR_Sol");
        assert_eq!(plan.copilot.name, "Copilote_FR_f");
        // Hina avec PNC_FR_f ; le second PNC absent du faux VoiceStudio : Piper, signalé
        assert_eq!((plan.cabin.engine.as_str(), plan.cabin.name.as_str()), ("voicestudio", "PNC_FR_f"));
        assert_eq!(plan.cabin2.engine, "piper");
        assert!(missing.contains(&"PNC_FR2_f".to_string()));
        // profils absents de VoiceStudio : ces positions restent en Piper, et c'est signalé
        assert_eq!(plan.for_station("APP").engine, "piper");
        assert!(missing.contains(&"ATC_FR_Approche".to_string()) && missing.contains(&"Pilote_FR_1".to_string()));
        // un avion BAW reçoit une voix britannique, toujours la même
        let v = plan.pilot_voice(&twr, "Speedbird 412");
        assert!(v.name.starts_with("Pilote_UK"), "{}", v.name);
        for _ in 0..5 { assert_eq!(plan.pilot_voice(&twr, "Speedbird 412").name, v.name); }
        assert_eq!(plan.pilot_voice(&twr, "BAW412").name, plan.pilot_voice(&twr, "BAW412").name);
        assert!(plan.pilot_voice(&twr, "Delta 77").name.starts_with("Pilote_US"));
        // compagnie inconnue : la réserve, par hachage stable
        let r = plan.pilot_voice(&twr, "Zorglub 5");
        assert!(cfg.voicestudio.pilots_reserve.contains(&r.name) && r.engine == "voicestudio");
        assert_eq!(plan.pilot_voice(&twr, "Zorglub 5").name, r.name);
        assert_eq!(plan.pilot_voice(&twr, "Zorglub 5").fallback.unwrap().engine, "piper");
        // aux États-Unis, contrôle en anglais : le contrôleur américain s'il existe (ici absent → Piper)
        let mut en = VoicePlan::build(&cfg, "en", &piper_opts());
        let miss = en.apply_voicestudio(&cfg.voicestudio, "en", true, &crate::voicestudio::has);
        assert!(miss.contains(&"ATC_US_Approche".to_string()) && en.for_station("TWR").engine != "voicestudio");
    }

    static LOGS: Mutex<Vec<String>> = Mutex::new(vec![]);
    fn log(w: &str, m: &str) { LOGS.lock().unwrap().push(format!("{w}: {m}")); }

    /// Bout en bout : file d'attente, VoiceStudio, effet radio, puis VoiceStudio fermé → Piper, sans planter.
    #[test]
    fn chaine_complete() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dump = std::env::temp_dir().join(format!("atcia-dump-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dump);
        std::fs::create_dir_all(&dump).unwrap();
        std::env::set_var("ATC_AUDIO_DUMP", &dump);
        let (url, seen) = fake_studio(300);
        crate::voicestudio::connect(&crate::config::VoiceStudioCfg { url, ..Default::default() }).unwrap();
        let v = Voices::start(log);
        let piper = VoiceSpec::parse("piper:fr_FR-inexistante#0").unwrap();
        let tour = VoiceSpec::studio("ATC_FR_Tour_f", "fr", piper.clone());
        // deux messages envoyés en même temps : joués l'un après l'autre
        v.say(Utterance { text: "Tahiti 7, piste 06R, autorisé décollage, vent 250 degrés 8 nœuds".into(), voice: tour.clone(), radio: true, gain: 1.0 });
        v.say(Utterance { text: "Autorisé décollage piste 06R, Tahiti 7".into(), voice: VoiceSpec::studio("Pilote_UK_1", "en", piper.clone()), radio: true, gain: 1.0 });
        let t = std::time::Instant::now();
        while std::fs::read_dir(&dump).unwrap().count() < 2 && t.elapsed() < Duration::from_secs(10) { std::thread::sleep(Duration::from_millis(50)); }
        let mut files: Vec<_> = std::fs::read_dir(&dump).unwrap().flatten().map(|e| e.path()).collect();
        files.sort();
        assert_eq!(files.len(), 2, "deux sons joués");
        let w = crate::audio::read_wav(&std::fs::read(&files[0]).unwrap()).unwrap();
        assert_eq!(w.rate, 24000);
        assert_eq!(w.samples.len(), 2400 + 6000 + 10800, "son de VoiceStudio + silences de l'effet radio");
        {
            let s = seen.lock().unwrap();
            assert_eq!(s.len(), 2);
            assert_eq!(s[0]["language"], "French");
            assert!(s[0]["input"].as_str().unwrap().contains("zéro six droite"), "chiffres en mots : {}", s[0]["input"]);
            assert_eq!(s[1]["language"], "English");
        }
        // VoiceStudio fermé : la voix de secours prend le relais, le journal l'indique, rien ne plante
        crate::voicestudio::connect(&crate::config::VoiceStudioCfg { url: "http://127.0.0.1:9".into(), ..Default::default() }).ok();
        v.say(Utterance { text: "Tahiti 7, contactez le Sol 121.650".into(), voice: tour, radio: true, gain: 1.0 });
        let t = std::time::Instant::now();
        while !LOGS.lock().unwrap().iter().any(|l| l.contains("synthèse impossible")) && t.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let logs = LOGS.lock().unwrap().join("\n");
        assert!(logs.contains("synthèse impossible") && logs.contains("fr_FR-inexistante"), "secours Piper tenté :\n{logs}");
        std::env::remove_var("ATC_AUDIO_DUMP");
        let _ = std::fs::remove_dir_all(&dump);
    }
}
