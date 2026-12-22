//! `cargo run -p gen-sounds -- --out <dir>`
//!
//! Synthesises the app's sound effects (DESIGN_UI §7) as small mono WAV files. Everything is
//! computed from the table below, so the sounds are ours, reproducible, and easy to tweak.
#![allow(clippy::cast_precision_loss)] // sample counts are small

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const RATE: u32 = 22_050;
/// Loudest sample of every file, so no effect jumps out.
const PEAK: f32 = 0.6;

#[derive(Clone, Copy)]
enum Wave {
    /// Soft, flute-like.
    Triangle,
    /// Hollow chip tone with softened edges.
    Reed,
    /// Struck metal: inharmonic partials that die at different speeds.
    Metal,
    /// Filtered noise; the frequency is the filter's cutoff.
    Noise,
}

/// One note: starts at `at` seconds, glides from `from` to `to` Hz, fades over `len`.
struct Note {
    wave: Wave,
    at: f32,
    len: f32,
    from: f32,
    to: f32,
    gain: f32,
}

const fn note(wave: Wave, at: f32, len: f32, from: f32, to: f32, gain: f32) -> Note {
    Note {
        wave,
        at,
        len,
        from,
        to,
        gain,
    }
}

use Wave::{Metal, Noise, Reed, Triangle};

const SOUNDS: &[(&str, &[Note])] = &[
    (
        "tap",
        &[
            note(Noise, 0.0, 0.03, 2400.0, 900.0, 0.5),
            note(Triangle, 0.0, 0.05, 330.0, 220.0, 0.8),
        ],
    ),
    (
        "lever",
        &[
            note(Noise, 0.0, 0.03, 1800.0, 700.0, 0.7),
            note(Metal, 0.05, 0.12, 620.0, 620.0, 0.5),
            note(Noise, 0.05, 0.04, 3000.0, 1200.0, 0.5),
        ],
    ),
    ("produce", &[note(Triangle, 0.0, 0.09, 420.0, 760.0, 0.8)]),
    (
        "coin",
        &[
            note(Metal, 0.0, 0.1, 1318.0, 1318.0, 0.6),
            note(Metal, 0.07, 0.28, 1760.0, 1760.0, 0.7),
        ],
    ),
    (
        "hammer",
        &[
            note(Noise, 0.0, 0.04, 5000.0, 1500.0, 0.8),
            note(Metal, 0.0, 0.4, 740.0, 735.0, 0.9),
            note(Triangle, 0.0, 0.09, 160.0, 80.0, 0.8),
        ],
    ),
    (
        "claim",
        &[
            note(Reed, 0.0, 0.14, 523.3, 523.3, 0.6),
            note(Reed, 0.08, 0.14, 659.3, 659.3, 0.6),
            note(Reed, 0.16, 0.14, 784.0, 784.0, 0.6),
            note(Triangle, 0.24, 0.4, 1046.5, 1046.5, 0.9),
            note(Metal, 0.24, 0.4, 2093.0, 2093.0, 0.2),
        ],
    ),
    (
        "quest",
        &[
            note(Triangle, 0.0, 0.25, 784.0, 784.0, 0.8),
            note(Triangle, 0.14, 0.4, 1174.7, 1174.7, 0.8),
        ],
    ),
    (
        "level_up",
        &[
            note(Reed, 0.0, 0.16, 392.0, 392.0, 0.6),
            note(Reed, 0.12, 0.16, 523.3, 523.3, 0.6),
            note(Reed, 0.24, 0.16, 659.3, 659.3, 0.6),
            note(Reed, 0.36, 0.7, 784.0, 784.0, 0.7),
            note(Triangle, 0.36, 0.8, 523.3, 523.3, 0.7),
            note(Triangle, 0.36, 0.8, 1046.5, 1046.5, 0.5),
            note(Metal, 0.36, 0.7, 1568.0, 1568.0, 0.25),
        ],
    ),
    (
        "upgrade",
        &[
            note(Metal, 0.0, 0.2, 660.0, 660.0, 0.8),
            note(Noise, 0.0, 0.04, 5000.0, 1500.0, 0.6),
            note(Triangle, 0.12, 0.3, 440.0, 1320.0, 0.7),
        ],
    ),
    (
        "hit",
        &[
            note(Noise, 0.0, 0.08, 2600.0, 500.0, 1.0),
            note(Triangle, 0.0, 0.1, 240.0, 90.0, 0.9),
        ],
    ),
    (
        "crit",
        &[
            note(Noise, 0.0, 0.12, 5200.0, 700.0, 1.0),
            note(Metal, 0.0, 0.25, 980.0, 940.0, 0.6),
            note(Triangle, 0.0, 0.16, 300.0, 70.0, 1.0),
        ],
    ),
    (
        "hurt",
        &[
            note(Reed, 0.0, 0.14, 230.0, 110.0, 0.7),
            note(Noise, 0.0, 0.06, 1200.0, 400.0, 0.6),
        ],
    ),
    (
        "victory",
        &[
            note(Reed, 0.0, 0.12, 587.3, 587.3, 0.6),
            note(Reed, 0.12, 0.12, 587.3, 587.3, 0.6),
            note(Reed, 0.24, 0.5, 880.0, 880.0, 0.7),
            note(Triangle, 0.24, 0.6, 587.3, 587.3, 0.7),
            note(Triangle, 0.24, 0.6, 740.0, 740.0, 0.5),
        ],
    ),
    (
        "defeat",
        &[
            note(Reed, 0.0, 0.22, 330.0, 311.0, 0.6),
            note(Reed, 0.2, 0.22, 262.0, 247.0, 0.6),
            note(Triangle, 0.4, 0.6, 196.0, 165.0, 0.9),
        ],
    ),
    (
        "refuse",
        &[
            note(Reed, 0.0, 0.08, 196.0, 185.0, 0.6),
            note(Reed, 0.1, 0.12, 165.0, 156.0, 0.6),
        ],
    ),
];

