//! Micro : alternat (clavier, joystick, bouton de la page), enregistrement et
//! transcription par Whisper. Le texte reconnu est envoyé dans la même file que
//! le clavier, comme si le pilote l'avait tapé.
use crate::audio::{write_wav, Wav};
use crate::whisper;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// État affiché sur la page : 0 repos, 1 j'écoute, 2 transcription.
pub static STATE: AtomicU8 = AtomicU8::new(0);
/// Bouton « Maintenir pour parler » de la page.
pub static PAGE_PTT: AtomicBool = AtomicBool::new(false);
/// Bouton « Parler à l'instructeur » de la page.
pub static PAGE_PTT_INSTR: AtomicBool = AtomicBool::new(false);
/// Bouton « Interphone (copilote) » de la page.
pub static PAGE_PTT_COPILOT: AtomicBool = AtomicBool::new(false);
/// Bouton « Cabine » de la page : on parle directement aux PNC (3.6.8).
pub static PAGE_PTT_CABIN: AtomicBool = AtomicBool::new(false);
/// À qui on parle pendant l'écoute : 0 radio, 1 instructeur (halo vert ou violet).
pub static TARGET: AtomicU8 = AtomicU8::new(0);
/// Coupures du son pendant l'enregistrement (PC trop chargé).
static OVERRUNS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Volume de la voix pendant l'enregistrement (0 à 100), pour le halo du bouton Émettre.
pub static LEVEL: AtomicU8 = AtomicU8::new(0);
/// Repère placé devant le texte dicté (le reste du programme sait qu'il vient du micro).
pub const MARK: char = '\u{1}';
/// Repère du texte dicté avec l'alternat de l'instructeur.
pub const MARK_INSTR: char = '\u{2}';
/// Repère du texte dicté à l'interphone, pour le copilote.
pub const MARK_COPILOT: char = '\u{3}';
/// Repère du texte dicté avec le bouton Cabine, pour les PNC.
pub const MARK_CABIN: char = '\u{4}';
/// Vocabulaire attendu (indicatif, stations, balises…), mis à jour à chaque session.
pub static PROMPT: Mutex<String> = Mutex::new(String::new());

/// Réglages du micro pour la session en cours.
#[derive(Clone, Debug, Default)]
pub struct MicRuntime {
    pub ptt: PttCfg,
    /// alternat de l'instructeur (interphone)
    pub ptt_instr: PttCfg,
    pub enabled: bool,
    /// « deepseek » (en ligne) ou « local » (Whisper sur le PC)
    pub engine: String,
    pub model: String,
    pub lang: String,
    /// adresse et clé de l'API DeepSeek (moteur en ligne)
    pub cloud_url: String,
    pub cloud_key: String,
}

#[derive(Clone, Debug, Default)]
pub struct PttCfg {
    pub key: u32,                 // code de touche Windows (0 = aucune)
    pub joystick: Option<(u32, u32)>, // (n° de joystick, n° de bouton)
}

// ------------------------------------------------------------------ touches et joystick (Windows)
#[cfg(windows)]
mod win {
    #[repr(C)]
    #[allow(non_snake_case)]
    pub struct JOYINFOEX {
        pub dwSize: u32, pub dwFlags: u32, pub dwXpos: u32, pub dwYpos: u32, pub dwZpos: u32,
        pub dwRpos: u32, pub dwUpos: u32, pub dwVpos: u32, pub dwButtons: u32, pub dwButtonNumber: u32,
        pub dwPOV: u32, pub dwReserved1: u32, pub dwReserved2: u32,
    }
    #[link(name = "winmm")]
    extern "system" {
        pub fn joyGetPosEx(id: u32, info: *mut JOYINFOEX) -> u32;
    }
    #[link(name = "user32")]
    extern "system" {
        pub fn GetAsyncKeyState(vkey: i32) -> i16;
    }
}

// ------------------------------------------------------------------ touches et joystick (Linux)
// Clavier : /dev/input/event* (il faut être dans le groupe « input » : sudo usermod -aG input $USER, puis se
// reconnecter). Joystick : /dev/input/js0…js15, lisible par l'utilisateur. Marche aussi quand X-Plane a le focus.
#[cfg(target_os = "linux")]
mod lin {
    use std::collections::HashSet;
    use std::io::Read;
    use std::sync::{Mutex, OnceLock};
    use std::time::Duration;

