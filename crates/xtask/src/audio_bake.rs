#![forbid(unsafe_code)]

use std::f64::consts::TAU;
use std::fs;
use std::path::{Path, PathBuf};

/// Canonical sample rate for lightweight procedural `16-bit PCM` combat stand-in WAVs.
pub const AUDIO_SAMPLE_RATE_HZ: u32 = 22_050;
/// Strict target ceiling for the baked stand-in directory (`< 800 KiB`).
pub const MAX_AUDIO_BAKED_DIR_BYTES: u64 = 800 * 1024;
/// Hard ceiling (`< 1 MiB`) enforced by unit tests & `audio-bake`.
pub const MAX_AUDIO_BAKED_HARD_LIMIT_BYTES: u64 = 1024 * 1024;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CueKind {
    AutocannonBurst,
    TankCannonFire,
    HelionBeamPulse,
    ArcRailZap,
    ArtilleryWhistle04s,
    ExplosionNear,
    ExplosionFar,
    CiwsLoop100ms,
    CiwsSpindownTail,
    RicochetPing,
    EmpShockwave,
    SuperweaponSiren,
    TacComSquelchChime,
    UnitBarkConfirm,
    SubCommanderTauntChime,
    VacuumDuckWhoosh,
    MusicPeaceLoop,
    MusicTensionLoop,
    MusicCombatLoop,
}

#[derive(Copy, Clone, Debug)]
pub struct AudioCueSpec {
    pub id: &'static str,
    pub kind: CueKind,
    pub duration_ms: u32,
    pub looping: bool,
    pub seed: u64,
    pub target_peak: f64,
}

