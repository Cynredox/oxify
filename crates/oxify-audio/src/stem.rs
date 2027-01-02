// SPDX-License-Identifier: LicenseRef-Oxify-Stem-Attribution
// Copyright (c) 2027 Dhia / Cynredox (Oxify).
// Forks/modifications allowed; stripping this notice or rebranding as original work is prohibited (see LICENSE-STEM).

//! Real-time 4-stem mixer, varispeed, reverse, loop, and FX state + DSP for Oxify Stem.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, OnceLock};

/// The four stems of the Oxify Stem player, matching the 4 radial LED sliders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StemKind {
    Vocals = 0,
    Drums = 1,
    Bass = 2,
    Other = 3,
}

impl StemKind {
    pub const ALL: [Self; 4] = [Self::Vocals, Self::Drums, Self::Bass, Self::Other];

    pub fn label(self) -> &'static str {
        match self {
            Self::Vocals => "Vocals",
            Self::Drums => "Drums",
            Self::Bass => "Bass",
            Self::Other => "Instruments",
        }
    }
}

/// Live FX mode on the Oxify Stem player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StemFx {
    #[default]
    None = 0,
    Filter = 1,
    Echo = 2,
    Reverb = 3,
    Flanger = 4,
}

impl StemFx {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Filter,
            2 => Self::Echo,
            3 => Self::Reverb,
            4 => Self::Flanger,
            _ => Self::None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::None => Self::Filter,
            Self::Filter => Self::Echo,
            Self::Echo => Self::Reverb,
            Self::Reverb => Self::Flanger,
            Self::Flanger => Self::None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Off",
            Self::Filter => "Underwater",
            Self::Echo => "Echo",
            Self::Reverb => "Dreamy",
            Self::Flanger => "Spacey",
        }
    }
}

/// One-tap remix moods for everyday listeners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StemPreset {
    Original,
    SlowedReverb,
    LoFi,
    Nightcore,
    Dreamy,
    Underwater,
    Karaoke,
    Acapella,
    BassHead,
    Club,
}

impl StemPreset {
    pub const ALL: [Self; 10] = [
        Self::Original,
        Self::SlowedReverb,
        Self::LoFi,
        Self::Nightcore,
        Self::Dreamy,
        Self::Underwater,
        Self::Karaoke,
        Self::Acapella,
        Self::BassHead,
        Self::Club,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::SlowedReverb => "Slowed + Reverb",
            Self::LoFi => "Lo-Fi",
            Self::Nightcore => "Nightcore",
            Self::Dreamy => "Dreamy",
            Self::Underwater => "Underwater",
            Self::Karaoke => "Karaoke",
            Self::Acapella => "Acapella",
            Self::BassHead => "Bass Head",
            Self::Club => "Club",
        }
    }

    pub fn apply(self, state: &mut StemState) {
        let loop_state = state.loop_state;
        state.reset();
        state.loop_state = loop_state;
        match self {
            Self::Original => {}
            Self::SlowedReverb => {
                state.speed = 0.83;
                state.fx = StemFx::Reverb;
                state.fx_amount = 0.45;
            }
            Self::LoFi => {
                state.speed = 0.92;
                state.fx = StemFx::Filter;
                state.fx_amount = 0.25;
            }
            Self::Nightcore => {
                state.speed = 1.22;
            }
            Self::Dreamy => {
                state.fx = StemFx::Reverb;
                state.fx_amount = 0.55;
            }
            Self::Underwater => {
                state.fx = StemFx::Filter;
                state.fx_amount = 0.78;
            }
            Self::Karaoke => {
                state.muted[StemKind::Vocals as usize] = true;
            }
            Self::Acapella => {
                state.solo = Some(StemKind::Vocals);
            }
            Self::BassHead => {
                state.levels = [0.80, 0.95, 1.0, 0.80];
            }
            Self::Club => {
                state.levels = [0.85, 1.0, 1.0, 0.85];
                state.fx = StemFx::Echo;
                state.fx_amount = 0.25;
            }
        }
    }

    pub fn is_active(self, state: &StemState) -> bool {
        let mut expected = StemState::default();
        expected.loop_state = state.loop_state;
        self.apply(&mut expected);
        state.levels == expected.levels
            && state.muted == expected.muted
            && state.solo == expected.solo
            && (state.speed - expected.speed).abs() < 0.01
            && state.reverse == expected.reverse
            && state.fx == expected.fx
            && (state.fx == StemFx::None || (state.fx_amount - expected.fx_amount).abs() < 0.02)
    }
}

/// Loop state for the Oxify Stem player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StemLoop {
    pub active: bool,
    pub start_ms: u64,
    pub end_ms: u64,
}

/// Complete state of the 1:1 Oxify Stem hardware replica.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StemState {
    /// Gain for each stem in `0.0..=1.0` (Vocals, Drums, Bass, Other).
    pub levels: [f32; 4],
    /// Muted flags for each stem.
    pub muted: [bool; 4],
    /// Soloed stem, if any.
    pub solo: Option<StemKind>,
    /// Varispeed multiplier (`0.5..=2.0`, default `1.0`).
    pub speed: f32,
    /// Reverse playback toggle.
    pub reverse: bool,
    /// Active FX mode.
    pub fx: StemFx,
    /// FX intensity (`0.0..=1.0`).
    pub fx_amount: f32,
    /// Loop region.
    pub loop_state: StemLoop,
}

impl Default for StemState {
    fn default() -> Self {
        Self {
            levels: [1.0, 1.0, 1.0, 1.0],
            muted: [false; 4],
            solo: None,
            speed: 1.0,
            reverse: false,
            fx: StemFx::None,
            fx_amount: 0.5,
            loop_state: StemLoop::default(),
        }
    }
}

impl StemState {
    /// Effective linear gain for `stem` after mute and solo.
    pub fn effective_gain(&self, stem: StemKind) -> f32 {
        let idx = stem as usize;
        if let Some(solo) = self.solo {
            if solo != stem {
                return 0.0;
            }
        }
        if self.muted[idx] {
            0.0
        } else {
            self.levels[idx].clamp(0.0, 1.0)
        }
    }

    /// Toggle solo for `stem`; tapping the already-soloed stem clears solo.
    pub fn toggle_solo(&mut self, stem: StemKind) {
        if self.solo == Some(stem) {
            self.solo = None;
        } else {
            self.solo = Some(stem);
        }
    }

    /// Toggle mute for `stem`.
    pub fn toggle_mute(&mut self, stem: StemKind) {
        let idx = stem as usize;
        self.muted[idx] = !self.muted[idx];
    }

