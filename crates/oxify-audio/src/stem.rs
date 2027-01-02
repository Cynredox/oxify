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
            Self::Other => "Samples",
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
}

impl StemFx {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Filter,
            2 => Self::Echo,
            _ => Self::None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::None => Self::Filter,
            Self::Filter => Self::Echo,
            Self::Echo => Self::None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Off",
            Self::Filter => "Filter",
            Self::Echo => "Echo",
        }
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
            fx_amount: 0.45,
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

/// Lock-free shared stem parameters read by the `cpal` audio callback.
pub struct StemShared {
    gains: [AtomicU32; 4],
    reverse: AtomicBool,
    fx: AtomicU8,
    fx_amount: AtomicU32,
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
            reverse: AtomicBool::new(false),
            fx: AtomicU8::new(0),
            fx_amount: AtomicU32::new(0.45f32.to_bits()),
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
    }

    #[inline]
    fn snapshot(&self) -> ([f32; 4], bool, StemFx, f32) {
        let gains = [
            f32::from_bits(self.gains[0].load(Ordering::Relaxed)),
            f32::from_bits(self.gains[1].load(Ordering::Relaxed)),
            f32::from_bits(self.gains[2].load(Ordering::Relaxed)),
            f32::from_bits(self.gains[3].load(Ordering::Relaxed)),
        ];
        let rev = self.reverse.load(Ordering::Relaxed);
        let fx = StemFx::from_u8(self.fx.load(Ordering::Relaxed));
        let amt = f32::from_bits(self.fx_amount.load(Ordering::Relaxed));
        (gains, rev, fx, amt)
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

/// Real-time 4-band + Mid/Side stem splitter, reverse buffer, and Filter/Echo FX processor.
pub struct StemRuntime {
    shared: Arc<StemShared>,
    channels: usize,
    out_rate: f32,
    // One-pole crossover coefficients
    lp_bass_a: f32,
    lp_mid_a: f32,
    lp_fx_a: f32,
    // Filter states per channel (up to 2)
    bass_z: [f32; 2],
    mid_z: [f32; 2],
    fx_z: [f32; 2],
    bass_boost: [BassBoost; 2],
    // Echo delay buffer (stereo interleaved)
    echo_buf: Vec<f32>,
    echo_pos: usize,
    // Reverse ring buffer (stereo interleaved)
    rev_buf: Vec<f32>,
    rev_write: usize,
    rev_read: usize,
    was_reverse: bool,
}

impl StemRuntime {
    pub fn new(sample_rate: f32, channels: usize) -> Self {
        let sr = sample_rate.max(8000.0);
        let ch = channels.clamp(1, 2);
        let coeff = |hz: f32| 1.0 - (-2.0 * std::f32::consts::PI * hz / sr).exp();
        let echo_frames = (sr * 0.28) as usize;
        let rev_frames = (sr * 1.5) as usize;
        Self {
            shared: StemShared::global().clone(),
            channels: ch,
            out_rate: sr,
            lp_bass_a: coeff(220.0),
            lp_mid_a: coeff(4200.0),
            lp_fx_a: coeff(420.0),
            bass_z: [0.0; 2],
            mid_z: [0.0; 2],
            fx_z: [0.0; 2],
            bass_boost: [BassBoost::new(sr); 2],
            echo_buf: vec![0.0; echo_frames.max(1) * ch],
            echo_pos: 0,
            rev_buf: vec![0.0; rev_frames.max(1) * ch],
            rev_write: 0,
            rev_read: 0,
            was_reverse: false,
        }
    }

    /// Processes one interleaved audio frame (1 or 2 channels) in real time.
    #[inline]
    pub fn frame(&mut self, samples: &mut [f32]) {
        let (gains, reverse, fx, fx_amt) = self.shared.snapshot();
        let ch = self.channels.min(samples.len());
        if ch == 0 {
            return;
        }

        // 1. Neural separated stems (if ready for this track) or 4-stem real-time crossover + Mid/Side fallback
        let bypass = gains.iter().all(|&g| g >= 0.999);
        if bypass {
            self.shared.bass_boost_active.store(0, Ordering::Relaxed);
        } else {
            let [g_vocals, g_drums, g_bass, g_other] = gains;
            let pos = self.shared.position_frame.load(Ordering::Relaxed) as usize;
            let used_neural = if let Some(sep) = self.shared.separated() {
                let src_frame = ((pos as f64 * sep.sample_rate.max(1) as f64) / self.out_rate as f64).round() as usize;
                let idx = src_frame * 2;
                if idx + 1 < sep.stems[0].len() {
                    let strength = f32::from_bits(self.shared.bass_boost.load(Ordering::Relaxed));
                    let mut active = 0.0f32;
                    for c in 0..ch {
                        let i = idx + c;
                        let others = sep.stems[0][i] * g_vocals + sep.stems[1][i] * g_drums + sep.stems[3][i] * g_other;
                        let (bass, amount) = self.bass_boost[c].run(sep.stems[2][i] * g_bass, others, strength);
                        active = active.max(amount);
                        samples[c] = others + bass;
                    }
                    self.shared.bass_boost_active.store(active.to_bits(), Ordering::Relaxed);
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if !used_neural {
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
                if ch == 2 {
                    let mid_center = 0.5 * (mid[0] + mid[1]);
                    let mid_side_l = mid[0] - mid_center;
                    let mid_side_r = mid[1] - mid_center;
                    // Vocals: center-panned mid; Drums: punchy low-bass + crisp highs; Bass: sub/low; Other: stereo side + harmonic fill
                    samples[0] = bass[0] * g_bass + mid_center * g_vocals + high[0] * g_drums + mid_side_l * g_other;
                    samples[1] = bass[1] * g_bass + mid_center * g_vocals + high[1] * g_drums + mid_side_r * g_other;
                } else {
                    samples[0] = bass[0] * g_bass + mid[0] * g_vocals + high[0] * (0.5 * (g_drums + g_other));
                }
            }
        }

        // 2. Reverse ring buffer (after stem mixing so neural stems reverse too)
        let rev_len = self.rev_buf.len() / ch;
        if reverse {
            if !self.was_reverse {
                self.rev_read = (self.rev_write + rev_len - 1) % rev_len;
                self.was_reverse = true;
            }
            for c in 0..ch {
                let idx = self.rev_read * ch + c;
                samples[c] = self.rev_buf[idx];
            }
            self.rev_read = if self.rev_read == 0 { rev_len - 1 } else { self.rev_read - 1 };
        } else {
            self.was_reverse = false;
            for c in 0..ch {
                self.rev_buf[self.rev_write * ch + c] = samples[c];
            }
            self.rev_write = (self.rev_write + 1) % rev_len;
        }

        // 3. Live FX (Filter or Echo)
        match fx {
            StemFx::None => {}
            StemFx::Filter => {
                let wet = (0.55 + fx_amt * 0.45).clamp(0.0, 1.0);
                for c in 0..ch {
                    self.fx_z[c] += self.lp_fx_a * (samples[c] - self.fx_z[c]);
                    samples[c] = samples[c] * (1.0 - wet) + self.fx_z[c] * wet;
                }
            }
            StemFx::Echo => {
                let feedback = (0.30 + fx_amt * 0.45).clamp(0.0, 0.78);
                let echo_len = self.echo_buf.len() / ch;
                for c in 0..ch {
                    let idx = self.echo_pos * ch + c;
                    let delayed = self.echo_buf[idx];
                    let out = samples[c] + delayed * 0.65;
                    self.echo_buf[idx] = (samples[c] + delayed * feedback).clamp(-1.5, 1.5);
                    samples[c] = out;
                }
                self.echo_pos = (self.echo_pos + 1) % echo_len;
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
        let shared = StemShared::global();
        let mut s = StemState::default();
        s.levels = [0.0, 0.0, 0.0, 0.0];
        shared.set(&s);

        let mut rt = StemRuntime::new(48000.0, 2);
        let mut frame = [0.5f32, -0.5f32];
        rt.frame(&mut frame);
        assert_eq!(frame, [0.0, 0.0]);

        shared.set(&StemState::default());
    }
}