pub const CANONICAL_AUDIO_CUES: &[AudioCueSpec] = &[
    AudioCueSpec {
        id: "autocannon_burst",
        kind: CueKind::AutocannonBurst,
        duration_ms: 280,
        looping: false,
        seed: 0xA7C0_0001,
        target_peak: 0.84,
    },
    AudioCueSpec {
        id: "tank_cannon_fire",
        kind: CueKind::TankCannonFire,
        duration_ms: 450,
        looping: false,
        seed: 0xA7C0_0002,
        target_peak: 0.88,
    },
    AudioCueSpec {
        id: "helion_beam_pulse",
        kind: CueKind::HelionBeamPulse,
        duration_ms: 400,
        looping: false,
        seed: 0xA7C0_0003,
        target_peak: 0.80,
    },
    AudioCueSpec {
        id: "arc_rail_zap",
        kind: CueKind::ArcRailZap,
        duration_ms: 350,
        looping: false,
        seed: 0xA7C0_0004,
        target_peak: 0.82,
    },
    AudioCueSpec {
        id: "artillery_whistle_04s",
        kind: CueKind::ArtilleryWhistle04s,
        duration_ms: 400,
        looping: false,
        seed: 0xA7C0_0005,
        target_peak: 0.76,
    },
    AudioCueSpec {
        id: "explosion_near",
        kind: CueKind::ExplosionNear,
        duration_ms: 650,
        looping: false,
        seed: 0xA7C0_0006,
        target_peak: 0.90,
    },
    AudioCueSpec {
        id: "explosion_far",
        kind: CueKind::ExplosionFar,
        duration_ms: 650,
        looping: false,
        seed: 0xA7C0_0007,
        target_peak: 0.78,
    },
    AudioCueSpec {
        id: "ciws_loop_100ms",
        kind: CueKind::CiwsLoop100ms,
        duration_ms: 100,
        looping: true,
        seed: 0xA7C0_0008,
        target_peak: 0.80,
    },
    AudioCueSpec {
        id: "ciws_spindown_tail",
        kind: CueKind::CiwsSpindownTail,
        duration_ms: 400,
        looping: false,
        seed: 0xA7C0_0009,
        target_peak: 0.75,
    },
    AudioCueSpec {
        id: "ricochet_ping",
        kind: CueKind::RicochetPing,
        duration_ms: 250,
        looping: false,
        seed: 0xA7C0_000A,
        target_peak: 0.82,
    },
    AudioCueSpec {
        id: "emp_shockwave",
        kind: CueKind::EmpShockwave,
        duration_ms: 550,
        looping: false,
        seed: 0xA7C0_000B,
        target_peak: 0.85,
    },
    AudioCueSpec {
        id: "superweapon_siren",
        kind: CueKind::SuperweaponSiren,
        duration_ms: 900,
        looping: false,
        seed: 0xA7C0_000C,
        target_peak: 0.86,
    },
    AudioCueSpec {
        id: "tac_com_squelch_chime",
        kind: CueKind::TacComSquelchChime,
        duration_ms: 250,
        looping: false,
        seed: 0xA7C0_000D,
        target_peak: 0.78,
    },
    AudioCueSpec {
        id: "unit_bark_confirm",
        kind: CueKind::UnitBarkConfirm,
        duration_ms: 220,
        looping: false,
        seed: 0xA7C0_000E,
        target_peak: 0.78,
    },
    AudioCueSpec {
        id: "sub_commander_taunt_chime",
        kind: CueKind::SubCommanderTauntChime,
        duration_ms: 300,
        looping: false,
        seed: 0xA7C0_000F,
        target_peak: 0.80,
    },
    AudioCueSpec {
        id: "vacuum_duck_whoosh",
        kind: CueKind::VacuumDuckWhoosh,
        duration_ms: 150,
        looping: false,
        seed: 0xA7C0_0010,
        target_peak: 0.80,
    },
    AudioCueSpec {
        id: "music_peace_loop",
        kind: CueKind::MusicPeaceLoop,
        duration_ms: 2_000,
        looping: true,
        seed: 0xA7C0_0101,
        target_peak: 0.45,
    },
    AudioCueSpec {
        id: "music_tension_loop",
        kind: CueKind::MusicTensionLoop,
        duration_ms: 2_000,
        looping: true,
        seed: 0xA7C0_0102,
        target_peak: 0.52,
    },
    AudioCueSpec {
        id: "music_combat_loop",
        kind: CueKind::MusicCombatLoop,
        duration_ms: 2_000,
        looping: true,
        seed: 0xA7C0_0103,
        target_peak: 0.60,
    },
];

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DecodedWavStats {
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub sample_count: usize,
    pub rms: f64,
    pub peak: f64,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AudioBakeReport {
    pub cue_count: usize,
    pub total_wav_bytes: u64,
    pub total_dir_bytes: u64,
}

pub fn run(workspace_root: &Path, self_test: bool) -> Result<String, String> {
    if self_test {
        return run_self_tests();
    }

    let report = bake_audio_packs(workspace_root)?;
    Ok(format!(
        "baked {} PCM16 22050Hz mono .wav cues ({:.1} KiB wav, {:.1} KiB total dir < 800 KiB limit, 0 .ogg stubs)",
        report.cue_count,
        (report.total_wav_bytes as f64) / 1024.0,
        (report.total_dir_bytes as f64) / 1024.0,
    ))
}

/// Ensures `godot_client/assets_baked/audio_packs/` exists and contains all canonical `.wav` cues.
/// Used by `pack-pad` so `audio_pack.pck` is always populated without overwriting Godot's
/// imported `.wav.import` metadata when the cues are already baked and up to date.
pub fn ensure_audio_packs_baked(workspace_root: &Path) -> Result<bool, String> {
    let audio_dir = workspace_root.join("godot_client/assets_baked/audio_packs");
    let all_present = audio_dir.is_dir()
        && CANONICAL_AUDIO_CUES.iter().all(|spec| {
            audio_dir.join(format!("{}.wav", spec.id)).is_file()
                && audio_dir.join(format!("{}.wav.import", spec.id)).is_file()
        });
    if all_present {
        verify_audio_packs_dir(&audio_dir)?;
        return Ok(false);
    }
    let _ = bake_audio_packs(workspace_root)?;
    Ok(true)
}

pub fn bake_audio_packs(workspace_root: &Path) -> Result<AudioBakeReport, String> {
    let audio_dir = workspace_root.join("godot_client/assets_baked/audio_packs");
    fs::create_dir_all(&audio_dir)
        .map_err(|e| format!("failed to create {}: {e}", audio_dir.display()))?;

    // Reject any leftover fake/empty `.ogg` files before baking.
    for existing in collect_dir_files(&audio_dir)? {
        if existing.extension().and_then(|s| s.to_str()) == Some("ogg") {
            return Err(format!(
                "forbidden .ogg stub found in {}: remove fake .ogg stubs",
                existing.display()
            ));
        }
    }

    let mut total_wav_bytes: u64 = 0;
    for spec in CANONICAL_AUDIO_CUES {
        let samples = synthesize_cue_samples(spec);
        let wav_bytes = encode_pcm16_wav_mono(AUDIO_SAMPLE_RATE_HZ, &samples);
        let stats = decode_and_verify_pcm16_wav(&wav_bytes)?;
        if stats.rms < 0.01 || stats.peak < 0.05 {
            return Err(format!(
                "synthesized cue '{}' has insufficient energy (rms={:.4}, peak={:.4})",
                spec.id, stats.rms, stats.peak
            ));
        }

        let wav_path = audio_dir.join(format!("{}.wav", spec.id));
        let prev_wav_same = fs::read(&wav_path)
            .map(|prev| prev == wav_bytes)
            .unwrap_or(false);
        if !prev_wav_same {
            fs::write(&wav_path, &wav_bytes)
                .map_err(|e| format!("failed writing {}: {e}", wav_path.display()))?;
        }
        total_wav_bytes = total_wav_bytes.saturating_add(wav_bytes.len() as u64);

        let import_path = audio_dir.join(format!("{}.wav.import", spec.id));
        let keep_godot_import = prev_wav_same
            && fs::read_to_string(&import_path)
                .map(|txt| {
                    txt.contains("res://.godot/imported/")
                        && txt.contains(&format!(
                            "edit/loop_mode={}",
                            if spec.looping { 1 } else { 0 }
                        ))
                })
                .unwrap_or(false);
        if !keep_godot_import {
            let sidecar = build_wav_import_sidecar(spec.id, spec.looping);
            fs::write(&import_path, sidecar)
                .map_err(|e| format!("failed writing {}: {e}", import_path.display()))?;
        }
    }

    let total_dir_bytes = verify_audio_packs_dir(&audio_dir)?;
    Ok(AudioBakeReport {
        cue_count: CANONICAL_AUDIO_CUES.len(),
        total_wav_bytes,
        total_dir_bytes,
    })
}

pub fn verify_audio_packs_dir(audio_dir: &Path) -> Result<u64, String> {
    if !audio_dir.is_dir() {
        return Err(format!(
            "audio packs directory missing: {}",
            audio_dir.display()
        ));
    }

    let files = collect_dir_files(audio_dir)?;
    let mut total_bytes: u64 = 0;
    let mut wav_count: usize = 0;

    for path in files {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name == ".gdignore" || name == ".gitkeep" || name == ".DS_Store" {
            continue;
        }
        if name.ends_with(".ogg") {
            return Err(format!(
                "forbidden .ogg stub detected in audio_packs: {}",
                path.display()
            ));
        }
        let meta =
            fs::metadata(&path).map_err(|e| format!("failed stat {}: {e}", path.display()))?;
        total_bytes = total_bytes.saturating_add(meta.len());

        if name.ends_with(".wav") {
            wav_count += 1;
            let bytes =
                fs::read(&path).map_err(|e| format!("failed reading {}: {e}", path.display()))?;
            let stats = decode_and_verify_pcm16_wav(&bytes)?;
            if stats.rms < 0.01 || stats.peak < 0.05 {
                return Err(format!(
                    "WAV '{}' failed non-silent waveform check (rms={:.4}, peak={:.4})",
                    path.display(),
                    stats.rms,
                    stats.peak
                ));
            }
        }
    }

    if wav_count < CANONICAL_AUDIO_CUES.len() {
        return Err(format!(
            "expected at least {} .wav cues in {}, found {}",
            CANONICAL_AUDIO_CUES.len(),
            audio_dir.display(),
            wav_count
        ));
    }

    if total_bytes >= MAX_AUDIO_BAKED_DIR_BYTES {
        return Err(format!(
            "audio_packs directory size {} bytes exceeds strict < {} bytes (< 800 KiB) budget",
            total_bytes, MAX_AUDIO_BAKED_DIR_BYTES
        ));
    }

    if total_bytes >= MAX_AUDIO_BAKED_HARD_LIMIT_BYTES {
        return Err(format!(
            "audio_packs directory size {} bytes exceeds < 1 MB limit",
            total_bytes
        ));
    }

    Ok(total_bytes)
}

fn collect_dir_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("read_dir {}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());
    let mut out = Vec::new();
    for entry in entries {
        let p = entry.path();
        if p.is_file() {
            out.push(p);
        }
    }
    Ok(out)
}

pub fn build_wav_import_sidecar(cue_id: &str, looping: bool) -> String {
    let loop_mode = if looping { 1 } else { 0 };
    format!(
        "[remap]\n\nimporter=\"wav\"\ntype=\"AudioStreamWAV\"\n\n[deps]\n\nsource_file=\"res://assets_baked/audio_packs/{cue_id}.wav\"\n\n[params]\n\nforce/8_bit=false\nforce/mono=false\nforce/max_rate=false\nforce/max_rate_hz=44100\nedit/trim=false\nedit/normalize=false\nedit/loop_mode={loop_mode}\nedit/loop_begin=0\nedit/loop_end=-1\ncompress/mode=0\n"
    )
}

/// Deterministic xorshift64* PRNG in `[-1.0, 1.0]` for seeded procedural SFX synthesis.
struct DeterministicNoise {
    state: u64,
}

impl DeterministicNoise {
    fn new(seed: u64) -> Self {
        Self {
            state: seed ^ 0x9E37_79B9_7F4A_7C15,
        }
    }

    fn next_signed(&mut self) -> f64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        let v = x.wrapping_mul(0x2545_F491_4F6C_DD1D);
        let unit = ((v >> 11) as f64) / ((1_u64 << 53) as f64);
        unit * 2.0 - 1.0
    }
}