    /// Reset all 4 stems, speed, reverse, FX, and loop to defaults.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Pre-separated 4-stem stereo PCM buffers produced by HTDemucs ONNX inference.
#[derive(Clone, Debug)]
pub struct SeparatedStems {
    pub track_uri: String,
    pub sample_rate: u32,
    /// Interleaved stereo PCM for `[Vocals, Drums, Bass, Other]`.
    pub stems: [Vec<f32>; 4],
}

impl SeparatedStems {
    /// Computes normalized `0.0..=1.0` waveform peaks across `bins` for the song bar.
    pub fn overview_peaks(&self, bins: usize) -> Vec<f32> {
        let bins = bins.max(1);
        let total_frames = self.stems[0].len() / 2;
        if total_frames == 0 {
            return vec![0.2; bins];
        }
        let mut peaks = vec![0.0f32; bins];
        let mut max_p = 1e-4f32;
        for (b, slot) in peaks.iter_mut().enumerate() {
            let start = b * total_frames / bins;
            let end = ((b + 1) * total_frames / bins).max(start + 1).min(total_frames);
            let step = ((end - start) / 48).max(1);
            let mut p = 0.0f32;
            let mut f = start;
            while f < end {
                let i = f * 2;
                let sum = (self.stems[0][i] + self.stems[1][i] + self.stems[2][i] + self.stems[3][i]).abs();
                if sum > p {
                    p = sum;
                }
                f += step;
            }
            *slot = p;
            if p > max_p {
                max_p = p;
            }
        }
        for p in &mut peaks {
            *p = (*p / max_p).powf(0.75).clamp(0.08, 1.0);
        }
        peaks
    }

    /// Renders the full track offline with the current stem mix, BassBoost, speed, reverse, and FX.
    pub fn render_remix(&self, state: &StemState, bass_boost_strength: f32) -> Vec<f32> {
        let total_frames = self.stems[0].len() / 2;
        if total_frames == 0 {
            return Vec::new();
        }
        let sr = self.sample_rate.max(8000) as f32;
        let speed = (state.speed as f64).clamp(0.5, 2.0);
        let out_frames = ((total_frames as f64) / speed).ceil() as usize;
        let gains = [
            state.effective_gain(StemKind::Vocals),
            state.effective_gain(StemKind::Drums),
            state.effective_gain(StemKind::Bass),
            state.effective_gain(StemKind::Other),
        ];
        let mut bass_boost = [BassBoost::new(sr); 2];
        let mut svf = [DjSvf::default(); 2];
        let echo_frames = (sr * 0.48) as usize;
        let mut echo_buf = vec![0.0f32; echo_frames.max(1) * 2];
        let mut echo_pos_l = 0usize;
        let mut echo_pos_r = (sr * 0.32) as usize % echo_frames.max(1);
        let mut reverb = DjReverb::new(sr);
        let flanger_frames = (sr * 0.012) as usize;
        let mut flanger_buf = vec![0.0f32; flanger_frames.max(1) * 2];
        let mut flanger_pos = 0usize;
        let mut flanger_phase = 0.0f32;
        let amt = state.fx_amount.clamp(0.0, 1.0);

        let mut out = vec![0.0f32; out_frames * 2];
        for n in 0..out_frames {
            let src_pos = if state.reverse {
                (total_frames - 1) as f64 - (n as f64 * speed)
            } else {
                n as f64 * speed
            };
            let mut frame = [0.0f32; 2];
            StemRuntime::sample_sep_stems(
                self,
                src_pos,
                gains,
                2,
                &mut bass_boost,
                bass_boost_strength.clamp(0.0, 1.0),
                &mut frame,
            );
            match state.fx {
                StemFx::None => {}
                StemFx::Filter => {
                    if amt > 0.02 {
                        let cutoff = 12_000.0 * (220.0f32 / 12_000.0).powf(amt);
                        let blend = (amt / 0.15).clamp(0.0, 1.0);
                        for c in 0..2 {
                            let filtered = svf[c].process(frame[c], cutoff, 1.25, sr, false);
                            frame[c] = frame[c] * (1.0 - blend) + filtered * blend;
                        }
                    }
                }
                StemFx::Echo => {
                    let echo_len = echo_buf.len() / 2;
                    let wet = (0.15 + amt * 0.70).clamp(0.0, 0.85);
                    let fb = (0.20 + amt * 0.58).clamp(0.0, 0.78);
                    let dl = echo_buf[echo_pos_l * 2];
                    let dr = echo_buf[echo_pos_r * 2 + 1];
                    echo_buf[echo_pos_l * 2] = (frame[0] + dr * fb).clamp(-1.5, 1.5);
                    echo_buf[echo_pos_r * 2 + 1] = (frame[1] + dl * fb).clamp(-1.5, 1.5);
                    frame[0] += dl * wet;
                    frame[1] += dr * wet;
                    echo_pos_l = (echo_pos_l + 1) % echo_len;
                    echo_pos_r = (echo_pos_r + 1) % echo_len;
                }
                StemFx::Reverb => {
                    let wet = (0.08 + amt * 0.60).clamp(0.0, 0.68);
                    for c in 0..2 {
                        let r = reverb.run(c, frame[c]);
                        frame[c] = frame[c] * (1.0 - wet * 0.35) + r * wet;
                    }
                }
                StemFx::Flanger => {
                    let flen = flanger_buf.len() / 2;
                    let lfo = 0.5 + 0.5 * (2.0 * std::f32::consts::PI * flanger_phase).sin();
                    flanger_phase = (flanger_phase + 0.35 / sr).fract();
                    let delay_samps = (0.0004 + lfo * 0.0041) * sr;
                    let mix = (0.20 + amt * 0.65).clamp(0.0, 0.85);
                    for c in 0..2 {
                        let read_f = (flanger_pos as f32 + flen as f32 - delay_samps) % flen as f32;
                        let i0 = read_f.floor() as usize % flen;
                        let i1 = (i0 + 1) % flen;
                        let frac = read_f - read_f.floor();
                        let d0 = flanger_buf[i0 * 2 + c];
                        let d1 = flanger_buf[i1 * 2 + c];
                        let delayed = d0 + (d1 - d0) * frac;
                        let in_s = frame[c];
                        flanger_buf[flanger_pos * 2 + c] = (in_s + delayed * 0.52).clamp(-1.5, 1.5);
                        frame[c] = in_s * (1.0 - mix * 0.5) + delayed * mix;
                    }
                    flanger_pos = (flanger_pos + 1) % flen;
                }
            }
            out[n * 2] = frame[0].clamp(-1.0, 1.0);
            out[n * 2 + 1] = frame[1].clamp(-1.0, 1.0);
        }
        out
    }
}

/// Lock-free shared stem parameters read by the `cpal` audio callback.
pub struct StemShared {
    gains: [AtomicU32; 4],
    meters: [AtomicU32; 4],
    reverse: AtomicBool,
    fx: AtomicU8,
    fx_amount: AtomicU32,
    loop_active: AtomicBool,
    loop_start_ms: std::sync::atomic::AtomicU64,
    loop_end_ms: std::sync::atomic::AtomicU64,
    position_frame: std::sync::atomic::AtomicU64,
    /// Strength of [`BassBoost`] as `f32` bits, 0 when off.
    bass_boost: AtomicU32,
    /// How much of it went into the latest frame.
    bass_boost_active: AtomicU32,
    separated: std::sync::RwLock<Option<Arc<SeparatedStems>>>,
}

impl StemShared {
    pub fn new() -> Self {
        Self {
            gains: [
                AtomicU32::new(1.0f32.to_bits()),
                AtomicU32::new(1.0f32.to_bits()),
                AtomicU32::new(1.0f32.to_bits()),
                AtomicU32::new(1.0f32.to_bits()),
            ],
            meters: [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)],
            reverse: AtomicBool::new(false),
            fx: AtomicU8::new(0),
            fx_amount: AtomicU32::new(0.5f32.to_bits()),
            loop_active: AtomicBool::new(false),
            loop_start_ms: std::sync::atomic::AtomicU64::new(0),
            loop_end_ms: std::sync::atomic::AtomicU64::new(0),
            position_frame: std::sync::atomic::AtomicU64::new(0),
            bass_boost: AtomicU32::new(0.6f32.to_bits()),
            bass_boost_active: AtomicU32::new(0),
            separated: std::sync::RwLock::new(None),
        }
    }

