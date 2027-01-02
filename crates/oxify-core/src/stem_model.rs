// SPDX-License-Identifier: LicenseRef-Oxify-Stem-Attribution
// Copyright (c) 2027 Dhia / Cynredox (Oxify).
// Forks/modifications allowed; stripping this notice or rebranding as original work is prohibited (see LICENSE-STEM).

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
    ScNet,
}

impl StemModelKind {
    pub const ALL: [Self; 6] = [
        Self::ScNet,
        Self::HtDemucs,
        Self::HtDemucsFp16,
        Self::HtDemucsFt,
        Self::HtDemucs6s,
        Self::HtDemucsDml,
    ];

    pub fn recommended(self) -> bool {
        matches!(self, Self::ScNet)
    }

    pub fn size_label(self) -> &'static str {
        match self {
            Self::HtDemucs => "302 MB",
            Self::HtDemucsFp16 => "158 MB",
            Self::HtDemucsFt => "773 MB",
            Self::HtDemucs6s => "246 MB",
            Self::HtDemucsDml => "354 MB",
            Self::ScNet => "50 MB",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ScNet => "SCNet (Recommended · 50 MB)",
            Self::HtDemucs => "HTDemucs v4 (302 MB)",
            Self::HtDemucsFp16 => "HTDemucs FP16 (158 MB)",
            Self::HtDemucsFt => "HTDemucs FT (773 MB)",
            Self::HtDemucs6s => "HTDemucs 6-Stem (246 MB)",
            Self::HtDemucsDml => "HTDemucs DirectML (354 MB)",
        }
    }

    pub fn filename(self) -> &'static str {
        match self {
            Self::HtDemucs => "htdemucs.onnx",
            Self::HtDemucsFp16 => "htdemucs_fp16weights.onnx",
            Self::HtDemucsFt => "htdemucs_ft.onnx",
            Self::HtDemucs6s => "htdemucs_6s.onnx",
            Self::HtDemucsDml => "htdemucs-dml.onnx",
            Self::ScNet => "scnet_cpu.onnx",
        }
    }

    pub fn url(self) -> &'static str {
        match self {
            Self::HtDemucs => "https://huggingface.co/StemSplitio/htdemucs-onnx/resolve/main/htdemucs.onnx",
            Self::HtDemucsFp16 => "https://huggingface.co/StemSplitio/htdemucs-onnx/resolve/main/htdemucs_fp16weights.onnx",
            Self::HtDemucsFt => "https://huggingface.co/smank/htdemucs-onnx/resolve/main/htdemucs_ft.onnx",
            Self::HtDemucs6s => "https://huggingface.co/StemSplitio/htdemucs-6s-onnx/resolve/main/htdemucs_6s.onnx",
            Self::HtDemucsDml => "https://huggingface.co/ferrite-stems/htdemucs-onnx-dml/resolve/main/htdemucs-dml.onnx",
            Self::ScNet => "https://huggingface.co/jenila-ai/scnet-onnx/resolve/main/scnet_cpu.onnx",
        }
    }

    pub fn specs_line(self) -> &'static str {
        match self {
            Self::HtDemucs => "Min: 4-core CPU, 4 GB RAM, 500 MB free · Rec: 6+ core CPU, 8 GB RAM",
            Self::HtDemucsFp16 => "Min: 2-core CPU, 2 GB RAM, 300 MB free · Rec: 4+ core CPU, 4 GB RAM",
            Self::HtDemucsFt => "Min: 6-core CPU, 8 GB RAM, 1.2 GB free · Rec: 8+ core CPU, 16 GB RAM",
            Self::HtDemucs6s => "Min: 4-core CPU, 4 GB RAM, 450 MB free · Rec: 6+ core CPU, 8 GB RAM",
            Self::HtDemucsDml => "Min: DX12 GPU (2 GB VRAM), 4 GB RAM · Rec: DX12 GPU (4+ GB VRAM), 8 GB RAM",
            Self::ScNet => "Min: 2-core CPU, 2 GB RAM, 150 MB free · Rec: 4+ core CPU, 4 GB RAM",
        }
    }

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Self::ScNet)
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