/// Synthesizes deterministic `16-bit PCM` mono samples (`22050 Hz`) informed by
/// `winkidney/pixelfx-godot` (MIT) procedural material-hit, frequency-sweep,
/// resonant decay, and filtered-noise formulas.
pub fn synthesize_cue_samples(spec: &AudioCueSpec) -> Vec<i16> {
    let sample_count =
        ((u64::from(AUDIO_SAMPLE_RATE_HZ) * u64::from(spec.duration_ms)) / 1000).max(1) as usize;
    let sr = f64::from(AUDIO_SAMPLE_RATE_HZ);
    let dur_sec = (sample_count as f64) / sr;
    let mut rng = DeterministicNoise::new(spec.seed);
    let mut raw = vec![0.0_f64; sample_count];

    match spec.kind {
        CueKind::AutocannonBurst => {
            let mut lp = 0.0_f64;
            let mut phase = 0.0_f64;
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let pulse_period = 0.088;
                let local_t = t % pulse_period;
                let pulse_idx = (t / pulse_period).floor() as u32;
                let gate = if pulse_idx < 3 {
                    (-local_t * 36.0).exp() * (local_t / 0.003).min(1.0)
                } else {
                    0.0
                };
                let freq = 210.0 * (-local_t * 24.0).exp() + 62.0;
                phase += TAU * freq / sr;
                let n = rng.next_signed();
                lp = lp * 0.72 + n * 0.28;
                let snap = n - lp;
                *out = (phase.sin() * 0.55 + snap * 0.85) * gate;
            }
        }
        CueKind::TankCannonFire => {
            let mut lp = 0.0_f64;
            let mut phase = 0.0_f64;
            let mut ring_phase = 0.0_f64;
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let attack = (t / 0.004).min(1.0);
                let body_env = (-t * 10.5).exp();
                let tail_env = (-t * 4.2).exp();
                let freq = 155.0 * (-t * 16.0).exp() + 36.0;
                phase += TAU * freq / sr;
                ring_phase += TAU * 640.0 / sr;
                let n = rng.next_signed();
                lp = lp * 0.86 + n * 0.14;
                let thump = (phase.sin() * 1.35).tanh();
                let breech = ring_phase.sin() * (-t * 28.0).exp() * 0.22;
                *out = attack * (thump * body_env * 0.75 + lp * tail_env * 0.75 + breech);
            }
        }
        CueKind::HelionBeamPulse => {
            let mut p1 = 0.0_f64;
            let mut p2 = 0.0_f64;
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let norm = t / dur_sec;
                let env = (t / 0.012).min(1.0) * (1.0 - norm).powf(1.4);
                let f1 = 980.0 - 520.0 * norm;
                let f2 = 2_240.0 + 380.0 * (norm * TAU * 3.0).sin();
                p1 += TAU * f1 / sr;
                p2 += TAU * f2 / sr;
                let fm = (p1 + 0.45 * p2.sin()).sin();
                *out = (fm * 0.7 + p1.sin() * 0.3) * env;
            }
        }
        CueKind::ArcRailZap => {
            let mut hold = 0.0_f64;
            let mut p = 0.0_f64;
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let norm = t / dur_sec;
                let env = (t / 0.002).min(1.0) * (-t * 9.0).exp();
                if i % 9 == 0 {
                    hold = rng.next_signed();
                }
                let f = 1_450.0 * (-t * 11.0).exp() + 115.0;
                p += TAU * f / sr;
                let crackle = ((p + hold * 1.7).sin()).signum() * 0.5 + hold * 0.5;
                let hum = (TAU * 110.0 * t).sin() * (1.0 - norm) * 0.3;
                *out = (crackle * 0.75 + hum) * env;
            }
        }
        CueKind::ArtilleryWhistle04s => {
            let mut bp = 0.0_f64;
            let mut p = 0.0_f64;
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let norm = t / dur_sec;
                let env = (norm / 0.15).min(1.0) * ((1.0 - norm) / 0.12).min(1.0);
                let freq = 1_720.0 * (-t * 3.4).exp() + 340.0;
                p += TAU * freq / sr;
                let air = rng.next_signed();
                bp = bp * 0.80 + air * 0.20;
                *out = (p.sin() * 0.72 + (p * 2.01).sin() * 0.18 + bp * 0.22) * env;
            }
        }
        CueKind::ExplosionNear => {
            let mut lp = 0.0_f64;
            let mut p = 0.0_f64;
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let attack = (t / 0.004).min(1.0);
                let sub_env = (-t * 6.5).exp();
                let noise_env = (-t * 4.8).exp();
                let freq = 95.0 * (-t * 14.0).exp() + 32.0;
                p += TAU * freq / sr;
                let n = rng.next_signed();
                lp = lp * 0.78 + n * 0.22;
                let crunch = ((n * 1.4).tanh() * 0.55 + lp * 0.65) * noise_env;
                *out = attack * (p.sin() * sub_env * 0.65 + crunch);
            }
        }
        CueKind::ExplosionFar => {
            let mut lp1 = 0.0_f64;
            let mut lp2 = 0.0_f64;
            let mut p = 0.0_f64;
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let attack = (t / 0.025).min(1.0);
                let env = (-t * 3.4).exp();
                p += TAU * (68.0 - 24.0 * (t / dur_sec)) / sr;
                let n = rng.next_signed();
                lp1 = lp1 * 0.90 + n * 0.10;
                lp2 = lp2 * 0.88 + lp1 * 0.12;
                *out = attack * env * (p.sin() * 0.45 + lp2 * 1.35);
            }
        }
        CueKind::CiwsLoop100ms => {
            // Exact integer-cycle loop (`0.10s`): 5 pulses (`50 Hz`) + `1500 Hz` rotary whine.
            // Smooth raised-cosine pulse & boundary taper prevent loop-seam clicks.
            let mut lp = 0.0_f64;
            for (i, out) in raw.iter_mut().enumerate() {
                let norm = (i as f64) / (sample_count as f64);
                let pulse_phase = (norm * 5.0).fract();
                let pulse_env = (-pulse_phase * 5.5).exp() * (pulse_phase / 0.08).min(1.0);
                let buzz = (TAU * 150.0 * norm).sin() * 0.45 + (TAU * 1500.0 * norm).sin() * 0.25;
                let n = rng.next_signed();
                lp = lp * 0.65 + n * 0.35;
                let seam_taper = (norm / 0.03).min(1.0).min(((1.0 - norm) / 0.03).min(1.0));
                let raw_val = (buzz + (n - lp) * 0.65) * (0.35 + 0.65 * pulse_env) * seam_taper;
                *out = raw_val;
            }
        }
        CueKind::CiwsSpindownTail => {
            let mut p = 0.0_f64;
            let mut lp = 0.0_f64;
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let norm = t / dur_sec;
                let env = (t / 0.010).min(1.0) * (1.0 - norm).powf(1.25);
                let freq = 1_240.0 * (1.0 - 0.86 * norm) + 120.0;
                p += TAU * freq / sr;
                let n = rng.next_signed();
                lp = lp * 0.82 + n * 0.18;
                *out = (p.sin() * 0.55 + (p * 2.0).sin() * 0.2 + lp * 0.35) * env;
            }
        }
        CueKind::RicochetPing => {
            // Material-hit metallic FM ping (inspired by procedural impact resonance).
            let mut p1 = 0.0_f64;
            let mut p2 = 0.0_f64;
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let env = (t / 0.002).min(1.0) * (-t * 18.0).exp();
                let f1 = 2_950.0 - 880.0 * (t / dur_sec);
                let f2 = 4_180.0 - 1_100.0 * (t / dur_sec);
                p1 += TAU * f1 / sr;
                p2 += TAU * f2 / sr;
                let mod_sig = (p2.sin() * 0.85) * (-t * 24.0).exp();
                *out = (p1 + mod_sig).sin() * env;
            }
        }
        CueKind::EmpShockwave => {
            let mut p = 0.0_f64;
            let mut ring = 0.0_f64;
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let env = (t / 0.008).min(1.0) * (-t * 5.2).exp();
                let freq = 420.0 * (-t * 7.5).exp() + 34.0;
                p += TAU * freq / sr;
                ring += TAU * (840.0 * (-t * 4.0).exp() + 90.0) / sr;
                *out = (p.sin() * 0.65 + (p.sin() * ring.sin()) * 0.55) * env;
            }
        }
        CueKind::SuperweaponSiren => {
            let mut p = 0.0_f64;
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let norm = t / dur_sec;
                let env = (norm / 0.05).min(1.0) * ((1.0 - norm) / 0.08).min(1.0);
                let sweep = 0.5 - 0.5 * (TAU * 2.0 * norm).cos();
                let freq = 520.0 + 340.0 * sweep;
                p += TAU * freq / sr;
                let harm = (p * 2.0).sin() * 0.25 + (p * 3.0).sin() * 0.12;
                *out = ((p.sin() + harm) * 0.85).tanh() * env;
            }
        }
        CueKind::TacComSquelchChime => {
            let mut lp = 0.0_f64;
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let n = rng.next_signed();
                lp = lp * 0.60 + n * 0.40;
                let squelch = if t < 0.040 {
                    (n - lp) * (1.0 - t / 0.040) * 0.55
                } else {
                    0.0
                };
                let chime_t = (t - 0.030).max(0.0);
                let tone = if t >= 0.030 {
                    let f = if t < 0.125 { 880.0 } else { 1_320.0 };
                    let env = (chime_t / 0.006).min(1.0) * (-chime_t * 12.0).exp();
                    (TAU * f * t).sin() * env * 0.75
                } else {
                    0.0
                };
                *out = squelch + tone;
            }
        }
        CueKind::UnitBarkConfirm => {
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let norm = t / dur_sec;
                let click = if t < 0.015 {
                    rng.next_signed() * 0.45 * (1.0 - t / 0.015)
                } else {
                    0.0
                };
                let f = if t < 0.105 { 660.0 } else { 990.0 };
                let env = (norm / 0.06).min(1.0) * ((1.0 - norm) / 0.15).min(1.0);
                *out = click + ((TAU * f * t).sin() * 0.7 + (TAU * f * 1.5 * t).sin() * 0.2) * env;
            }
        }
        CueKind::SubCommanderTauntChime => {
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let norm = t / dur_sec;
                let env = (norm / 0.05).min(1.0) * ((1.0 - norm) / 0.15).min(1.0);
                let f = if t < 0.095 {
                    587.0
                } else if t < 0.190 {
                    784.0
                } else {
                    1_175.0
                };
                let sq = if t < 0.030 {
                    rng.next_signed() * 0.35
                } else {
                    0.0
                };
                *out = sq + ((TAU * f * t).sin() * 0.65 + (TAU * f * 2.0 * t).sin() * 0.2) * env;
            }
        }
        CueKind::VacuumDuckWhoosh => {
            let mut lp = 0.0_f64;
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let norm = t / dur_sec;
                let rev_env = norm.powf(2.2) * ((1.0 - norm) / 0.08).min(1.0);
                let sub = (TAU * (90.0 - 45.0 * norm) * t).sin();
                let n = rng.next_signed();
                lp = lp * 0.85 + n * 0.15;
                *out = (sub * 0.5 + (n - lp) * 0.7) * rev_env;
            }
        }
        CueKind::MusicPeaceLoop => {
            // Exact 2.0s integer-Hz seamless harmonic ambient pad.
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let lfo = 0.70 + 0.30 * (TAU * 0.5 * t).sin();
                let pad = (TAU * 110.0 * t).sin() * 0.40
                    + (TAU * 165.0 * t).sin() * 0.25
                    + (TAU * 220.0 * t).sin() * 0.20 * lfo
                    + (TAU * 277.0 * t).sin() * 0.12 * lfo
                    + (TAU * 330.0 * t).sin() * 0.10;
                *out = pad;
            }
        }
        CueKind::MusicTensionLoop => {
            // Exact 2.0s integer-Hz pulsing minor-2nd tactical tension loop.
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let pulse = 0.45 + 0.55 * (0.5 + 0.5 * (TAU * 2.0 * t).sin());
                let bass = (TAU * 55.0 * t).sin() * 0.48 + (TAU * 110.0 * t).sin() * 0.24;
                let tens = (TAU * 220.0 * t).sin() * 0.16 + (TAU * 233.0 * t).sin() * 0.16;
                *out = (bass * pulse) + tens;
            }
        }
        CueKind::MusicCombatLoop => {
            // Exact 2.0s integer-Hz driving combat ostinato.
            for (i, out) in raw.iter_mut().enumerate() {
                let t = (i as f64) / sr;
                let beat8 = (t * 4.0).fract();
                let kick_env = (-beat8 * 14.0).exp();
                let bass_freq = if (t * 2.0).fract() < 0.75 { 55.0 } else { 82.0 };
                let bass =
                    (TAU * bass_freq * t).sin() * 0.55 + (TAU * (bass_freq * 2.0) * t).sin() * 0.25;
                let stab_env = if (t * 4.0).fract() < 0.25 { 1.0 } else { 0.35 };
                let stab = ((TAU * 165.0 * t).sin() + (TAU * 247.0 * t).sin() * 0.6) * stab_env;
                let perc = if (t * 2.0).fract() > 0.5 && (t * 2.0).fract() < 0.58 {
                    rng.next_signed() * 0.28
                } else {
                    0.0
                };
                *out = bass * (0.45 + 0.55 * kick_env) + stab * 0.28 + perc;
            }
        }
    }

    // Apply micro fade-in/out on non-looping one-shots to prevent click artifacts.
    if !spec.looping && sample_count > 64 {
        let fade_in = (sample_count / 32).clamp(16, 88);
        let fade_out = (sample_count / 16).clamp(32, 220);
        for (i, sample) in raw.iter_mut().enumerate().take(fade_in) {
            *sample *= (i as f64) / (fade_in as f64);
        }
        for i in 0..fade_out {
            let idx = sample_count - 1 - i;
            raw[idx] *= (i as f64) / (fade_out as f64);
        }
    }

    let max_abs = raw
        .iter()
        .fold(0.0_f64, |acc, &v| acc.max(v.abs()))
        .max(1e-9);
    let scale = (spec.target_peak.clamp(0.1, 0.95) * 32_767.0) / max_abs;
    raw.into_iter()
        .map(|v| (v * scale).round().clamp(-32_767.0, 32_767.0) as i16)
        .collect()
}