    pub fn set_position_frame(&self, frame: u64) {
        self.position_frame.store(frame, Ordering::Relaxed);
    }

    /// Sets the bass boost, `0.0..=1.0`. Apart from [`StemState`] so that Reset keeps it.
    pub fn set_bass_boost(&self, strength: f32) {
        self.bass_boost.store(strength.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    /// How much boost the audio being played is getting right now.
    pub fn bass_boost_active(&self) -> f32 {
        f32::from_bits(self.bass_boost_active.load(Ordering::Relaxed))
    }

    /// Real-time `0.0..=1.0` activity meter for each stem (`[Vocals, Drums, Bass, Instruments]`).
    pub fn stem_meters(&self) -> [f32; 4] {
        [
            f32::from_bits(self.meters[0].load(Ordering::Relaxed)),
            f32::from_bits(self.meters[1].load(Ordering::Relaxed)),
            f32::from_bits(self.meters[2].load(Ordering::Relaxed)),
            f32::from_bits(self.meters[3].load(Ordering::Relaxed)),
        ]
    }

    pub fn set_separated(&self, stems: Option<SeparatedStems>) {
        if let Ok(mut guard) = self.separated.write() {
            *guard = stems.map(Arc::new);
        }
    }

    pub fn separated(&self) -> Option<Arc<SeparatedStems>> {
        self.separated.read().ok().and_then(|g| g.clone())
    }

    pub fn global() -> &'static Arc<Self> {
        static GLOBAL: OnceLock<Arc<StemShared>> = OnceLock::new();
        GLOBAL.get_or_init(|| Arc::new(Self::new()))
    }

    pub fn set(&self, state: &StemState) {
        for stem in StemKind::ALL {
            let g = state.effective_gain(stem);
            self.gains[stem as usize].store(g.to_bits(), Ordering::Relaxed);
        }
        self.reverse.store(state.reverse, Ordering::Relaxed);
        self.fx.store(state.fx as u8, Ordering::Relaxed);
        self.fx_amount.store(state.fx_amount.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        self.loop_active.store(state.loop_state.active, Ordering::Relaxed);
        self.loop_start_ms.store(state.loop_state.start_ms, Ordering::Relaxed);
        self.loop_end_ms.store(state.loop_state.end_ms, Ordering::Relaxed);
    }

    #[inline]
    fn snapshot(&self) -> ([f32; 4], bool, StemFx, f32, bool, u64, u64) {
        let gains = [
            f32::from_bits(self.gains[0].load(Ordering::Relaxed)),
            f32::from_bits(self.gains[1].load(Ordering::Relaxed)),
            f32::from_bits(self.gains[2].load(Ordering::Relaxed)),
            f32::from_bits(self.gains[3].load(Ordering::Relaxed)),
        ];
        let rev = self.reverse.load(Ordering::Relaxed);
        let fx = StemFx::from_u8(self.fx.load(Ordering::Relaxed));
        let amt = f32::from_bits(self.fx_amount.load(Ordering::Relaxed));
        let loop_active = self.loop_active.load(Ordering::Relaxed);
        let loop_start = self.loop_start_ms.load(Ordering::Relaxed);
        let loop_end = self.loop_end_ms.load(Ordering::Relaxed);
        (gains, rev, fx, amt, loop_active, loop_start, loop_end)
    }
}

/// Second-order Butterworth section.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn new(sample_rate: f32, hz: f32, highpass: bool) -> Self {
        let w = 2.0 * std::f32::consts::PI * hz / sample_rate;
        let (sin, cos) = w.sin_cos();
        let alpha = sin * std::f32::consts::FRAC_1_SQRT_2;
        let a0 = 1.0 + alpha;
        let edge = (if highpass { 1.0 + cos } else { 1.0 - cos }) / 2.0;
        let middle = if highpass { -(1.0 + cos) } else { 1.0 - cos };
        Self {
            b0: edge / a0,
            b1: middle / a0,
            b2: edge / a0,
            a1: -2.0 * cos / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Makes a bass stem easier to hear on its own: lifts the part of it that small speakers
/// can play and takes some of the deepest part away to make room. Only filters and a
/// limiter, so no pitch is added that the stem does not have.
#[derive(Clone, Copy)]
struct BassBoost {
    sub: Biquad,
    presence: [Biquad; 2],
    /// Gain of the limiter, and how fast it comes back.
    limit: f32,
    recover: f32,
    /// Samples the gain stays down after a peak, longer than one cycle of deep bass, so the
    /// limiter does not reshape the wave.
    hold: u32,
    hold_for: u32,
    /// Recent peak of the bass and of everything else that is playing.
    peak: f32,
    fall: f32,
    others: f32,
    others_fall: f32,
    /// How much the bass needs help right now, `0.0..=1.0`, eased to avoid clicks.
    need: f32,
    ease: f32,
}

impl BassBoost {
    fn new(sample_rate: f32) -> Self {
        Self {
            sub: Biquad::new(sample_rate, 60.0, false),
            presence: [
                Biquad::new(sample_rate, 80.0, true),
                Biquad::new(sample_rate, 600.0, false),
            ],
            limit: 1.0,
            hold: 0,
            hold_for: (0.04 * sample_rate) as u32,
            recover: 1.0 - (-1.0 / (0.25 * sample_rate)).exp(),
            peak: 0.0,
            fall: (-1.0 / (0.1 * sample_rate)).exp(),
            others: 0.0,
            others_fall: (-1.0 / (0.4 * sample_rate)).exp(),
            need: 0.0,
            ease: 1.0 - (-1.0 / (0.08 * sample_rate)).exp(),
        }
    }

    /// `bass` is the bass after its slider, `others` the rest of the mix after theirs.
    /// Returns the bass to play and how much boost went into it. Nothing is changed when
    /// `strength` is 0. Half of it always applies, the rest comes in as the bass is left
    /// more on its own.
    #[inline]
    fn run(&mut self, bass: f32, others: f32, strength: f32) -> (f32, f32) {
        let sub = self.sub.run(bass);
        let above = self.presence[0].run(bass);
        let presence = self.presence[1].run(above);
        self.peak = bass.abs().max(self.peak * self.fall);
        self.others = others.abs().max(self.others * self.others_fall);
        // Near silence there is no bass to help.
        let target = if self.peak < 0.005 { 0.0 } else { (1.0 - self.others / self.peak).clamp(0.0, 1.0) };
        self.need += self.ease * (target - self.need);
        let amount = strength * (0.5 + 0.5 * self.need);
        if amount <= 0.0 {
            self.limit = 1.0;
            return (bass, 0.0);
        }
        let lifted = bass - 0.5 * amount * sub + 2.5 * amount * presence;
        let over = lifted.abs();
        if over * self.limit > 0.98 {
            self.limit = (0.98 / over).min(self.limit);
            self.hold = self.hold_for;
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            self.limit += self.recover * (1.0 - self.limit);
        }
        (lifted * self.limit, amount)
    }
}

/// Two-pole State-Variable Filter (LPF / HPF) with smooth resonance and bipolar DJ sweep.
#[derive(Clone, Copy, Default)]
struct DjSvf {
    ic1eq: f32,
    ic2eq: f32,
}

impl DjSvf {
    #[inline]
    fn process(&mut self, x: f32, cutoff_hz: f32, q: f32, sample_rate: f32, highpass: bool) -> f32 {
        let g = (std::f32::consts::PI * (cutoff_hz / sample_rate).clamp(0.0005, 0.45)).tan();
        let k = 1.0 / q.max(0.5);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = x - self.ic2eq;
        let v1 = a1 * self.ic1eq + a2 * v3;
        let v2 = self.ic2eq + a2 * self.ic1eq + a3 * v3;
        self.ic1eq = 2.0 * v1 - self.ic1eq;
        self.ic2eq = 2.0 * v2 - self.ic2eq;
        if highpass {
            (x - k * v1 - v2).clamp(-2.0, 2.0)
        } else {
            v2.clamp(-2.0, 2.0)
        }
    }
}

/// Damped feedback comb filter for stereo Schroeder reverb.
struct Comb {
    buf: Vec<f32>,
    pos: usize,
    damp_z: f32,
}

impl Comb {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], pos: 0, damp_z: 0.0 }
    }

