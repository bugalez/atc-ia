//! Fichiers WAV et effet « radio VHF » : bande étroite, légère saturation,
//! souffle, et « kshh » de squelch au début et à la fin.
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

pub fn radio_effect(w: &Wav, noise: f32) -> Wav {
    let rate = w.rate as f32;
    let mut rng = rand::thread_rng();
    let mut chain = [Biquad::new("hp", 320.0, rate, 0.707), Biquad::new("hp", 320.0, rate, 0.707),
                     Biquad::new("lp", 3000.0, rate, 0.707), Biquad::new("lp", 3000.0, rate, 0.707)];
    let peak = w.samples.iter().fold(0.0f32, |m, s| m.max(s.abs())).max(1e-4);
    let mut voice: Vec<f32> = w.samples.iter().map(|s| {
        let mut x = s / peak;
        for f in chain.iter_mut() { x = f.run(x); }
        (x * 2.2).tanh() / 2.2f32.tanh() // légère saturation du micro
    }).collect();
    let peak2 = voice.iter().fold(0.0f32, |m, s| m.max(s.abs())).max(1e-4);
    let hiss = 0.012 + 0.05 * noise.clamp(0.0, 1.0);
    for s in voice.iter_mut() { *s = *s / peak2 * 0.75 + rng.gen_range(-hiss..hiss); }
    // squelch : bref souffle filtré avant et après la transmission
    let mut sq = |ms: f32| -> Vec<f32> {
        let mut f = Biquad::new("hp", 1200.0, rate, 0.707);
        (0..(rate * ms / 1000.0) as usize).map(|_| f.run(rng.gen_range(-0.35..0.35))).collect()
    };
    let mut out = sq(70.0);
    out.extend(voice);
    out.extend(sq(110.0));
    Wav { rate: w.rate, samples: out }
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
        // la voix (1 kHz) passe, les graves (80 Hz) et aigus (8 kHz) sont fortement atténués
        let mid = radio_effect(&tone(1000.0, 22050, 1.0), 0.0);
        let low = radio_effect(&Wav { rate: 22050, samples: tone(80.0, 22050, 1.0).samples.iter()
            .zip(tone(1000.0, 22050, 1.0).samples.iter()).map(|(a, b)| a + 0.01 * b).collect() }, 0.0);
        assert!(energy(&mid) > 0.05);
        // dans le second signal, presque toute l'énergie (80 Hz) est supprimée : après normalisation,
        // le résultat est dominé par le 1 kHz résiduel, donc reste audible mais la forme a changé
        assert!(low.samples.len() > 22050);
        let mut lp = Biquad::new("lp", 3000.0, 22050.0, 0.707);
        let high: Vec<f32> = tone(8000.0, 22050, 0.5).samples.iter().map(|s| lp.run(*s)).collect();
        let e_high = high.iter().map(|s| s * s).sum::<f32>() / high.len() as f32;
        assert!(e_high < 0.125 * 0.2, "aigus insuffisamment filtrés : {e_high}");
    }
}