/// Repeatable white noise.
struct Lfsr(u32);

impl Lfsr {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 8_388_607.5 - 1.0
    }
}

fn samples(seconds: f32) -> usize {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // short, positive
    let n = (seconds * RATE as f32) as usize;
    n
}

fn render(notes: &[Note]) -> Vec<f32> {
    /// `(frequency ratio, level, decay speed)` of the struck-metal partials.
    const PARTIALS: [(f32, f32, f32); 4] = [
        (1.0, 1.0, 1.0),
        (2.76, 0.5, 1.8),
        (5.4, 0.25, 3.0),
        (8.93, 0.12, 4.5),
    ];
    let end = notes.iter().map(|n| n.at + n.len).fold(0.0, f32::max);
    let mut out = vec![0.0_f32; samples(end) + 1];
    for n in notes {
        let (start, len) = (samples(n.at), samples(n.len).max(1));
        let (mut phase, mut low) = (0.0_f32, 0.0_f32);
        let mut noise = Lfsr(0x1d87_2b41);
        for i in 0..len {
            let t = i as f32 / len as f32;
            let hz = n.from * (n.to / n.from).powf(t);
            phase += hz / RATE as f32;
            let p = phase.fract();
            let fade = (1.0 - t).powi(2);
            let s = match n.wave {
                Triangle => (4.0 * (p - 0.5).abs() - 1.0) * fade,
                Reed => ((p * TAU).sin() * 3.0).tanh() * 0.6 * fade,
                Metal => {
                    PARTIALS
                        .iter()
                        .filter(|(ratio, ..)| hz * ratio < RATE as f32 / 2.0)
                        .map(|(ratio, level, decay)| {
                            (phase * ratio * TAU).sin() * level * (-4.0 * decay * t).exp()
                        })
                        .sum::<f32>()
                        * (1.0 - t)
                }
                Noise => {
                    low += (noise.next() - low) * (hz * TAU / RATE as f32).min(1.0);
                    low * fade
                }
            };
            // 2 ms attack: no clicks.
            let attack = (i as f32 / (0.002 * RATE as f32)).min(1.0);
            if let Some(o) = out.get_mut(start + i) {
                *o += s * n.gain * attack;
            }
        }
    }
    let peak = out.iter().fold(0.0_f32, |m, s| m.max(s.abs())).max(1e-6);
    out.iter().map(|s| s / peak * PEAK).collect()
}

/// 16-bit mono PCM.
fn wav(samples: &[f32]) -> Result<Vec<u8>, String> {
    let bytes = u32::try_from(samples.len() * 2).map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1_u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&bytes.to_le_bytes());
    for s in samples {
        #[allow(clippy::cast_possible_truncation)] // clamped
        let v = (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    Ok(out)
}

fn write_all(out: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    for (name, notes) in SOUNDS {
        let path = out.join(format!("{name}.wav"));
        std::fs::write(&path, wav(&render(notes))?)
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    println!("{} sounds in {}", SOUNDS.len(), out.display());
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.as_slice() {
        [flag, dir] if flag == "--out" => write_all(&PathBuf::from(dir)),
        _ => Err("usage: gen-sounds --out <dir>".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_is_short_level_and_click_free() {
        for (name, notes) in SOUNDS {
            let s = render(notes);
            let secs = s.len() as f32 / RATE as f32;
            assert!((0.03..1.3).contains(&secs), "{name}: {secs} s");
            let peak = s.iter().fold(0.0_f32, |m, v| m.max(v.abs()));
            assert!((peak - PEAK).abs() < 0.01, "{name}: peak {peak}");
            assert!(s[0].abs() < 0.05, "{name} starts with a click");
            assert!(s[s.len() - 1].abs() < 0.05, "{name} ends with a click");
        }
    }

    #[test]
    fn wav_header_matches_the_data() {
        let w = wav(&[0.0, 0.5, -0.5]).unwrap();
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(w.len(), 44 + 6);
        assert_eq!(w[40..44], 6_u32.to_le_bytes());
    }
}