    #[inline]
    fn run(&mut self, x: f32, feedback: f32, damp: f32) -> f32 {
        let out = self.buf[self.pos];
        self.damp_z = out * (1.0 - damp) + self.damp_z * damp;
        self.buf[self.pos] = (x + self.damp_z * feedback).clamp(-2.0, 2.0);
        self.pos = (self.pos + 1) % self.buf.len();
        out
    }
}

/// Schroeder allpass diffuser.
struct Allpass {
    buf: Vec<f32>,
    pos: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], pos: 0 }
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let buf_out = self.buf[self.pos];
        let out = -x + buf_out;
        self.buf[self.pos] = (x + buf_out * 0.5).clamp(-2.0, 2.0);
        self.pos = (self.pos + 1) % self.buf.len();
        out
    }
}

/// Stereo Freeverb-style hall reverb (28 ms pre-delay + input warmth LPF + 8 damped combs + 4 allpasses per channel).
struct DjReverb {
    predelay: [Vec<f32>; 2],
    predelay_pos: [usize; 2],
    in_lp: [f32; 2],
    in_lp_a: f32,
    combs: [[Comb; 8]; 2],
    allpasses: [[Allpass; 4]; 2],
}

impl DjReverb {
    fn new(sr: f32) -> Self {
        let scale = sr / 44_100.0;
        let len = |n: usize, off: usize| ((n + off) as f32 * scale).round() as usize;
        let predelay_len = (sr * 0.028).round().max(1.0) as usize;
        let in_lp_a = 1.0 - (-2.0 * std::f32::consts::PI * 7500.0 / sr).exp();
        let make_combs = |off: usize| [
            Comb::new(len(1116, off)),
            Comb::new(len(1188, off)),
            Comb::new(len(1277, off)),
            Comb::new(len(1356, off)),
            Comb::new(len(1422, off)),
            Comb::new(len(1491, off)),
            Comb::new(len(1557, off)),
            Comb::new(len(1617, off)),
        ];
        let make_allpasses = |off: usize| [
            Allpass::new(len(556, off)),
            Allpass::new(len(441, off)),
            Allpass::new(len(341, off)),
            Allpass::new(len(225, off)),
        ];
        Self {
            predelay: [vec![0.0; predelay_len], vec![0.0; predelay_len]],
            predelay_pos: [0; 2],
            in_lp: [0.0; 2],
            in_lp_a,
            combs: [make_combs(0), make_combs(23)],
            allpasses: [make_allpasses(0), make_allpasses(23)],
        }
    }

    #[inline]
    fn run(&mut self, c: usize, x: f32) -> f32 {
        let ch = c.min(1);
        // 28 ms pre-delay keeps dry vocals & drums punchy before the hall bloom
        let p_len = self.predelay[ch].len();
        let p_pos = self.predelay_pos[ch];
        let delayed = self.predelay[ch][p_pos];
        self.predelay[ch][p_pos] = x;
        self.predelay_pos[ch] = (p_pos + 1) % p_len;

        // Warm input low-pass prevents brittle sibilance from ringing in the tank
        self.in_lp[ch] += self.in_lp_a * (delayed - self.in_lp[ch]);
        let drive = self.in_lp[ch] * 0.14;

        let mut sum = 0.0f32;
        for comb in &mut self.combs[ch] {
            sum += comb.run(drive, 0.84, 0.46);
        }
        for ap in &mut self.allpasses[ch] {
            sum = ap.run(sum);
        }
        sum
    }
}