/// Encodes mono `16-bit PCM` samples into a canonical RIFF `WAVE` container.
pub fn encode_pcm16_wav_mono(sample_rate: u32, samples: &[i16]) -> Vec<u8> {
    let data_bytes_len = (samples.len() * 2) as u32;
    let riff_chunk_size = 36_u32.saturating_add(data_bytes_len);
    let byte_rate = sample_rate.saturating_mul(2);

    let mut out = Vec::with_capacity(44 + data_bytes_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_chunk_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16_u32.to_le_bytes()); // PCM fmt chunk size
    out.extend_from_slice(&1_u16.to_le_bytes()); // AudioFormat = 1 (PCM)
    out.extend_from_slice(&1_u16.to_le_bytes()); // NumChannels = 1 (Mono)
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes()); // BlockAlign = 2
    out.extend_from_slice(&16_u16.to_le_bytes()); // BitsPerSample = 16
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes_len.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// Parses and validates a RIFF `WAVE` PCM16 byte slice, returning energy statistics.
pub fn decode_and_verify_pcm16_wav(bytes: &[u8]) -> Result<DecodedWavStats, String> {
    if bytes.len() < 44 {
        return Err("WAV shorter than 44-byte RIFF header".to_string());
    }
    if &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("missing RIFF/WAVE magic header".to_string());
    }

    let mut pos: usize = 12;
    let mut fmt_seen = false;
    let mut sample_rate = 0_u32;
    let mut channels = 0_u16;
    let mut bits_per_sample = 0_u16;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let chunk_id = &bytes[pos..pos + 4];
        let chunk_size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        pos += 8;
        if pos + chunk_size > bytes.len() {
            return Err("truncated RIFF subchunk".to_string());
        }
        let payload = &bytes[pos..pos + chunk_size];
        if chunk_id == b"fmt " {
            if payload.len() < 16 {
                return Err("truncated fmt chunk".to_string());
            }
            let audio_fmt = u16::from_le_bytes([payload[0], payload[1]]);
            if audio_fmt != 1 {
                return Err(format!("expected PCM AudioFormat=1, got {audio_fmt}"));
            }
            channels = u16::from_le_bytes([payload[2], payload[3]]);
            sample_rate = u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
            bits_per_sample = u16::from_le_bytes([payload[14], payload[15]]);
            fmt_seen = true;
        } else if chunk_id == b"data" {
            data_slice = Some(payload);
        }
        pos += chunk_size + (chunk_size & 1);
    }

    if !fmt_seen {
        return Err("missing fmt chunk in WAV".to_string());
    }
    let data = data_slice.ok_or_else(|| "missing data chunk in WAV".to_string())?;
    if channels != 1 || bits_per_sample != 16 || sample_rate != AUDIO_SAMPLE_RATE_HZ {
        return Err(format!(
            "unexpected WAV format: {channels}ch, {bits_per_sample}-bit, {sample_rate} Hz"
        ));
    }
    if data.is_empty() || (data.len() % 2) != 0 {
        return Err("WAV data chunk empty or odd byte length".to_string());
    }

    let sample_count = data.len() / 2;
    let mut sq_sum = 0.0_f64;
    let mut peak = 0.0_f64;
    for chunk in data.as_chunks::<2>().0 {
        let s = i16::from_le_bytes([chunk[0], chunk[1]]);
        let norm = f64::from(s) / 32_768.0;
        sq_sum += norm * norm;
        peak = peak.max(norm.abs());
    }
    let rms = (sq_sum / (sample_count as f64)).sqrt();

    Ok(DecodedWavStats {
        sample_rate,
        channels,
        bits_per_sample,
        sample_count,
        rms,
        peak,
    })
}

