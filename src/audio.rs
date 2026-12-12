//! Fichiers WAV et effet « radio VHF » : bande étroite, compression, saturation douce, limiteur et souffle.
use rand::Rng;
use std::f32::consts::PI;

pub struct Wav {
    pub rate: u32,
    pub samples: Vec<f32>, // mono, -1..1
}

fn u16le(b: &[u8], i: usize) -> u16 { u16::from_le_bytes([b[i], b[i + 1]]) }
fn u32le(b: &[u8], i: usize) -> u32 { u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) }

/// Lit un WAV PCM 16 bits (mono ou stéréo).
pub fn read_wav(bytes: &[u8]) -> Result<Wav, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("fichier WAV invalide".into());
    }
    let (mut pos, mut rate, mut ch, mut bits) = (12usize, 0u32, 0u16, 0u16);
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32le(bytes, pos + 4) as usize;
        let body = pos + 8;
        let end = body.saturating_add(size).min(bytes.len());
        if id == b"fmt " && end - body >= 16 {
            if u16le(bytes, body) != 1 { return Err("WAV non PCM".into()); }
            ch = u16le(bytes, body + 2);
            rate = u32le(bytes, body + 4);
            bits = u16le(bytes, body + 14);
        } else if id == b"data" {
            if bits != 16 || ch == 0 { return Err(format!("WAV {bits} bits / {ch} canaux non géré")); }
            let frame = 2 * ch as usize;
            let samples = bytes[body..end].chunks_exact(frame)
                .map(|f| (0..ch as usize).map(|c| i16::from_le_bytes([f[2 * c], f[2 * c + 1]]) as f32).sum::<f32>()
                    / (ch as f32 * 32768.0))
                .collect();
            return Ok(Wav { rate, samples });
        }
        pos = body + size + (size & 1);
    }
    Err("WAV sans données".into())
}