/// Real-time 4-band + Mid/Side stem splitter, sample-accurate DJ Loop/Reverse deck, and DJ FX rack.
pub struct StemRuntime {
    shared: Arc<StemShared>,
    channels: usize,
    out_rate: f32,
    // One-pole crossover coefficients (4-band fallback)
    lp_bass_a: f32,
    lp_mid_a: f32,
    // Filter states per channel (up to 2)
    bass_z: [f32; 2],
    mid_z: [f32; 2],
    bass_boost: [BassBoost; 2],
    // Sample-accurate DJ deck playhead for separated stems (loop & reverse)
    deck_head: f64,
    deck_active: bool,
    was_reverse: bool,
    was_loop: bool,
    prev_loop_bounds: (u64, u64),
    xfade_rem: usize,
    xfade_len: usize,
    xfade_from: [f32; 2],
    // Fallback reverse ring buffer (4 seconds stereo) when separated stems are unavailable
    rev_buf: Vec<f32>,
    rev_write: usize,
    rev_read: usize,
    // DJ FX processors
    svf: [DjSvf; 2],
    fx_amt_smooth: f32,
    smooth_gains: [f32; 4],
    meter_env: [f32; 4],
    meter_tick: u32,
    echo_buf: Vec<f32>,
    echo_pos_l: usize,
    echo_pos_r: usize,
    reverb: DjReverb,
    flanger_buf: Vec<f32>,
    flanger_pos: usize,
    flanger_phase: f32,
}

impl StemRuntime {
    pub fn new(sample_rate: f32, channels: usize) -> Self {
        Self::with_shared(StemShared::global().clone(), sample_rate, channels)
    }

    fn with_shared(shared: Arc<StemShared>, sample_rate: f32, channels: usize) -> Self {
        let sr = sample_rate.max(8000.0);
        let ch = channels.clamp(1, 2);
        let coeff = |hz: f32| 1.0 - (-2.0 * std::f32::consts::PI * hz / sr).exp();
        let echo_frames = (sr * 0.48) as usize;
        let rev_frames = (sr * 4.0) as usize;
        let flanger_frames = (sr * 0.012) as usize;
        let xfade_len = (sr * 0.006).round() as usize;
        Self {
            shared,
            channels: ch,
            out_rate: sr,
            lp_bass_a: coeff(220.0),
            lp_mid_a: coeff(4200.0),
            bass_z: [0.0; 2],
            mid_z: [0.0; 2],
            bass_boost: [BassBoost::new(sr); 2],
            deck_head: 0.0,
            deck_active: false,
            was_reverse: false,
            was_loop: false,
            prev_loop_bounds: (0, 0),
            xfade_rem: 0,
            xfade_len: xfade_len.max(1),
            xfade_from: [0.0; 2],
            rev_buf: vec![0.0; rev_frames.max(1) * ch],
            rev_write: 0,
            rev_read: 0,
            svf: [DjSvf::default(); 2],
            fx_amt_smooth: 0.5,
            smooth_gains: [1.0; 4],
            meter_env: [0.0; 4],
            meter_tick: 0,
            echo_buf: vec![0.0; echo_frames.max(1) * ch],
            echo_pos_l: 0,
            echo_pos_r: (sr * 0.32) as usize % echo_frames.max(1),
            reverb: DjReverb::new(sr),
            flanger_buf: vec![0.0; flanger_frames.max(1) * ch],
            flanger_pos: 0,
            flanger_phase: 0.0,
        }
    }

    #[inline]
    fn sample_sep_stems(
        sep: &SeparatedStems,
        frame_pos: f64,
        gains: [f32; 4],
        ch: usize,
        bass_boost: &mut [BassBoost; 2],
        strength: f32,
        out: &mut [f32],
    ) -> (bool, f32) {
        let total_frames = sep.stems[0].len() / 2;
        if total_frames == 0 {
            return (false, 0.0);
        }
        let clamped = frame_pos.clamp(0.0, (total_frames - 1) as f64);
        let f0 = clamped.floor() as usize;
        let f1 = (f0 + 1).min(total_frames - 1);
        let frac = (clamped - f0 as f64) as f32;
        let [g_v, g_d, g_b, g_o] = gains;
        let mut active = 0.0f32;
        for c in 0..ch {
            let i0 = f0 * 2 + c;
            let i1 = f1 * 2 + c;
            let lerp = |s: &[f32]| s[i0] + (s[i1] - s[i0]) * frac;
            let others = lerp(&sep.stems[0]) * g_v + lerp(&sep.stems[1]) * g_d + lerp(&sep.stems[3]) * g_o;
            let bass_raw = lerp(&sep.stems[2]) * g_b;
            let (bass, amount) = bass_boost[c].run(bass_raw, others, strength);
            active = active.max(amount);
            out[c] = others + bass;
        }
        (true, active)
    }