pub fn run_self_tests() -> Result<String, String> {
    let mut total_bytes: u64 = 0;
    for spec in CANONICAL_AUDIO_CUES {
        let samples = synthesize_cue_samples(spec);
        let wav = encode_pcm16_wav_mono(AUDIO_SAMPLE_RATE_HZ, &samples);
        let stats = decode_and_verify_pcm16_wav(&wav)?;
        if stats.rms < 0.01 || stats.peak < 0.05 {
            return Err(format!(
                "self-test cue '{}' silent (rms={:.4}, peak={:.4})",
                spec.id, stats.rms, stats.peak
            ));
        }
        // Determinism check: second synthesis must match byte-for-byte
        let wav2 = encode_pcm16_wav_mono(AUDIO_SAMPLE_RATE_HZ, &synthesize_cue_samples(spec));
        if wav != wav2 {
            return Err(format!("non-deterministic WAV synthesis for '{}'", spec.id));
        }
        total_bytes = total_bytes.saturating_add(wav.len() as u64);
    }
    if total_bytes >= MAX_AUDIO_BAKED_DIR_BYTES {
        return Err(format!(
            "self-test total wav bytes {total_bytes} >= {MAX_AUDIO_BAKED_DIR_BYTES}"
        ));
    }
    // Negative probe: reject corrupt header and silent WAV
    if decode_and_verify_pcm16_wav(b"NOT_A_WAV_HEADER_00000000000000000000000000000").is_ok() {
        return Err("failed to reject invalid RIFF header".to_string());
    }
    let silent = encode_pcm16_wav_mono(AUDIO_SAMPLE_RATE_HZ, &[0_i16; 1024]);
    let silent_stats = decode_and_verify_pcm16_wav(&silent)?;
    if silent_stats.rms >= 0.01 {
        return Err("silent probe unexpectedly reported non-zero RMS".to_string());
    }

    Ok(format!(
        "{} deterministic PCM16 WAV cues ({:.1} KiB < 800 KiB) + negative probes passed",
        CANONICAL_AUDIO_CUES.len(),
        (total_bytes as f64) / 1024.0
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_canonical_cues_have_valid_riff_headers_energy_and_under_budget() {
        let mut total_wav_bytes: u64 = 0;
        for spec in CANONICAL_AUDIO_CUES {
            let samples = synthesize_cue_samples(spec);
            let wav = encode_pcm16_wav_mono(AUDIO_SAMPLE_RATE_HZ, &samples);
            assert_eq!(&wav[0..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
            let stats = decode_and_verify_pcm16_wav(&wav).expect("valid PCM16 WAV");
            assert_eq!(stats.sample_rate, 22_050);
            assert_eq!(stats.channels, 1);
            assert_eq!(stats.bits_per_sample, 16);
            assert!(
                stats.rms > 0.02 && stats.peak > 0.15,
                "cue '{}' energy too low: rms={}, peak={}",
                spec.id,
                stats.rms,
                stats.peak
            );

            // Looping cues must have seamless phase/amplitude continuity across boundary
            if spec.looping {
                let first = samples[0] as i32;
                let last = samples[samples.len() - 1] as i32;
                assert!(
                    (first - last).abs() < 4_500,
                    "looping cue '{}' discontinuity across boundary: first={first}, last={last}",
                    spec.id
                );
            }

            total_wav_bytes += wav.len() as u64;
        }
        assert!(
            total_wav_bytes < MAX_AUDIO_BAKED_DIR_BYTES,
            "total WAV size {total_wav_bytes} exceeds 800 KiB"
        );
        assert!(total_wav_bytes < MAX_AUDIO_BAKED_HARD_LIMIT_BYTES);
    }

    #[test]
    fn ciws_and_artillery_whistle_durations_match_spec() {
        let ciws = CANONICAL_AUDIO_CUES
            .iter()
            .find(|c| c.id == "ciws_loop_100ms")
            .expect("ciws_loop_100ms");
        assert!(ciws.looping);
        assert_eq!(ciws.duration_ms, 100);
        let ciws_samples = synthesize_cue_samples(ciws);
        assert_eq!(ciws_samples.len(), 2_205);

        let whistle = CANONICAL_AUDIO_CUES
            .iter()
            .find(|c| c.id == "artillery_whistle_04s")
            .expect("artillery_whistle_04s");
        assert_eq!(whistle.duration_ms, 400);
        let whistle_samples = synthesize_cue_samples(whistle);
        assert_eq!(whistle_samples.len(), 8_820);
    }

    #[test]
    fn verify_audio_packs_dir_rejects_fake_ogg_stubs_and_excess_size() {
        let tmp = std::env::temp_dir().join("ih_audio_bake_test_dir");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).expect("mkdir tmp");

        // Write valid cues first
        for spec in CANONICAL_AUDIO_CUES {
            let wav = encode_pcm16_wav_mono(AUDIO_SAMPLE_RATE_HZ, &synthesize_cue_samples(spec));
            fs::write(tmp.join(format!("{}.wav", spec.id)), wav).expect("write wav");
        }
        let ok_bytes = verify_audio_packs_dir(&tmp).expect("valid dir");
        assert!(ok_bytes < MAX_AUDIO_BAKED_DIR_BYTES);

        // Inject fake empty .ogg stub -> must fail
        fs::write(tmp.join("fake_stub.ogg"), b"").expect("write ogg stub");
        let err = verify_audio_packs_dir(&tmp).expect_err("must reject .ogg stub");
        assert!(err.contains(".ogg"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