pub fn write_wav(w: &Wav) -> Vec<u8> {
    let data_len = (w.samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&w.rate.to_le_bytes());
    out.extend_from_slice(&(w.rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in &w.samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

/// Filtre biquad (formules du « Audio EQ Cookbook »).
struct Biquad { b0: f32, b1: f32, b2: f32, a1: f32, a2: f32, x1: f32, x2: f32, y1: f32, y2: f32 }

impl Biquad {
    fn new(kind: &str, f0: f32, rate: f32, q: f32) -> Biquad {
        let w = 2.0 * PI * f0 / rate;
        let (c, alpha) = (w.cos(), w.sin() / (2.0 * q));
        let (b0, b1, b2) = if kind == "hp" { ((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0) }
                           else { ((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0) };
        let a0 = 1.0 + alpha;
        Biquad { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: -2.0 * c / a0, a2: (1.0 - alpha) / a0,
                 x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0 }
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        (self.x2, self.x1, self.y2, self.y1) = (self.x1, x, self.y1, y);
        y
    }
}

/// Applique l'effet radio. `noise` : niveau de souffle (0.0 à 1.0).
/// Ajoute `secs` secondes de silence au début.
pub fn pad_start(w: &Wav, secs: f32) -> Wav {
    let n = (w.rate as f32 * secs) as usize;
    let mut samples = vec![0.0; n];
    samples.extend_from_slice(&w.samples);
    Wav { rate: w.rate, samples }
}

/// Effet radio VHF validé par l'utilisateur (référence : outils/effet_radio.sh) :
/// 250 ms de silence avant, 450 ms après ; passe-haut 300 Hz et passe-bas 3200 Hz (2 étages chacun) ;
/// compresseur (seuil −24 dB, ratio 6, attaque 5 ms, relâchement 60 ms, gain +8 dB) ; saturation douce (tanh) ;
/// limiteur à 0,9 ; souffle rose d'amplitude `noise` (0,04 par défaut), filtré entre 400 et 3000 Hz.
pub fn radio_effect(w: &Wav, noise: f32) -> Wav {
    let rate = w.rate.max(8000) as f32;
    let mut rng = rand::thread_rng();
    let (pre, post) = ((rate * 0.25) as usize, (rate * 0.45) as usize);
    let mut x: Vec<f32> = vec![0.0; pre];
    x.extend_from_slice(&w.samples);
    x.extend(std::iter::repeat_n(0.0, post));
    // bande passante de la radio
    let mut band = [Biquad::new("hp", 300.0, rate, 0.707), Biquad::new("hp", 300.0, rate, 0.707),
                    Biquad::new("lp", 3200.0, rate, 0.707), Biquad::new("lp", 3200.0, rate, 0.707)];
    for s in x.iter_mut() { for f in band.iter_mut() { *s = f.run(*s); } }
    // compresseur (suiveur d'enveloppe crête, gain en dB)
    let (thr, ratio, makeup) = (-24.0f32, 6.0f32, 8.0f32);
    let att = (-1.0 / (0.005 * rate)).exp();
    let rel = (-1.0 / (0.060 * rate)).exp();
    let mut env = 0.0f32;
    for s in x.iter_mut() {
        let a = s.abs();
        env = if a > env { att * env + (1.0 - att) * a } else { rel * env + (1.0 - rel) * a };
        let lvl = 20.0 * env.max(1e-6).log10();
        let gr = if lvl > thr { (lvl - thr) * (1.0 - 1.0 / ratio) } else { 0.0 };
        *s *= 10f32.powf((makeup - gr) / 20.0);
    }
    // saturation douce, puis limiteur à 0,9 (attaque immédiate, relâchement 50 ms)
    let lrel = (-1.0 / (0.050 * rate)).exp();
    let mut g = 1.0f32;
    for s in x.iter_mut() {
        let y = s.tanh();
        let need = if y.abs() * g > 0.9 { 0.9 / y.abs() } else { 1.0 };
        g = if need < g { need } else { lrel * g + (1.0 - lrel) * need };
        *s = (y * g).clamp(-0.9, 0.9);
    }
    // souffle rose (filtre de Paul Kellet), bande 400–3000 Hz, sur toute la transmission
    let amp = noise.clamp(0.0, 0.5);
    if amp > 0.0 {
        let mut nb = [Biquad::new("hp", 400.0, rate, 0.707), Biquad::new("lp", 3000.0, rate, 0.707)];
        let (mut b0, mut b1, mut b2, mut b3, mut b4, mut b5, mut b6) = (0f32, 0f32, 0f32, 0f32, 0f32, 0f32, 0f32);
        for s in x.iter_mut() {
            let white: f32 = rng.gen_range(-1.0..1.0);
            b0 = 0.99886 * b0 + white * 0.0555179; b1 = 0.99332 * b1 + white * 0.0750759;
            b2 = 0.96900 * b2 + white * 0.1538520; b3 = 0.86650 * b3 + white * 0.3104856;
            b4 = 0.55000 * b4 + white * 0.5329522; b5 = -0.7616 * b5 - white * 0.0168980;
            let mut n = (b0 + b1 + b2 + b3 + b4 + b5 + b6 + white * 0.5362) * 0.11;
            b6 = white * 0.115926;
            for f in nb.iter_mut() { n = f.run(n); }
            *s = (*s + n * amp).clamp(-1.0, 1.0);
        }
    }
    Wav { rate: w.rate, samples: x }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(freq: f32, rate: u32, secs: f32) -> Wav {
        Wav { rate, samples: (0..(rate as f32 * secs) as usize)
            .map(|i| 0.5 * (2.0 * PI * freq * i as f32 / rate as f32).sin()).collect() }
    }

    fn energy(w: &Wav) -> f32 { w.samples.iter().map(|s| s * s).sum::<f32>() / w.samples.len() as f32 }

    #[test]
    fn wav_roundtrip() {
        let w = tone(440.0, 22050, 0.2);
        let r = read_wav(&write_wav(&w)).unwrap();
        assert_eq!(r.rate, 22050);
        assert_eq!(r.samples.len(), w.samples.len());
        assert!((r.samples[100] - w.samples[100]).abs() < 1e-3);
        assert!(read_wav(b"pas un wav").is_err());
    }

    #[test]
    fn radio_band() {
        // la voix (1 kHz) passe, compressée et limitée ; 250 ms de silence avant, 450 ms après
        let w = tone(1000.0, 24000, 1.0);
        let r = radio_effect(&w, 0.0);
        assert_eq!(r.samples.len(), w.samples.len() + 6000 + 10800);
        assert!(r.samples[..5900].iter().all(|s| s.abs() < 1e-3), "silence au début");
        let mid = Wav { rate: 24000, samples: r.samples[6000 + 4800..6000 + 19200].to_vec() };
        assert!(energy(&mid) > 0.01, "voix audible et compressée : {}", energy(&mid));
        assert!(r.samples.iter().all(|s| s.abs() <= 0.9 + 1e-6), "limiteur à 0,9");
        // un son faible ressort plus fort (compresseur + gain)
        let quiet = radio_effect(&Wav { rate: 24000, samples: tone(1000.0, 24000, 1.0).samples.iter().map(|s| s * 0.02).collect() }, 0.0);
        assert!(energy(&quiet) > energy(&Wav { rate: 24000, samples: tone(1000.0, 24000, 1.0).samples.iter().map(|s| s * 0.02).collect() }) * 2.0);
        // graves (80 Hz) et aigus (8 kHz) fortement atténués
        let low = radio_effect(&tone(80.0, 24000, 1.0), 0.0);
        let high = radio_effect(&tone(8000.0, 24000, 1.0), 0.0);
        assert!(energy(&low) < energy(&r) * 0.3 && energy(&high) < energy(&r) * 0.3, "{} {} {}", energy(&low), energy(&high), energy(&r));
        // souffle présent sur le silence quand il est demandé
        let n = radio_effect(&tone(1000.0, 24000, 0.2), 0.04);
        let lead = Wav { rate: 24000, samples: n.samples[..5000].to_vec() };
        assert!(energy(&lead) > 1e-6 && energy(&lead) < 1e-3, "souffle discret : {}", energy(&lead));
    }
}
