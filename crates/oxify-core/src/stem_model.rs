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

/// Available stem separation model presets hosted on Hugging Face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StemModelKind {
    HtDemucs,
    HtDemucsFt,
}

impl StemModelKind {
    pub const ALL: [Self; 2] = [Self::HtDemucs, Self::HtDemucsFt];

    pub fn label(self) -> &'static str {
        match self {
            Self::HtDemucs => "HTDemucs v4 (Fast)",
            Self::HtDemucsFt => "HTDemucs v4 Fine-Tuned",
        }
    }

    pub fn filename(self) -> &'static str {
        match self {
            Self::HtDemucs => "htdemucs.onnx",
            Self::HtDemucsFt => "htdemucs_ft.onnx",
        }
    }

    pub fn url(self) -> &'static str {
        match self {
            Self::HtDemucs => "https://huggingface.co/StemSplitio/htdemucs-onnx/resolve/main/htdemucs.onnx",
            Self::HtDemucsFt => "https://huggingface.co/StemSplitio/htdemucs-ft-onnx/resolve/main/htdemucs_ft.onnx",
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
