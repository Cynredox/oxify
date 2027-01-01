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
            separated: std::sync::RwLock::new(None),
        }
    }

    pub fn set_position_frame(&self, frame: u64) {
        self.position_frame.store(frame, Ordering::Relaxed);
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
        if !bypass {
            let [g_vocals, g_drums, g_bass, g_other] = gains;
            let pos = self.shared.position_frame.load(Ordering::Relaxed) as usize;
            let used_neural = if let Some(sep) = self.shared.separated() {
                let src_frame = ((pos as f64 * sep.sample_rate.max(1) as f64) / self.out_rate as f64).round() as usize;
                let idx = src_frame * 2;
                if idx + 1 < sep.stems[0].len() {
                    if ch == 2 {
                        samples[0] = sep.stems[0][idx] * g_vocals
                            + sep.stems[1][idx] * g_drums
                            + sep.stems[2][idx] * g_bass
                            + sep.stems[3][idx] * g_other;
                        samples[1] = sep.stems[0][idx + 1] * g_vocals
                            + sep.stems[1][idx + 1] * g_drums
                            + sep.stems[2][idx + 1] * g_bass
                            + sep.stems[3][idx + 1] * g_other;
                    } else {
                        samples[0] = sep.stems[0][idx] * g_vocals
                            + sep.stems[1][idx] * g_drums
                            + sep.stems[2][idx] * g_bass
                            + sep.stems[3][idx] * g_other;
                    }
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
