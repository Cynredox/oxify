//! Real-time 4-stem mixer, varispeed, reverse, loop, and FX state for Oxify Stem.

use serde::{Deserialize, Serialize};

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
            Self::Other => "Other",
        }
    }
}

/// Live FX mode on the Oxify Stem player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StemFx {
    #[default]
    None,
    Filter,
    Echo,
}

impl StemFx {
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
}