/// Platform dynamic library filename for ONNX Runtime.
pub fn runtime_filename() -> &'static str {
    #[cfg(target_os = "windows")]
    { "onnxruntime.dll" }
    #[cfg(target_os = "macos")]
    { "libonnxruntime.dylib" }
    #[cfg(all(unix, not(target_os = "macos")))]
    { "libonnxruntime.so" }
}

fn runtime_url() -> &'static str {
    #[cfg(target_os = "windows")]
    { "https://github.com/microsoft/onnxruntime/releases/download/v1.20.1/onnxruntime-win-x64-1.20.1.zip" }
    #[cfg(target_os = "macos")]
    { "https://github.com/microsoft/onnxruntime/releases/download/v1.20.1/onnxruntime-osx-universal2-1.20.1.tgz" }
    #[cfg(all(unix, not(target_os = "macos")))]
    { "https://github.com/microsoft/onnxruntime/releases/download/v1.20.1/onnxruntime-linux-x64-1.20.1.tgz" }
}

/// Extracts `target_name` (by suffix) from a `.zip` byte slice.
#[cfg(target_os = "windows")]
fn extract_from_zip(data: &[u8], target_name: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    // Locate End of Central Directory (PK\x05\x06)
    let eocd = data
        .windows(4)
        .rposition(|w| w == [0x50, 0x4b, 0x05, 0x06])
        .ok_or_else(|| "Invalid ZIP archive".to_string())?;
    let cd_offset = u32::from_le_bytes(data[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
    let total_entries = u16::from_le_bytes(data[eocd + 10..eocd + 12].try_into().unwrap()) as usize;

    let mut pos = cd_offset;
    for _ in 0..total_entries {
        if pos + 46 > data.len() || data[pos..pos + 4] != [0x50, 0x4b, 0x01, 0x02] {
            break;
        }
        let method = u16::from_le_bytes(data[pos + 10..pos + 12].try_into().unwrap());
        let comp_size = u32::from_le_bytes(data[pos + 20..pos + 24].try_into().unwrap()) as usize;
        let name_len = u16::from_le_bytes(data[pos + 28..pos + 30].try_into().unwrap()) as usize;
        let extra_len = u16::from_le_bytes(data[pos + 30..pos + 32].try_into().unwrap()) as usize;
        let cmt_len = u16::from_le_bytes(data[pos + 32..pos + 34].try_into().unwrap()) as usize;
        let local_off = u32::from_le_bytes(data[pos + 42..pos + 46].try_into().unwrap()) as usize;

        let name = std::str::from_utf8(&data[pos + 46..pos + 46 + name_len]).unwrap_or("");
        pos += 46 + name_len + extra_len + cmt_len;

        if name.ends_with(&format!("/{target_name}")) || name == target_name {
            let l_name_len = u16::from_le_bytes(data[local_off + 26..local_off + 28].try_into().unwrap()) as usize;
            let l_extra_len = u16::from_le_bytes(data[local_off + 28..local_off + 30].try_into().unwrap()) as usize;
            let start = local_off + 30 + l_name_len + l_extra_len;
            let slice = &data[start..start + comp_size];
            return match method {
                0 => Ok(slice.to_vec()),
                8 => {
                    let mut out = Vec::new();
                    flate2::read::DeflateDecoder::new(slice)
                        .read_to_end(&mut out)
                        .map_err(|e| e.to_string())?;
                    Ok(out)
                }
                m => Err(format!("Unsupported ZIP method {m}")),
            };
        }
    }
    Err(format!("{target_name} not found in archive"))
}

/// Extracts `target_name` (by suffix) from a `.tgz` byte slice.
#[cfg(not(target_os = "windows"))]
fn extract_from_tgz(data: &[u8], target_name: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut tar = Vec::new();
    flate2::read::GzDecoder::new(data)
        .read_to_end(&mut tar)
        .map_err(|e| e.to_string())?;
    let mut pos = 0;
    while pos + 512 <= tar.len() {
        let hdr = &tar[pos..pos + 512];
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        let name_end = hdr[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name = std::str::from_utf8(&hdr[..name_end]).unwrap_or("");
        let size_str = std::str::from_utf8(&hdr[124..136]).unwrap_or("").trim_matches(|c: char| c == '\0' || c == ' ');
        let size = usize::from_str_radix(size_str, 8).unwrap_or(0);
        let typeflag = hdr[156];
        pos += 512;
        if (typeflag == b'0' || typeflag == 0) && (name.ends_with(&format!("/{target_name}")) || name == target_name) {
            return Ok(tar[pos..pos + size].to_vec());
        }
        pos += size.div_ceil(512) * 512;
    }
    Err(format!("{target_name} not found in archive"))
}

/// Ensures the ONNX Runtime dynamic library exists in `<data_dir>/models/`, downloading it if missing.
pub fn ensure_runtime(base_data_dir: &Path) -> Result<PathBuf, String> {
    let dir = models_dir(base_data_dir);
    let lib_name = runtime_filename();
    let dst = dir.join(lib_name);
    if dst.is_file() && std::fs::metadata(&dst).map(|m| m.len() > 1024 * 1024).unwrap_or(false) {
        return Ok(dst);
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let url = runtime_url();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let bytes = rt.block_on(async move {
        let client = crate::proxy::client_builder()
            .user_agent("Oxify/0.2.4")
            .build()
            .map_err(|e| e.to_string())?;
        let resp = client.get(url).send().await.map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("Runtime HTTP {}", resp.status()));
        }
        resp.bytes().await.map_err(|e| e.to_string())
    })?;

    #[cfg(target_os = "windows")]
    let dll = extract_from_zip(&bytes, lib_name)?;
    #[cfg(not(target_os = "windows"))]
    let dll = extract_from_tgz(&bytes, lib_name)?;

    std::fs::write(&dst, &dll).map_err(|e| e.to_string())?;
    Ok(dst)
}

/// Starts downloading `kind` to `path` in the background through the app's proxy.
pub fn start_download(kind: StemModelKind, path: PathBuf) {
    let prog = progress();
    if prog.active.swap(true, Ordering::Relaxed) {
        return;
    }
    prog.downloaded.store(0, Ordering::Relaxed);
    prog.total.store(0, Ordering::Relaxed);
    *prog.error.lock().unwrap() = None;

    let url = kind.url().to_string();
    std::thread::spawn(move || {
        use std::io::Write;
        let res = (|| -> Result<(), String> {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?;
            rt.block_on(async move {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let client = crate::proxy::client_builder()
                    .user_agent("Oxify/0.2.4")
                    .build()
                    .map_err(|e| e.to_string())?;
                let mut resp = client.get(&url).send().await.map_err(|e| e.to_string())?;
                if !resp.status().is_success() {
                    return Err(format!("HTTP {}", resp.status()));
                }
                if let Some(len) = resp.content_length() {
                    prog.total.store(len, Ordering::Relaxed);
                }
                let tmp = path.with_extension("onnx.part");
                let mut file = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
                while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
                    file.write_all(&chunk).map_err(|e| e.to_string())?;
                    prog.downloaded.fetch_add(chunk.len() as u64, Ordering::Relaxed);
                }
                file.flush().map_err(|e| e.to_string())?;
                drop(file);
                std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
                if let Some(data_dir) = path.parent().and_then(|p| p.parent()) {
                    let _ = ensure_runtime(data_dir);
                }
                Ok(())
            })
        })();
        if let Err(err) = res {
            *prog.error.lock().unwrap() = Some(err);
        }
        prog.active.store(false, Ordering::Relaxed);
    });
}