    static KEYS: Mutex<Option<HashSet<u16>>> = Mutex::new(None);
    static JOY: Mutex<[Option<u32>; 16]> = Mutex::new([None; 16]);
    static STARTED: OnceLock<String> = OnceLock::new();

    /// Lance la lecture du clavier et des joysticks ; renvoie l'état (pour le journal).
    pub fn start() -> &'static str {
        STARTED.get_or_init(|| {
            let mut kb = 0;
            let mut denied = false;
            if let Ok(rd) = std::fs::read_dir("/dev/input") {
                for e in rd.flatten() {
                    let p = e.path();
                    if !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("event")) { continue; }
                    match std::fs::File::open(&p) {
                        Ok(f) => { kb += 1; std::thread::spawn(move || read_keys(f)); }
                        Err(_) => denied = true,
                    }
                }
            }
            *KEYS.lock().unwrap() = Some(HashSet::new());
            for i in 0..16u32 { std::thread::spawn(move || read_joy(i)); }
            if kb == 0 && denied {
                "clavier : accès refusé à /dev/input (sudo usermod -aG input $USER, puis reconnecte-toi) ; boutons de la page et joystick utilisables".into()
            } else { format!("clavier : {kb} périphérique(s) lus") }
        })
    }

    fn read_keys(mut f: std::fs::File) {
        // struct input_event (64 bits) : timeval (16 octets), type u16, code u16, value i32
        let mut b = [0u8; 24];
        while f.read_exact(&mut b).is_ok() {
            let ty = u16::from_ne_bytes([b[16], b[17]]);
            let code = u16::from_ne_bytes([b[18], b[19]]);
            let val = i32::from_ne_bytes([b[20], b[21], b[22], b[23]]);
            if ty != 1 { continue; }
            if let Some(k) = KEYS.lock().unwrap().as_mut() { if val == 0 { k.remove(&code); } else { k.insert(code); } }
        }
    }

    fn read_joy(i: u32) {
        loop {
            if let Ok(mut f) = std::fs::File::open(format!("/dev/input/js{i}")) {
                JOY.lock().unwrap()[i as usize] = Some(0);
                // struct js_event : time u32, value i16, type u8, number u8 (type 0x01 = bouton, 0x80 = état initial)
                let mut b = [0u8; 8];
                while f.read_exact(&mut b).is_ok() {
                    let val = i16::from_ne_bytes([b[4], b[5]]);
                    let (ty, num) = (b[6] & 0x7f, b[7]);
                    if ty == 1 && num < 32 {
                        let mut j = JOY.lock().unwrap();
                        let m = j[i as usize].unwrap_or(0);
                        j[i as usize] = Some(if val != 0 { m | (1 << num) } else { m & !(1 << num) });
                    }
                }
                JOY.lock().unwrap()[i as usize] = None; // débranché
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    }

    /// Code de touche Windows (celui de la configuration) → code Linux.
    pub fn evdev_code(vk: u32) -> Option<u16> {
        const LETTERS: [u16; 26] = [30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45, 21, 44];
        Some(match vk {
            0x41..=0x5A => LETTERS[(vk - 0x41) as usize],
            0x31..=0x39 => (vk - 0x31 + 2) as u16, 0x30 => 11,
            0x70..=0x79 => (vk - 0x70 + 59) as u16, 0x7A => 87, 0x7B => 88,
            0x60 => 82, 0x61 => 79, 0x62 => 80, 0x63 => 81, 0x64 => 75, 0x65 => 76, 0x66 => 77, 0x67 => 71, 0x68 => 72, 0x69 => 73,
            0x20 => 57, 0x09 => 15, 0x14 => 58, 0x0D => 28, 0x08 => 14, 0x1B => 1,
            0x10 | 0xA0 => 42, 0xA1 => 54, 0x11 | 0xA2 => 29, 0xA3 => 97, 0x12 | 0xA4 => 56, 0xA5 => 100,
            0x2D => 110, 0x2E => 111, 0x24 => 102, 0x23 => 107, 0x21 => 104, 0x22 => 109,
            0x25 => 105, 0x26 => 103, 0x27 => 106, 0x28 => 108, 0xC0 => 41, 0xDE => 40,
            _ => return None,
        })
    }

    pub fn key_down(vk: u32) -> bool {
        start();
        let Some(code) = evdev_code(vk) else { return false };
        let k = KEYS.lock().unwrap();
        // Ctrl / Maj / Alt : gauche ou droite
        let alt = match vk { 0x10 => Some(54), 0x11 => Some(97), 0x12 => Some(100), _ => None };
        k.as_ref().is_some_and(|k| k.contains(&code) || alt.is_some_and(|a| k.contains(&a)))
    }

    pub fn joy(id: u32) -> Option<u32> {
        start();
        JOY.lock().unwrap().get(id as usize).copied().flatten()
    }

}

/// État de la lecture du clavier et des joysticks sous Linux (à écrire dans le journal au démarrage).
pub fn input_status() -> Option<String> {
    #[cfg(target_os = "linux")]
    { Some(lin::start().to_string()) }
    #[cfg(not(target_os = "linux"))]
    { None }
}

/// La touche est-elle enfoncée ? (fonctionne même quand X-Plane est au premier plan)
pub fn key_down(vk: u32) -> bool {
    #[cfg(windows)]
    {
        if vk == 0 { return false; }
        // SAFETY : appel Windows sans pointeur
        unsafe { (win::GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
    }
    #[cfg(target_os = "linux")]
    { lin::key_down(vk) }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = vk;
        false
    }
}

/// Boutons enfoncés d'un joystick (masque de 32 bits), `None` s'il n'est pas branché.
pub fn joy_buttons(id: u32) -> Option<u32> {
    #[cfg(windows)]
    {
        let mut info = win::JOYINFOEX {
            dwSize: std::mem::size_of::<win::JOYINFOEX>() as u32, dwFlags: 0xFF, dwXpos: 0, dwYpos: 0, dwZpos: 0,
            dwRpos: 0, dwUpos: 0, dwVpos: 0, dwButtons: 0, dwButtonNumber: 0, dwPOV: 0, dwReserved1: 0, dwReserved2: 0,
        };
        // SAFETY : la structure est allouée ici, à la taille attendue par Windows
        let r = unsafe { win::joyGetPosEx(id, &mut info) };
        (r == 0).then_some(info.dwButtons)
    }
    #[cfg(target_os = "linux")]
    { lin::joy(id) }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = id;
        None
    }
}

/// Attend qu'un bouton de joystick soit enfoncé (pour le choisir comme alternat).
pub fn learn_joystick(timeout: Duration) -> Option<(u32, u32)> {
    let base: Vec<Option<u32>> = (0..16).map(joy_buttons).collect();
    let t0 = Instant::now();
    while t0.elapsed() < timeout {
        for id in 0..16u32 {
            if let (Some(now), Some(before)) = (joy_buttons(id), base[id as usize]) {
                let new = now & !before;
                if new != 0 { return Some((id, new.trailing_zeros())); }
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

fn ptt_pressed(cfg: &PttCfg, page: &AtomicBool) -> bool {
    page.load(Ordering::SeqCst)
        || (cfg.key != 0 && key_down(cfg.key))
        || cfg.joystick.is_some_and(|(j, b)| joy_buttons(j).is_some_and(|m| m & (1 << b.min(31)) != 0))
}

// ------------------------------------------------------------------ enregistrement
/// Enregistre le micro par défaut tant que `keep` renvoie vrai. Renvoie un WAV mono.
/// Le son arrive par un canal (pas de verrou dans la fonction audio, qui doit rendre la main très vite,
/// sinon Windows perd des morceaux : « buffer overrun »).
fn record(keep: &dyn Fn() -> bool) -> Result<Wav, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    // test sans micro : un fichier WAV remplace l'enregistrement
    if let Ok(p) = std::env::var("ATC_FAKE_MIC_WAV") {
        while keep() { LEVEL.store(60, Ordering::SeqCst); std::thread::sleep(Duration::from_millis(20)); }
        LEVEL.store(0, Ordering::SeqCst);
        return std::fs::read(p).map_err(|e| e.to_string()).and_then(|b| crate::audio::read_wav(&b));
    }
    let host = cpal::default_host();
    let dev = host.default_input_device().ok_or("aucun micro trouvé")?;
    let sup = dev.default_input_config().map_err(|e| format!("micro : {e}"))?;
    let (rate, ch) = (sup.sample_rate(), sup.channels().max(1) as usize);
    let (tx, rx) = std::sync::mpsc::channel::<Vec<f32>>();
    // erreurs du flux (coupures) : comptées, résumées après l'enregistrement
    let err = |_e: cpal::Error| { OVERRUNS.fetch_add(1, Ordering::Relaxed); };
    fn send(tx: &std::sync::mpsc::Sender<Vec<f32>>, mono: Vec<f32>) {
        let rms = (mono.iter().map(|x| x * x).sum::<f32>() / mono.len().max(1) as f32).sqrt();
        let db = 20.0 * rms.max(1e-6).log10();
        LEVEL.store(((db + 50.0) * 2.5).clamp(0.0, 100.0) as u8, Ordering::Relaxed);
        let _ = tx.send(mono);
    }
    OVERRUNS.store(0, Ordering::Relaxed);
    let stream = match sup.sample_format() {
        cpal::SampleFormat::F32 => { let t = tx.clone(); dev.build_input_stream::<f32, _, _>(sup.config(),
            move |d: &[f32], _: &cpal::InputCallbackInfo| send(&t, d.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32).collect()), err, None) }
        cpal::SampleFormat::I16 => { let t = tx.clone(); dev.build_input_stream::<i16, _, _>(sup.config(),
            move |d: &[i16], _: &cpal::InputCallbackInfo| send(&t, d.chunks(ch).map(|f| f.iter().map(|s| *s as f32 / 32768.0).sum::<f32>() / ch as f32).collect()), err, None) }
        cpal::SampleFormat::U16 => { let t = tx.clone(); dev.build_input_stream::<u16, _, _>(sup.config(),
            move |d: &[u16], _: &cpal::InputCallbackInfo| send(&t, d.chunks(ch).map(|f| f.iter().map(|s| (*s as f32 - 32768.0) / 32768.0).sum::<f32>() / ch as f32).collect()), err, None) }
        f => return Err(format!("format de micro non géré : {f:?}")),
    }.map_err(|e| format!("micro : {e}"))?;
    drop(tx);
    stream.play().map_err(|e| format!("micro : {e}"))?;
    let mut samples = Vec::<f32>::new();
    let t0 = Instant::now();
    while keep() && t0.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(30));
        while let Ok(c) = rx.try_recv() { samples.extend(c); }
    }
    std::thread::sleep(Duration::from_millis(250)); // ne pas couper la fin du dernier mot
    drop(stream);
    while let Ok(c) = rx.try_recv() { samples.extend(c); }
    LEVEL.store(0, Ordering::SeqCst);
    Ok(Wav { rate, samples })
}

/// Volume moyen d'un enregistrement, en dB (-90 = silence total).
pub fn loudness_db(w: &Wav) -> f32 {
    let rms = (w.samples.iter().map(|x| x * x).sum::<f32>() / w.samples.len().max(1) as f32).sqrt();
    20.0 * rms.max(3e-5).log10()
}

/// Remonte le volume d'une voix trop faible (sans saturer), pour aider la reconnaissance.
pub fn normalize(w: &mut Wav) {
    let peak = w.samples.iter().fold(0f32, |m, x| m.max(x.abs()));
    if peak > 1e-4 && peak < 0.5 {
        let g = (0.7 / peak).min(20.0);
        for x in &mut w.samples { *x *= g; }
    }
}

/// Rééchantillonne en 16 kHz (format attendu par Whisper).
pub fn to_16k(w: &Wav) -> Wav {
    if w.rate == 16_000 || w.samples.is_empty() { return Wav { rate: 16_000, samples: w.samples.clone() }; }
    let ratio = w.rate as f64 / 16_000.0;
    let n = (w.samples.len() as f64 / ratio) as usize;
    let samples = (0..n).map(|i| {
        let x = i as f64 * ratio;
        let (k, f) = (x as usize, (x - x.floor()) as f32);
        let a = w.samples[k];
        let b = *w.samples.get(k + 1).unwrap_or(&a);
        a + (b - a) * f
    }).collect();
    Wav { rate: 16_000, samples }
}

/// Fil d'écoute : alternat -> enregistrement -> Whisper -> texte dans la file du pilote.
pub fn start(cfg: Arc<Mutex<MicRuntime>>, tx: Sender<String>, log: fn(&str, &str)) {
    std::thread::spawn(move || {
        let mut server: Option<(whisper::Server, String, String)> = None;
        let mut warned = false;
        loop {
            std::thread::sleep(Duration::from_millis(25));
            let rt = cfg.lock().unwrap().clone();
            if !rt.enabled { continue; }
            // alternat radio ou alternat de l'instructeur
            let (pcfg, page, mark) = if ptt_pressed(&rt.ptt, &PAGE_PTT) { (rt.ptt.clone(), &PAGE_PTT, MARK) }
                else if ptt_pressed(&rt.ptt_instr, &PAGE_PTT_INSTR) { (rt.ptt_instr.clone(), &PAGE_PTT_INSTR, MARK_INSTR) }
                else if PAGE_PTT_COPILOT.load(Ordering::SeqCst) { (PttCfg::default(), &PAGE_PTT_COPILOT, MARK_COPILOT) }
                else if PAGE_PTT_CABIN.load(Ordering::SeqCst) { (PttCfg::default(), &PAGE_PTT_CABIN, MARK_CABIN) }
                else { continue };
            TARGET.store(if mark == MARK_INSTR { 1 } else if mark == MARK_COPILOT { 2 } else if mark == MARK_CABIN { 3 } else { 0 }, Ordering::SeqCst);
            // une voix (instructeur, copilote, ATC) parle encore : on la coupe pour ne pas l'enregistrer
            if crate::web::voices().is_some_and(|v| v.busy.load(Ordering::SeqCst)) { crate::voice::stop_speaking(); }
            let local = rt.engine == "local";
            let ready = if local { whisper::model_path(&rt.model).is_some() && whisper::server_path().is_some() }
                        else { !rt.cloud_key.is_empty() };
            if !ready {
                if !warned {
                    warned = true;
                    log("Micro", if local { "Whisper n'est pas installé : onglet Configuration → Micro → Installer Whisper" }
                                 else { "reconnaissance DeepSeek : clé DeepSeek absente (onglet Configuration → Intelligence artificielle)" });
                }
                while ptt_pressed(&pcfg, page) { std::thread::sleep(Duration::from_millis(30)); }
                continue;
            }
            STATE.store(1, Ordering::SeqCst);
            let rec = record(&|| ptt_pressed(&pcfg, page));
            STATE.store(2, Ordering::SeqCst);
            let cuts = OVERRUNS.swap(0, Ordering::Relaxed);
            if cuts > 0 {
                log("Micro", &format!("{cuts} coupure(s) du son pendant l'enregistrement : le PC est très chargé \
                                      (X-Plane) ; si la phrase est mal comprise, parle après un court silence"));
            }
            let db;
            let wav = match rec {
                Ok(w) if w.samples.len() as f32 / w.rate.max(1) as f32 >= 0.4 => {
                    let mut w = to_16k(&w);
                    db = loudness_db(&w); // volume avant correction (diagnostic)
                    normalize(&mut w);
                    w
                }
                Ok(_) => { STATE.store(0, Ordering::SeqCst); continue; } // appui trop bref
                Err(e) => { log("Micro", &e); STATE.store(0, Ordering::SeqCst); continue; }
            };
            let secs = wav.samples.len() as f32 / 16_000.0;
            // appui bref et presque muet (bouton effleuré) : ignoré, sans message ni envoi à la reconnaissance
            if secs < 1.3 && db < -42.0 { STATE.store(0, Ordering::SeqCst); continue; }
            let t0 = Instant::now();
            let res = if local {
                if server.as_ref().is_none_or(|(_, m, l)| *m != rt.model || *l != rt.lang) {
                    log("Micro", "démarrage de la reconnaissance vocale (quelques secondes la première fois)…");
                    server = match whisper::Server::start(&rt.model, &rt.lang) {
                        Ok(s) => Some((s, rt.model.clone(), rt.lang.clone())),
                        Err(e) => { log("Micro", &e); STATE.store(0, Ordering::SeqCst); continue; }
                    };
                }
                let prompt = PROMPT.lock().unwrap().clone();
                server.as_ref().map(|(s, _, _)| s.transcribe(write_wav(&wav), &rt.lang, &prompt))
            } else {
                crate::stats::add_asr((secs * 1000.0) as u64);
                let bytes = write_wav(&wav);
                // réseau capricieux : un deuxième essai avant d'abandonner
                match whisper::transcribe_deepseek(&rt.cloud_url, &rt.cloud_key, bytes.clone()) {
                    Err(_) => Some(whisper::transcribe_deepseek(&rt.cloud_url, &rt.cloud_key, bytes)),
                    ok => Some(ok),
                }
            };
            let took = t0.elapsed().as_secs_f32();
            match res {
                Some(Ok(t)) if !t.is_empty() && is_garbage(&t) => {
                    log("Micro", &format!("(compris « {t} » : ça ne ressemble pas à une phrase, je n'envoie rien — recommence)"));
                }
                Some(Ok(t)) if !t.is_empty() => {
                    log("Micro", &format!("compris en {took:.1} s (enregistrement de {secs:.1} s)"));
                    let _ = tx.send(format!("{mark}{t}"));
                }
                Some(Ok(_)) if secs < 1.3 => {} // appui bref sans parole : rien à signaler
                Some(Ok(_)) => log("Micro", &format!("(rien compris, recommence — enregistrement de {secs:.1} s{})",
                    if db < -42.0 { ", le son reçu est presque muet : vérifie le micro choisi dans Windows (Paramètres → Son → Entrée)" }
                    else { "" })),
                Some(Err(e)) => {
                    log("Micro", &format!("{e} — enregistrement de {secs:.1} s, échec après {took:.0} s"));
                    if let Some((s, _, _)) = server.as_mut() { log("Micro", &s.diagnostic()); }
                    server = None;
                }
                None => {}
            }
            STATE.store(0, Ordering::SeqCst);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reechantillonnage() {
        let w = Wav { rate: 48_000, samples: (0..48_000).map(|i| i as f32 / 48_000.0).collect() };
        let r = to_16k(&w);
        assert_eq!(r.rate, 16_000);
        assert!((r.samples.len() as i32 - 16_000).abs() <= 1);
        assert!((r.samples[8000] - 0.5).abs() < 0.01);
        assert!(!key_down(0));
    }
}

/// Transcription inutilisable : écriture non latine (« 忒多 »), ou quelques mots répétés en boucle
/// (« t'es toi t'es toi t'es toi »).
pub fn is_garbage(t: &str) -> bool {
    let letters: Vec<char> = t.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() { return true; }
    let latin = letters.iter().filter(|c| c.is_ascii_alphabetic() || ('\u{00C0}'..='\u{024F}').contains(*c)).count();
    if latin * 10 < letters.len() * 8 { return true; }
    let words: Vec<String> = t.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty()).map(|w| w.to_lowercase()).collect();
    if words.len() >= 6 {
        let mut uniq = words.clone();
        uniq.sort();
        uniq.dedup();
        if uniq.len() * 3 <= words.len() { return true; }
    }
    false
}

#[cfg(test)]
mod garbage_tests {
    use super::is_garbage;
    #[test]
    fn charabia() {
        assert!(is_garbage("忒多，忒多，忒多。"));
        assert!(is_garbage("t'es toi t'es toi t'es toi t'es toi."));
        assert!(!is_garbage("Tour TN7 au point d'arrêt piste 06R prêt au départ."));
        assert!(!is_garbage("Je remonte et je maintiens un zéro mille pieds. TN7."));
        assert!(!is_garbage("top top top"));
    }
}
