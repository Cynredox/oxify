//! Downloadable HTDemucs ONNX model management for Oxify Stem.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// Live download progress for the active stem model download.
pub struct DownloadProgress {
    pub active: AtomicBool,
    pub downloaded: AtomicU64,
    pub total: AtomicU64,
    pub error: Mutex<Option<String>>,
}

impl DownloadProgress {
    fn new() -> Self {
        Self {
            active: AtomicBool::new(false),
            downloaded: AtomicU64::new(0),
            total: AtomicU64::new(0),
            error: Mutex::new(None),
        }
    }
}

pub fn progress() -> &'static DownloadProgress {
    static PROGRESS: OnceLock<DownloadProgress> = OnceLock::new();
    PROGRESS.get_or_init(DownloadProgress::new)
}

/// Available stem separation model presets hosted on Hugging Face (all verified HTTP 200).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StemModelKind {
    HtDemucs,
    HtDemucsFp16,
    HtDemucsFt,
    HtDemucs6s,
    HtDemucsDml,
}

impl StemModelKind {
    pub const ALL: [Self; 5] = [
        Self::HtDemucs,
        Self::HtDemucsFp16,
        Self::HtDemucsFt,
        Self::HtDemucs6s,
        Self::HtDemucsDml,
    ];

    pub fn recommended(self) -> bool {
        matches!(self, Self::HtDemucs)
    }

    pub fn size_label(self) -> &'static str {
        match self {
            Self::HtDemucs => "302 MB",
            Self::HtDemucsFp16 => "158 MB",
            Self::HtDemucsFt => "773 MB",
            Self::HtDemucs6s => "246 MB",
            Self::HtDemucsDml => "354 MB",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::HtDemucs => "HTDemucs v4 (Recommended · 302 MB)",
            Self::HtDemucsFp16 => "HTDemucs v4 FP16 (Compact · 158 MB)",
            Self::HtDemucsFt => "HTDemucs v4 Fine-Tuned (773 MB)",
            Self::HtDemucs6s => "HTDemucs 6-Stem (246 MB)",
            Self::HtDemucsDml => "HTDemucs DirectML (Windows GPU · 354 MB)",
        }
    }

    pub fn filename(self) -> &'static str {
        match self {
            Self::HtDemucs => "htdemucs.onnx",
            Self::HtDemucsFp16 => "htdemucs_fp16weights.onnx",
            Self::HtDemucsFt => "htdemucs_ft.onnx",
            Self::HtDemucs6s => "htdemucs_6s.onnx",
            Self::HtDemucsDml => "htdemucs-dml.onnx",
        }
    }

    pub fn url(self) -> &'static str {
        match self {
            Self::HtDemucs => "https://huggingface.co/StemSplitio/htdemucs-onnx/resolve/main/htdemucs.onnx",
            Self::HtDemucsFp16 => "https://huggingface.co/StemSplitio/htdemucs-onnx/resolve/main/htdemucs_fp16weights.onnx",
            Self::HtDemucsFt => "https://huggingface.co/smank/htdemucs-onnx/resolve/main/htdemucs_ft.onnx",
            Self::HtDemucs6s => "https://huggingface.co/StemSplitio/htdemucs-6s-onnx/resolve/main/htdemucs_6s.onnx",
            Self::HtDemucsDml => "https://huggingface.co/ferrite-stems/htdemucs-onnx-dml/resolve/main/htdemucs-dml.onnx",
        }
    }

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Self::HtDemucs)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&m| m == self).unwrap_or(0)
    }
}

/// Default data directory for downloaded stem models.
pub fn default_data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("oxify")
}

/// Directory where downloaded stem models are stored.
pub fn models_dir(base_data_dir: &Path) -> PathBuf {
    base_data_dir.join("models")
}

/// Full path for a given stem model file.
pub fn model_path(base_data_dir: &Path, kind: StemModelKind) -> PathBuf {
    models_dir(base_data_dir).join(kind.filename())
}

/// Whether the model file is present and non-empty on disk.
pub fn is_installed(base_data_dir: &Path, kind: StemModelKind) -> bool {
    std::fs::metadata(model_path(base_data_dir, kind))
        .map(|m| m.is_file() && m.len() > 1024)
        .unwrap_or(false)
}

/// Whether any stem separation model is installed on disk.
pub fn any_installed(base_data_dir: &Path) -> bool {
    StemModelKind::ALL.iter().any(|&k| is_installed(base_data_dir, k))
}