    /// Processes one interleaved audio frame (1 or 2 channels) in real time.
    #[inline]
    pub fn frame(&mut self, samples: &mut [f32]) {
        let (target_gains, reverse, fx, fx_amt, loop_active, loop_start_ms, loop_end_ms) = self.shared.snapshot();
        let ch = self.channels.min(samples.len());
        if ch == 0 {
            return;
        }
        // Smooth stem gains (~30ms slew) so mood switches & mutes never click
        for i in 0..4 {
            self.smooth_gains[i] += 0.004 * (target_gains[i] - self.smooth_gains[i]);
            if (self.smooth_gains[i] - target_gains[i]).abs() < 1e-4 {
                self.smooth_gains[i] = target_gains[i];
            }
        }
        let gains = self.smooth_gains;
        let strength = f32::from_bits(self.shared.bass_boost.load(Ordering::Relaxed));
        let prev_out = [samples[0], if ch > 1 { samples[1] } else { samples[0] }];

        // 1. Neural separated stems with sample-accurate DJ Loop & Reverse deck, or 4-band fallback
        let pos = self.shared.position_frame.load(Ordering::Relaxed) as usize;
        let sep_opt = self.shared.separated();
        let stems_mixed = gains.iter().any(|&g| g < 0.999) || target_gains.iter().any(|&g| g < 0.999);
        let need_mix = stems_mixed || reverse || loop_active;

        // Update live stem activity meters for audio-reactive UI glow
        if let Some(sep) = sep_opt.as_ref() {
            let total_frames = sep.stems[0].len() / 2;
            if total_frames > 0 {
                let src_f = if self.deck_active {
                    self.deck_head.clamp(0.0, (total_frames - 1) as f64) as usize
                } else {
                    (((pos as f64 * sep.sample_rate.max(1) as f64) / self.out_rate as f64) as usize).min(total_frames - 1)
                };
                let idx = src_f * 2;
                for s in 0..4 {
                    let level = (sep.stems[s][idx].abs().max(sep.stems[s][idx + 1].abs()) * gains[s]).clamp(0.0, 1.0);
                    if level > self.meter_env[s] {
                        self.meter_env[s] += 0.25 * (level - self.meter_env[s]);
                    } else {
                        self.meter_env[s] *= 0.9993;
                    }
                }
                self.meter_tick = self.meter_tick.wrapping_add(1);
                if self.meter_tick & 63 == 0 {
                    for s in 0..4 {
                        self.shared.meters[s].store(self.meter_env[s].to_bits(), Ordering::Relaxed);
                    }
                }
            }
        }

        let used_neural = if need_mix {
            if let Some(sep) = sep_opt.as_ref() {
                let sep_sr = sep.sample_rate.max(1) as f64;
                let total_frames = sep.stems[0].len() / 2;
                let src_frame = (pos as f64 * sep_sr) / self.out_rate as f64;
                let step = sep_sr / self.out_rate as f64;

                let loop_valid = loop_active && loop_end_ms > loop_start_ms && total_frames > 0;
                let (loop_s, loop_e) = if loop_valid {
                    let s = ((loop_start_ms as f64 * sep_sr) / 1000.0).clamp(0.0, (total_frames - 1) as f64);
                    let e = ((loop_end_ms as f64 * sep_sr) / 1000.0).clamp(s + 64.0, total_frames as f64);
                    (s, e)
                } else {
                    (0.0, total_frames as f64)
                };

                let deck_engaged = reverse || loop_valid;
                if deck_engaged {
                    if !self.deck_active
                        || (!self.was_reverse && reverse)
                        || (!self.was_loop && loop_valid)
                        || (loop_valid && self.prev_loop_bounds != (loop_start_ms, loop_end_ms))
                    {
                        self.xfade_from = prev_out;
                        self.xfade_rem = self.xfade_len;
                        if !self.deck_active {
                            self.deck_head = if loop_valid {
                                src_frame.clamp(loop_s, loop_e - 1.0)
                            } else {
                                src_frame.clamp(0.0, total_frames.saturating_sub(1) as f64)
                            };
                        } else if loop_valid && (!self.was_loop || self.prev_loop_bounds != (loop_start_ms, loop_end_ms)) {
                            self.deck_head = self.deck_head.clamp(loop_s, loop_e - 1.0);
                        }
                    }
                    self.deck_active = true;
                    let (ok, active) = Self::sample_sep_stems(
                        sep,
                        self.deck_head,
                        gains,
                        ch,
                        &mut self.bass_boost,
                        strength,
                        samples,
                    );
                    if reverse {
                        self.deck_head -= step;
                        if loop_valid && self.deck_head < loop_s {
                            self.xfade_from = [samples[0], if ch > 1 { samples[1] } else { samples[0] }];
                            self.xfade_rem = self.xfade_len;
                            self.deck_head = loop_e - step;
                        } else if self.deck_head < 0.0 {
                            self.deck_head = 0.0;
                        }
                    } else {
                        self.deck_head += step;
                        if loop_valid && self.deck_head >= loop_e {
                            self.xfade_from = [samples[0], if ch > 1 { samples[1] } else { samples[0] }];
                            self.xfade_rem = self.xfade_len;
                            self.deck_head = loop_s;
                        }
                    }
                    self.shared.bass_boost_active.store(active.to_bits(), Ordering::Relaxed);
                    self.was_reverse = reverse;
                    self.was_loop = loop_valid;
                    self.prev_loop_bounds = (loop_start_ms, loop_end_ms);
                    ok
                } else {
                    if self.deck_active {
                        self.xfade_from = prev_out;
                        self.xfade_rem = self.xfade_len;
                        self.deck_active = false;
                    }
                    self.was_reverse = false;
                    self.was_loop = false;
                    let (ok, active) = Self::sample_sep_stems(
                        sep,
                        src_frame,
                        gains,
                        ch,
                        &mut self.bass_boost,
                        strength,
                        samples,
                    );
                    self.shared.bass_boost_active.store(active.to_bits(), Ordering::Relaxed);
                    ok
                }
            } else {
                false
            }
        } else {
            self.deck_active = false;
            self.was_reverse = false;
            self.was_loop = false;
            self.shared.bass_boost_active.store(0, Ordering::Relaxed);
            false
        };

        if !used_neural {
            if stems_mixed {
                let [g_vocals, g_drums, g_bass, g_other] = gains;
                let mut bass = [0.0f32; 2];
                let mut mid = [0.0f32; 2];
                let mut high = [0.0f32; 2];
                for c in 0..ch {
                    let x = samples[c];
                    self.bass_z[c] += self.lp_bass_a * (x - self.bass_z[c]);
                    self.mid_z[c] += self.lp_mid_a * (x - self.mid_z[c]);
                    bass[c] = self.bass_z[c];
                    mid[c] = self.mid_z[c] - bass[c];
                    high[c] = x - self.mid_z[c];
                }
                let active;
                if ch == 2 {
                    let mid_center = 0.5 * (mid[0] + mid[1]);
                    let mid_side_l = mid[0] - mid_center;
                    let mid_side_r = mid[1] - mid_center;
                    let others_l = mid_center * g_vocals + high[0] * g_drums + mid_side_l * g_other;
                    let others_r = mid_center * g_vocals + high[1] * g_drums + mid_side_r * g_other;
                    let (b0, a0) = self.bass_boost[0].run(bass[0] * g_bass, others_l, strength);
                    let (b1, a1) = self.bass_boost[1].run(bass[1] * g_bass, others_r, strength);
                    active = a0.max(a1);
                    samples[0] = others_l + b0;
                    samples[1] = others_r + b1;
                } else {
                    let others = mid[0] * g_vocals + high[0] * (0.5 * (g_drums + g_other));
                    let (b0, a0) = self.bass_boost[0].run(bass[0] * g_bass, others, strength);
                    active = a0;
                    samples[0] = others + b0;
                }
                self.shared.bass_boost_active.store(active.to_bits(), Ordering::Relaxed);
            }

            // Fallback reverse ring buffer when separated stems are not loaded
            let rev_len = self.rev_buf.len() / ch;
            if reverse {
                if !self.was_reverse {
                    self.rev_read = (self.rev_write + rev_len - 1) % rev_len;
                    self.was_reverse = true;
                    self.xfade_from = [samples[0], if ch > 1 { samples[1] } else { samples[0] }];
                    self.xfade_rem = self.xfade_len;
                }
                for c in 0..ch {
                    samples[c] = self.rev_buf[self.rev_read * ch + c];
                }
                self.rev_read = if self.rev_read == 0 { rev_len - 1 } else { self.rev_read - 1 };
            } else {
                if self.was_reverse {
                    self.xfade_from = [
                        self.rev_buf[self.rev_read * ch],
                        if ch > 1 { self.rev_buf[self.rev_read * ch + 1] } else { self.rev_buf[self.rev_read * ch] },
                    ];
                    self.xfade_rem = self.xfade_len;
                }
                self.was_reverse = false;
                for c in 0..ch {
                    self.rev_buf[self.rev_write * ch + c] = samples[c];
                }
                self.rev_write = (self.rev_write + 1) % rev_len;
            }
        }

        // Smooth crossfade on deck transitions / loop wraps to prevent clicks
        if self.xfade_rem > 0 {
            let t = 1.0 - (self.xfade_rem as f32 / self.xfade_len as f32);
            for c in 0..ch {
                samples[c] = self.xfade_from[c] * (1.0 - t) + samples[c] * t;
            }
            self.xfade_rem -= 1;
        }

        // 2. Live DJ FX Rack
        self.fx_amt_smooth += 0.002 * (fx_amt - self.fx_amt_smooth);
        let amt = self.fx_amt_smooth.clamp(0.0, 1.0);
        match fx {
            StemFx::None => {}
            StemFx::Filter => {
                // "Underwater" effect: higher strength sweeps cutoff lower (12 kHz -> 220 Hz)
                if amt > 0.02 {
                    let cutoff = 12_000.0 * (220.0f32 / 12_000.0).powf(amt);
                    let blend = (amt / 0.15).clamp(0.0, 1.0);
                    for c in 0..ch {
                        let filtered = self.svf[c].process(samples[c], cutoff, 1.25, self.out_rate, false);
                        samples[c] = samples[c] * (1.0 - blend) + filtered * blend;
                    }
                }
            }
            StemFx::Echo => {
                // Stereo ping-pong / cross-feedback DJ delay
                let echo_len = self.echo_buf.len() / ch;
                let wet = (0.15 + amt * 0.70).clamp(0.0, 0.85);
                let fb = (0.20 + amt * 0.58).clamp(0.0, 0.78);
                if ch == 2 {
                    let dl = self.echo_buf[self.echo_pos_l * 2];
                    let dr = self.echo_buf[self.echo_pos_r * 2 + 1];
                    let in_l = samples[0];
                    let in_r = samples[1];
                    self.echo_buf[self.echo_pos_l * 2] = (in_l + dr * fb).clamp(-1.5, 1.5);
                    self.echo_buf[self.echo_pos_r * 2 + 1] = (in_r + dl * fb).clamp(-1.5, 1.5);
                    samples[0] = in_l + dl * wet;
                    samples[1] = in_r + dr * wet;
                    self.echo_pos_l = (self.echo_pos_l + 1) % echo_len;
                    self.echo_pos_r = (self.echo_pos_r + 1) % echo_len;
                } else {
                    let d = self.echo_buf[self.echo_pos_l];
                    let in_s = samples[0];
                    self.echo_buf[self.echo_pos_l] = (in_s + d * fb).clamp(-1.5, 1.5);
                    samples[0] = in_s + d * wet;
                    self.echo_pos_l = (self.echo_pos_l + 1) % echo_len;
                }
            }
            StemFx::Reverb => {
                let wet = (0.08 + amt * 0.60).clamp(0.0, 0.68);
                for c in 0..ch {
                    let r = self.reverb.run(c, samples[c]);
                    samples[c] = samples[c] * (1.0 - wet * 0.35) + r * wet;
                }
            }
            StemFx::Flanger => {
                let flen = self.flanger_buf.len() / ch;
                let lfo = 0.5 + 0.5 * (2.0 * std::f32::consts::PI * self.flanger_phase).sin();
                self.flanger_phase = (self.flanger_phase + 0.35 / self.out_rate).fract();
                let delay_samps = (0.0004 + lfo * 0.0041) * self.out_rate;
                let mix = (0.20 + amt * 0.65).clamp(0.0, 0.85);
                for c in 0..ch {
                    let read_f = (self.flanger_pos as f32 + flen as f32 - delay_samps) % flen as f32;
                    let i0 = read_f.floor() as usize % flen;
                    let i1 = (i0 + 1) % flen;
                    let frac = read_f - read_f.floor();
                    let d0 = self.flanger_buf[i0 * ch + c];
                    let d1 = self.flanger_buf[i1 * ch + c];
                    let delayed = d0 + (d1 - d0) * frac;
                    let in_s = samples[c];
                    self.flanger_buf[self.flanger_pos * ch + c] = (in_s + delayed * 0.52).clamp(-1.5, 1.5);
                    samples[c] = in_s * (1.0 - mix * 0.5) + delayed * mix;
                }
                self.flanger_pos = (self.flanger_pos + 1) % flen;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Level of `hz` in `x`, as the amplitude of a sine.
    fn tone(x: &[f32], sample_rate: f32, hz: f32) -> f32 {
        let (mut re, mut im) = (0.0f32, 0.0f32);
        for (i, &v) in x.iter().enumerate() {
            let (sin, cos) = (2.0 * std::f32::consts::PI * hz * i as f32 / sample_rate).sin_cos();
            re += v * cos;
            im += v * sin;
        }
        2.0 * re.hypot(im) / x.len() as f32
    }

    #[test]
    fn bass_boost_lifts_more_when_bass_is_left_on_its_own() {
        let sr = 48_000.0f32;
        let sine = |level: f32, hz: f32, i: usize| level * (2.0 * std::f32::consts::PI * hz * i as f32 / sr).sin();
        for level in [0.1f32, 0.45] {
            // Two notes at once: distortion would show up at their difference and sum.
            let bass = |i| sine(level, 55.0, i) + sine(level, 110.0, i);
            let (mut off, mut covered, mut alone, mut alone_full) = (
                BassBoost::new(sr),
                BassBoost::new(sr),
                BassBoost::new(sr),
                BassBoost::new(sr),
            );
            let mut covered_out = Vec::new();
            let mut out = Vec::new();
            let mut full_out = Vec::new();
            for i in 0..96_000 {
                assert_eq!(off.run(bass(i), 0.0, 0.0).0, bass(i));
                let (with_others, covered_amt) = covered.run(bass(i), sine(level * 3.0, 1_000.0, i), 1.0);
                if i > 48_000 {
                    // Half of strength always applies; the rest waits until bass is on its own.
                    assert!((covered_amt - 0.5).abs() < 0.05, "unexpected covered boost amount {covered_amt} at {level}");
                }
                covered_out.push(with_others);
                out.push(alone.run(bass(i), 0.0, 0.6).0);
                full_out.push(alone_full.run(bass(i), 0.0, 1.0).0);
            }
            let covered_settled = &covered_out[48_000..];
            let settled = &out[48_000..];
            let full_settled = &full_out[48_000..];
            assert!(tone(full_settled, sr, 110.0) > tone(covered_settled, sr, 110.0), "alone not louder than covered at {level}");
            assert!(tone(settled, sr, 110.0) > level * 1.2, "not louder at {level}");
            for hz in [165.0, 220.0, 330.0] {
                assert!(tone(settled, sr, hz) < level * 0.03, "adds {hz} Hz at {level}");
            }
            assert!(settled.iter().all(|x| x.abs() <= 1.0), "clips at {level}");
        }
    }

    #[test]
    fn bass_boost_never_clips_a_loud_stem() {
        let mut boost = BassBoost::new(48_000.0);
        for i in 0..96_000 {
            let x = 0.95 * (2.0 * std::f32::consts::PI * 98.0 * i as f32 / 48_000.0).sin();
            assert!(boost.run(x, 0.0, 1.0).0.abs() <= 1.0);
        }
    }

    #[test]
    fn highpass_has_unity_gain_in_its_passband() {
        let sr = 48_000.0f32;
        let mut high = Biquad::new(sr, 100.0, true);
        let signal: Vec<f32> = (0..8192)
            .map(|i| {
                let x = (2.0 * std::f32::consts::PI * 10_000.0 * i as f32 / sr).sin();
                high.run(x)
            })
            .collect();

        let gain = tone(&signal[4096..], sr, 10_000.0);
        assert!((gain - 1.0).abs() < 0.01, "passband gain was {gain}");
    }

    #[test]
    fn solo_and_mute_determine_effective_gain() {
        let mut s = StemState::default();
        s.levels = [0.8, 0.6, 0.9, 0.4];
        assert!((s.effective_gain(StemKind::Vocals) - 0.8).abs() < 1e-6);

        s.toggle_mute(StemKind::Drums);
        assert_eq!(s.effective_gain(StemKind::Drums), 0.0);

        s.toggle_solo(StemKind::Bass);
        assert_eq!(s.effective_gain(StemKind::Vocals), 0.0);
        assert!((s.effective_gain(StemKind::Bass) - 0.9).abs() < 1e-6);

        s.toggle_solo(StemKind::Bass);
        assert!((s.effective_gain(StemKind::Vocals) - 0.8).abs() < 1e-6);
    }

    #[test]
    fn runtime_attenuates_when_all_stems_muted() {
        let shared = Arc::new(StemShared::new());
        shared.set_bass_boost(0.0);
        let mut s = StemState::default();
        s.levels = [0.0, 0.0, 0.0, 0.0];
        shared.set(&s);

        let mut rt = StemRuntime::with_shared(shared, 48000.0, 2);
        let mut frame = [0.0f32; 2];
        for _ in 0..4096 {
            frame = [0.5f32, -0.5f32];
            rt.frame(&mut frame);
        }
        assert!(frame[0].abs() < 1e-4 && frame[1].abs() < 1e-4, "expected attenuated frame, got {frame:?}");
    }

    #[test]
    fn dj_deck_loop_and_reverse_stay_within_bounds_and_reverse_order() {
        let sr = 48_000.0f32;
        let shared = Arc::new(StemShared::new());
        shared.set_bass_boost(0.0);
        // 1 second ramp in Vocals stem
        let total = 48_000usize;
        let mut vocals = vec![0.0f32; total * 2];
        for i in 0..total {
            let v = i as f32 / total as f32;
            vocals[i * 2] = v;
            vocals[i * 2 + 1] = v;
        }
        shared.set_separated(Some(SeparatedStems {
            track_uri: "test".into(),
            sample_rate: 48_000,
            stems: [vocals, vec![0.0; total * 2], vec![0.0; total * 2], vec![0.0; total * 2]],
        }));
        shared.set_position_frame(12_000); // 250 ms

        let mut rt = StemRuntime::with_shared(shared.clone(), sr, 2);
        let mut st = StemState::default();
        st.loop_state = StemLoop { active: true, start_ms: 200, end_ms: 300 };
        shared.set(&st);

        let mut loop_vals = Vec::with_capacity(9600);
        for _ in 0..9600 {
            let mut f = [0.0f32; 2];
            rt.frame(&mut f);
            loop_vals.push(f[0]);
        }
        // After initial crossfade, samples must stay within [0.19, 0.31]
        for &v in &loop_vals[400..] {
            assert!((0.19..=0.31).contains(&v), "loop escaped bounds: {v}");
        }

        // Engage reverse: values should decrease over time
        st.reverse = true;
        shared.set(&st);
        let mut rev_vals = Vec::with_capacity(1000);
        for _ in 0..1000 {
            let mut f = [0.0f32; 2];
            rt.frame(&mut f);
            rev_vals.push(f[0]);
        }
        assert!(rev_vals[900] < rev_vals[400], "reverse did not move backward");
    }

    #[test]
    fn dj_fx_filter_echo_reverb_flanger_process_cleanly() {
        let sr = 48_000.0f32;
        let shared = Arc::new(StemShared::new());
        shared.set_bass_boost(0.0);
        let mut rt = StemRuntime::with_shared(shared.clone(), sr, 2);
        let mut st = StemState::default();

        // Underwater filter (amt = 0.90) should attenuate 10 kHz
        st.fx = StemFx::Filter;
        st.fx_amount = 0.90;
        shared.set(&st);
        let mut lp_out = Vec::new();
        for i in 0..8192 {
            let s = 0.5 * (2.0 * std::f32::consts::PI * 10_000.0 * i as f32 / sr).sin();
            let mut f = [s, s];
            rt.frame(&mut f);
            lp_out.push(f[0]);
        }
        assert!(tone(&lp_out[4096..], sr, 10_000.0) < 0.05);

        // Echo, Reverb, Flanger should produce finite non-silent tails after an impulse
        for fx in [StemFx::Echo, StemFx::Reverb, StemFx::Flanger] {
            st.fx = fx;
            st.fx_amount = 0.7;
            shared.set(&st);
            let mut tail_energy = 0.0f32;
            for i in 0..24_000 {
                let s = if i < 64 { 0.5 } else { 0.0 };
                let mut f = [s, s];
                rt.frame(&mut f);
                assert!(f[0].is_finite() && f[1].is_finite());
                if i > 200 {
                    tail_energy += f[0].abs() + f[1].abs();
                }
            }
            assert!(tail_energy > 0.1, "{fx:?} produced no wet tail");
        }
    }

    #[test]
    fn render_remix_applies_speed_and_lofi_preset() {
        let sep = SeparatedStems {
            track_uri: "test".into(),
            sample_rate: 44_100,
            stems: [
                vec![0.25f32; 44_100 * 2],
                vec![0.0; 44_100 * 2],
                vec![0.0; 44_100 * 2],
                vec![0.0; 44_100 * 2],
            ],
        };
        let mut st = StemState::default();
        StemPreset::LoFi.apply(&mut st);
        assert!((st.speed - 0.92).abs() < 1e-4);
        assert_eq!(st.fx, StemFx::Filter);
        let rendered = sep.render_remix(&st, 0.0);
        // 1s at 0.92x speed -> ~1.087s of stereo frames
        assert!(rendered.len() > 44_100 * 2);
        assert!(rendered.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
    }
}
