//! HTDemucs ONNX neural stem separation using `ort` (ONNX Runtime) + `rustfft`.

use crate::stem_model::{self, StemModelKind};
use ndarray::{Array2, Array3};
use oxify_audio::stem::{SeparatedStems, StemShared};
use rustfft::num_complex::Complex32;
use rustfft::FftPlanner;
use serde::{Deserialize, Serialize};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

const SAMPLE_RATE: usize = 44_100;
const CHUNK_SAMPLES: usize = 343_980; // 7.8s @ 44.1 kHz (standard HTDemucs segment)
const N_FFT: usize = 4096;
const HOP_LEN: usize = 1024;
const FREQ_BINS: usize = N_FFT / 2; // 2048

/// Live status of background neural stem separation.
pub struct SeparationStatus {
    pub active: AtomicBool,
    pub progress_pct: AtomicU8,
    pub phase: Mutex<String>,
    pub ready_uri: Mutex<Option<String>>,
    pub error: Mutex<Option<String>>,
}

impl SeparationStatus {
    fn new() -> Self {
        Self {
            active: AtomicBool::new(false),
            progress_pct: AtomicU8::new(0),
            phase: Mutex::new(String::new()),
            ready_uri: Mutex::new(None),
            error: Mutex::new(None),
        }
    }
}

pub fn separation_status() -> &'static SeparationStatus {
    static STATUS: OnceLock<SeparationStatus> = OnceLock::new();
    STATUS.get_or_init(SeparationStatus::new)
}

const STEM_CACHE_MAGIC: &[u8; 8] = b"OXSTEM01";

/// Metadata for a track whose separated stems are cached on disk.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CachedStemMeta {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub art_url: String,
}

/// On-disk index entry for a cached separated-stems file.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CachedStemEntry {
    pub track_uri: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub art_url: String,
    pub model_idx: usize,
    pub model_label: String,
    pub sample_rate: u32,
    pub frames: usize,
    pub file_name: String,
    pub size_bytes: u64,
    pub created_ms: u64,
}

/// Separate folder in the local app data directory for extracted stems.
pub fn stems_dir(base_data_dir: &Path) -> PathBuf {
    base_data_dir.join("stems")
}

fn stem_cache_key(track_uri: &str, kind: StemModelKind) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in track_uri.as_bytes().iter().chain(b"\0").chain(kind.filename().as_bytes()) {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}.oxstem")
}

fn cache_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn index_path(base_data_dir: &Path) -> PathBuf {
    stems_dir(base_data_dir).join("index.json")
}

fn read_index_unlocked(base_data_dir: &Path) -> Vec<CachedStemEntry> {
    let Ok(bytes) = std::fs::read(index_path(base_data_dir)) else {
        return Vec::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn write_index_unlocked(base_data_dir: &Path, entries: &[CachedStemEntry]) -> Result<(), String> {
    let dir = stems_dir(base_data_dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_vec_pretty(entries).map_err(|e| e.to_string())?;
    let tmp = dir.join("index.json.tmp");
    std::fs::write(&tmp, &json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, index_path(base_data_dir)).map_err(|e| e.to_string())
}

/// Lists all cached stem entries whose `.oxstem` file exists on disk, newest first.
pub fn list_cached_stems(base_data_dir: &Path) -> Vec<CachedStemEntry> {
    let _g = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let dir = stems_dir(base_data_dir);
    let mut entries = read_index_unlocked(base_data_dir);
    entries.retain(|e| dir.join(&e.file_name).is_file());
    entries.sort_by(|a, b| b.created_ms.cmp(&a.created_ms));
    entries
}

/// Returns `(cached_count, total_bytes)` for the stems cache folder.
pub fn cache_stats(base_data_dir: &Path) -> (usize, u64) {
    let entries = list_cached_stems(base_data_dir);
    let total = entries.iter().map(|e| e.size_bytes).sum();
    (entries.len(), total)
}

/// Returns true if separated stems for `(track_uri, kind)` exist on disk.
pub fn has_cached_stems(base_data_dir: &Path, kind: StemModelKind, track_uri: &str) -> bool {
    let file_name = stem_cache_key(track_uri, kind);
    stems_dir(base_data_dir).join(file_name).is_file()
}

/// Loads cached separated stems from disk into `SeparatedStems` if present.
pub fn load_cached_stems(
    base_data_dir: &Path,
    kind: StemModelKind,
    track_uri: &str,
) -> Option<SeparatedStems> {
    let path = stems_dir(base_data_dir).join(stem_cache_key(track_uri, kind));
    let mut f = std::fs::File::open(path).ok()?;
    let mut header = [0u8; 20];
    f.read_exact(&mut header).ok()?;
    if &header[0..8] != STEM_CACHE_MAGIC {
        return None;
    }
    let sample_rate = u32::from_le_bytes(header[8..12].try_into().ok()?);
    let frames = u64::from_le_bytes(header[12..20].try_into().ok()?) as usize;
    let floats_per_stem = frames.checked_mul(2)?;
    let bytes_per_stem = floats_per_stem.checked_mul(4)?;
    let mut stems: [Vec<f32>; 4] = Default::default();
    let mut buf = Vec::with_capacity(bytes_per_stem);
    for stem in &mut stems {
        buf.resize(bytes_per_stem, 0);
        f.read_exact(&mut buf).ok()?;
        let mut out = Vec::with_capacity(floats_per_stem);
        for chunk in buf.chunks_exact(4) {
            out.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
        }
        *stem = out;
    }
    Some(SeparatedStems {
        track_uri: track_uri.to_string(),
        sample_rate,
        stems,
    })
}

/// Saves separated stems to `stems_dir` and updates `index.json`.
pub fn save_cached_stems(
    base_data_dir: &Path,
    kind: StemModelKind,
    meta: &CachedStemMeta,
    stems: &SeparatedStems,
) -> Result<(), String> {
    let dir = stems_dir(base_data_dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file_name = stem_cache_key(&stems.track_uri, kind);
    let path = dir.join(&file_name);
    let tmp = dir.join(format!("{file_name}.tmp"));

    let frames = stems.stems[0].len() / 2;
    {
        let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        f.write_all(STEM_CACHE_MAGIC).map_err(|e| e.to_string())?;
        f.write_all(&stems.sample_rate.to_le_bytes()).map_err(|e| e.to_string())?;
        f.write_all(&(frames as u64).to_le_bytes()).map_err(|e| e.to_string())?;
        let mut raw = Vec::with_capacity(frames * 8);
        for stem in &stems.stems {
            raw.clear();
            for &s in stem.iter().take(frames * 2) {
                raw.extend_from_slice(&s.to_le_bytes());
            }
            f.write_all(&raw).map_err(|e| e.to_string())?;
        }
        f.flush().map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    let size_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let created_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    let _g = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = read_index_unlocked(base_data_dir);
    entries.retain(|e| e.file_name != file_name);
    entries.push(CachedStemEntry {
        track_uri: stems.track_uri.clone(),
        title: meta.title.clone(),
        artist: meta.artist.clone(),
        album: meta.album.clone(),
        duration_ms: meta.duration_ms,
        art_url: meta.art_url.clone(),
        model_idx: kind.index(),
        model_label: kind.label().to_string(),
        sample_rate: stems.sample_rate,
        frames,
        file_name,
        size_bytes,
        created_ms,
    });
    write_index_unlocked(base_data_dir, &entries)
}

/// Returns true if any cached stems exist on disk for `track_uri`.
pub fn has_any_cached_stems_for_uri(base_data_dir: &Path, track_uri: &str) -> bool {
    let _g = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let dir = stems_dir(base_data_dir);
    read_index_unlocked(base_data_dir)
        .into_iter()
        .any(|e| e.track_uri == track_uri && dir.join(&e.file_name).is_file())
}

/// Deletes all cached stem files on disk for `track_uri` and clears active stems if matching.
pub fn delete_cached_stems_for_uri(base_data_dir: &Path, track_uri: &str) -> Result<(), String> {
    let _g = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let dir = stems_dir(base_data_dir);
    let mut entries = read_index_unlocked(base_data_dir);
    for e in entries.iter().filter(|e| e.track_uri == track_uri) {
        let path = dir.join(&e.file_name);
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
    }
    entries.retain(|e| e.track_uri != track_uri);
    write_index_unlocked(base_data_dir, &entries)?;
    if let Some(sep) = StemShared::global().separated() {
        if sep.track_uri == track_uri {
            StemShared::global().set_separated(None);
            *separation_status().ready_uri.lock().unwrap() = None;
        }
    }
    Ok(())
}

/// Deletes a single cached stem entry by `file_name`.
pub fn delete_cached_stem(base_data_dir: &Path, file_name: &str) -> Result<(), String> {
    let _g = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = stems_dir(base_data_dir).join(file_name);
    if path.exists() {
        std::fs::remove_file(&path).map_err(|e| e.to_string())?;
    }
    let mut entries = read_index_unlocked(base_data_dir);
    let deleted_uris: Vec<String> = entries
        .iter()
        .filter(|e| e.file_name == file_name)
        .map(|e| e.track_uri.clone())
        .collect();
    entries.retain(|e| e.file_name != file_name);
    write_index_unlocked(base_data_dir, &entries)?;
    if let Some(sep) = StemShared::global().separated() {
        if deleted_uris.iter().any(|u| u == &sep.track_uri) {
            StemShared::global().set_separated(None);
            *separation_status().ready_uri.lock().unwrap() = None;
        }
    }
    Ok(())
}

/// Deletes all cached stems from the local `stems` folder and clears active separated stems.
pub fn delete_all_cached_stems(base_data_dir: &Path) -> Result<(), String> {
    let _g = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let dir = stems_dir(base_data_dir);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    StemShared::global().set_separated(None);
    *separation_status().ready_uri.lock().unwrap() = None;
    Ok(())
}

/// Computes Hann-windowed STFT `[4, bins, frames]` (L_re, L_im, R_re, R_im) for a stereo chunk.
/// `center_offset` is `HOP_LEN / 2` (512) for HTDemucs (`bins == 2048`) to match `HTDemucs._spec`,
/// and `0` for standard centered STFT (`bins == 2049`, SCNet).
fn stft_spec(chunk: &[Vec<f32>; 2], bins: usize, center_offset: usize) -> Array3<f32> {
    let len = chunk[0].len();
    let pad = N_FFT / 2;
    let frames = (len / HOP_LEN) + 1;
    let mut out = Array3::<f32>::zeros((4, bins, frames));
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(N_FFT);
    let hann: Vec<f32> = (0..N_FFT)
        .map(|i| 0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / N_FFT as f32).cos()))
        .collect();
    let scale = 1.0 / (N_FFT as f32).sqrt();
    let mut buf = vec![Complex32::ZERO; N_FFT];

    for ch in 0..2 {
        for f in 0..frames {
            let center = f * HOP_LEN + center_offset;
            for i in 0..N_FFT {
                let idx = center + i;
                let s = if idx >= pad && idx - pad < len {
                    chunk[ch][idx - pad]
                } else {
                    0.0
                };
                buf[i] = Complex32::new(s * hann[i], 0.0);
            }
            fft.process(&mut buf);
            for b in 0..bins {
                out[[ch * 2, b, f]] = buf[b].re * scale;
                out[[ch * 2 + 1, b, f]] = buf[b].im * scale;
            }
        }
    }
    out
}

/// Computes inverse STFT (overlap-add) from `[4, bins, frames]` (L_re, L_im, R_re, R_im) into stereo `[L, R]` of length `len`.
fn istft_spec(spec: &[f32], bins: usize, frames: usize, len: usize, center_offset: usize) -> [Vec<f32>; 2] {
    let pad = N_FFT / 2;
    let mut planner = FftPlanner::<f32>::new();
    let ifft = planner.plan_fft_inverse(N_FFT);
    let hann: Vec<f32> = (0..N_FFT)
        .map(|i| 0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / N_FFT as f32).cos()))
        .collect();
    let scale = 1.0 / (N_FFT as f32).sqrt();
    let mut out = [vec![0.0f32; len], vec![0.0f32; len]];
    let mut win_sum = vec![0.0f32; len];
    let mut buf = vec![Complex32::ZERO; N_FFT];
    let plane_stride = bins * frames;

    for ch in 0..2 {
        win_sum.fill(0.0);
        for f in 0..frames {
            buf.fill(Complex32::ZERO);
            let re_base = (ch * 2) * plane_stride;
            let im_base = (ch * 2 + 1) * plane_stride;
            for b in 0..bins {
                let off = b * frames + f;
                let re = spec[re_base + off];
                let im = if b == 0 || b == N_FFT / 2 { 0.0 } else { spec[im_base + off] };
                let c = Complex32::new(
                    if re.is_finite() { re } else { 0.0 },
                    if im.is_finite() { im } else { 0.0 },
                );
                buf[b] = c;
                if b > 0 && b < N_FFT / 2 {
                    buf[N_FFT - b] = c.conj();
                }
            }
            ifft.process(&mut buf);
            let center = f * HOP_LEN + center_offset;
            for i in 0..N_FFT {
                let idx = center + i;
                if idx >= pad && idx - pad < len {
                    let dst = idx - pad;
                    let w = hann[i];
                    out[ch][dst] += buf[i].re * scale * w;
                    win_sum[dst] += w * w;
                }
            }
        }
        for i in 0..len {
            if win_sum[i] > 1e-6 {
                out[ch][i] /= win_sum[i];
            }
        }
    }
    out
}

/// Initializes ONNX Runtime dynamically from `<data_dir>/models` (auto-downloading if missing) or system PATH.
fn init_ort(data_dir: &Path) -> Result<&'static ort::environment::Environment, String> {
    static INIT: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();
    let res = INIT.get_or_init(|| {
        let lib_name = stem_model::runtime_filename();
        let local = stem_model::ensure_runtime(data_dir).unwrap_or_else(|_| stem_model::models_dir(data_dir).join(lib_name));
        if local.is_file() {
            return ort::init_from(&local)
                .map_err(|e| format!("Failed to load {}: {e}", local.display()))?
                .build()
                .map_err(|e| format!("Failed to init ORT: {e}"));
        }
        ort::init_from(lib_name)
            .map_err(|e| format!("ONNX Runtime ({lib_name}) not found: {e}"))?
            .build()
            .map_err(|e| format!("Failed to init ORT: {e}"))
    });
    res.as_ref().map_err(Clone::clone)
}

/// Linearly resamples a channel from `src_rate` to `dst_rate`.
fn resample_chan(src: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    if src_rate == dst_rate || src_rate == 0 || src.is_empty() {
        return src.to_vec();
    }
    let ratio = src_rate as f64 / dst_rate as f64;
    let out_len = ((src.len() as f64) / ratio).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = pos.floor() as usize;
        let frac = (pos - idx as f64) as f32;
        let a = src[idx.min(src.len() - 1)];
        let b = src[(idx + 1).min(src.len() - 1)];
        out.push(a + (b - a) * frac);
    }
    out
}

/// Separates interleaved stereo `pcm` (at `sample_rate`) into 4 neural stems using the selected ONNX model.
pub fn separate_pcm(
    data_dir: &Path,
    kind: StemModelKind,
    track_uri: &str,
    pcm: &[f32],
    channels: usize,
    sample_rate: u32,
) -> Result<SeparatedStems, String> {
    let status = separation_status();
    if status.active.swap(true, Ordering::Relaxed) {
        return Err("Separation already in progress".into());
    }
    status.progress_pct.store(0, Ordering::Relaxed);
    *status.phase.lock().unwrap() = "Preparing AI runtime…".to_string();
    *status.error.lock().unwrap() = None;

    let res = (|| -> Result<SeparatedStems, String> {
        let model_file = stem_model::model_path(data_dir, kind);
        if !model_file.is_file() {
            return Err(format!("Model not found: {}", model_file.display()));
        }
        let env = init_ort(data_dir)?;

        *status.phase.lock().unwrap() = format!("Loading {}…", kind.filename());
        let mut session = ort::session::Session::builder(env)
            .map_err(|e| e.to_string())?
            .commit_from_file(&model_file)
            .map_err(|e| format!("Failed to load {}: {e}", kind.filename()))?;
        *status.phase.lock().unwrap() = "Separating AI stems…".to_string();

        let ch = channels.max(1);
        let raw_frames = pcm.len() / ch;
        let mut raw_l = Vec::with_capacity(raw_frames);
        let mut raw_r = Vec::with_capacity(raw_frames);
        for i in 0..raw_frames {
            raw_l.push(pcm[i * ch]);
            raw_r.push(if ch >= 2 { pcm[i * ch + 1] } else { pcm[i * ch] });
        }
        let left = resample_chan(&raw_l, sample_rate, SAMPLE_RATE as u32);
        let right = resample_chan(&raw_r, sample_rate, SAMPLE_RATE as u32);
        let total_frames = left.len();

        let mut out_stems: [Vec<f32>; 4] = [
            vec![0.0; total_frames * 2],
            vec![0.0; total_frames * 2],
            vec![0.0; total_frames * 2],
            vec![0.0; total_frames * 2],
        ];

        let is_scnet = matches!(kind, StemModelKind::ScNet);
        let chunk_samples = if is_scnet { 337 * HOP_LEN } else { CHUNK_SAMPLES };
        let two_inputs = session.inputs().len() >= 2;
        let num_chunks = total_frames.div_ceil(chunk_samples).max(1);

        for c_idx in 0..num_chunks {
            let start = c_idx * chunk_samples;
            let end = (start + chunk_samples).min(total_frames);
            let valid = end - start;

            let mut seg_l = vec![0.0f32; chunk_samples];
            let mut seg_r = vec![0.0f32; chunk_samples];
            seg_l[..valid].copy_from_slice(&left[start..end]);
            seg_r[..valid].copy_from_slice(&right[start..end]);

            // SCNet expects a normalized [1, 4, 2049, 338] complex spectrum input and outputs [1, 4, 4, 2049, 338].
            let mut gain_scale = 1.0f32;
            let outputs = if is_scnet {
                let energy: f32 = seg_l.iter().chain(seg_r.iter()).map(|&x| x * x).sum();
                let rms = (energy / (chunk_samples * 2) as f32).sqrt();
                if rms > 1e-5 {
                    gain_scale = rms;
                    for x in &mut seg_l {
                        *x /= rms;
                    }
                    for x in &mut seg_r {
                        *x /= rms;
                    }
                }
                let spec = stft_spec(&[seg_l, seg_r], FREQ_BINS + 1, 0)
                    .insert_axis(ndarray::Axis(0))
                    .into_dyn();
                let spec_val = ort::value::Tensor::from_array(spec).map_err(|e| e.to_string())?;
                session
                    .run(ort::inputs![spec_val])
                    .map_err(|e| e.to_string())?
            } else {
                let mut wav = Array2::<f32>::zeros((2, chunk_samples));
                wav.row_mut(0).assign(&ndarray::ArrayView1::from(&seg_l));
                wav.row_mut(1).assign(&ndarray::ArrayView1::from(&seg_r));
                let wav_3d = wav.insert_axis(ndarray::Axis(0)).into_dyn();
                let wav_val = ort::value::Tensor::from_array(wav_3d).map_err(|e| e.to_string())?;

                if two_inputs {
                    let spec = stft_spec(&[seg_l, seg_r], FREQ_BINS, HOP_LEN / 2)
                        .insert_axis(ndarray::Axis(0))
                        .into_dyn();
                    let spec_val = ort::value::Tensor::from_array(spec).map_err(|e| e.to_string())?;
                    session
                        .run(ort::inputs![wav_val, spec_val])
                        .map_err(|e| e.to_string())?
                } else {
                    session
                        .run(ort::inputs![wav_val])
                        .map_err(|e| e.to_string())?
                }
            };

            let map_stem = |demucs_idx: usize| -> usize {
                match demucs_idx {
                    0 => 1, // Drums
                    1 => 2, // Bass
                    2 => 3, // Other / Samples
                    3 => 0, // Vocals
                    _ => 3, // 6-stem Guitar/Piano -> Samples
                }
            };

            // HTDemucs/SCNet ONNX models may output a 4D time-domain tensor [1, S, 2, chunk_samples]
            // and/or a 5D frequency-domain tensor [1, S, 4, bins, frames] (2048 or 2049) that must be ISTFT'd and summed.
            for out_idx in 0..outputs.len() {
                let shape = outputs[out_idx].shape().to_vec();
                let Ok((_, data)) = outputs[out_idx].try_extract_tensor::<f32>() else {
                    continue;
                };
                if shape.len() == 4 && shape.get(2).copied() == Some(2) {
                    let s_count = shape[1] as usize;
                    let t_len = shape[3] as usize;
                    let stride_s = 2 * t_len;
                    for s in 0..s_count {
                        let dst_stem = map_stem(s);
                        let base = s * stride_s;
                        if base + stride_s > data.len() {
                            continue;
                        }
                        for i in 0..valid.min(t_len) {
                            let dst = (start + i) * 2;
                            let sl = data[base + i] * gain_scale;
                            let sr = data[base + t_len + i] * gain_scale;
                            if sl.is_finite() {
                                out_stems[dst_stem][dst] += sl;
                            }
                            if sr.is_finite() {
                                out_stems[dst_stem][dst + 1] += sr;
                            }
                        }
                    }
                } else if shape.len() == 5
                    && shape.get(2).copied() == Some(4)
                    && matches!(shape.get(3).copied(), Some(b) if b == FREQ_BINS as i64 || b == (FREQ_BINS + 1) as i64)
                {
                    let s_count = shape[1] as usize;
                    let bins = shape[3] as usize;
                    let frames = shape[4] as usize;
                    let stride_s = 4 * bins * frames;
                    for s in 0..s_count {
                        let dst_stem = map_stem(s);
                        let base = s * stride_s;
                        if base + stride_s > data.len() {
                            continue;
                        }
                        let center_offset = if bins == FREQ_BINS { HOP_LEN / 2 } else { 0 };
                        let [il, ir] = istft_spec(&data[base..base + stride_s], bins, frames, chunk_samples, center_offset);
                        for i in 0..valid {
                            let dst = (start + i) * 2;
                            out_stems[dst_stem][dst] += il[i] * gain_scale;
                            out_stems[dst_stem][dst + 1] += ir[i] * gain_scale;
                        }
                    }
                }
            }

            let pct = (((c_idx + 1) * 100) / num_chunks).min(100) as u8;
            status.progress_pct.store(pct, Ordering::Relaxed);
        }

        let result = SeparatedStems {
            track_uri: track_uri.to_string(),
            sample_rate: SAMPLE_RATE as u32,
            stems: out_stems,
        };
        StemShared::global().set_separated(Some(result.clone()));
        *status.ready_uri.lock().unwrap() = Some(track_uri.to_string());
        Ok(result)
    })();

    if let Err(ref err) = res {
        *status.error.lock().unwrap() = Some(err.clone());
    }
    status.active.store(false, Ordering::Relaxed);
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stft_istft_roundtrip_aligned_for_htdemucs_and_scnet() {
        let len = 8192usize;
        let l: Vec<f32> = (0..len).map(|i| (i as f32 * 0.015).sin() * 0.5).collect();
        let r: Vec<f32> = (0..len).map(|i| (i as f32 * 0.021).cos() * 0.5).collect();

        for (bins, offset) in [(FREQ_BINS, HOP_LEN / 2), (FREQ_BINS + 1, 0)] {
            let spec = stft_spec(&[l.clone(), r.clone()], bins, offset);
            let frames = spec.shape()[2];
            let [ol, or] = istft_spec(spec.as_slice().unwrap(), bins, frames, len, offset);
            for i in 1024..(len - 1024) {
                assert!((ol[i] - l[i]).abs() < 1e-3, "L mismatch at {i} (offset={offset})");
                assert!((or[i] - r[i]).abs() < 1e-3, "R mismatch at {i} (offset={offset})");
            }
        }
    }

    #[test]
    fn stem_cache_roundtrip_and_delete() {
        let dir = std::env::temp_dir().join(format!("oxify_stem_cache_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let stems = SeparatedStems {
            track_uri: "spotify:track:test123".to_string(),
            sample_rate: 44_100,
            stems: [
                vec![0.1, -0.1, 0.2, -0.2],
                vec![0.3, -0.3, 0.4, -0.4],
                vec![0.5, -0.5, 0.6, -0.6],
                vec![0.7, -0.7, 0.8, -0.8],
            ],
        };
        let meta = CachedStemMeta {
            title: "Test Track".to_string(),
            artist: "Test Artist".to_string(),
            album: "Test Album".to_string(),
            duration_ms: 1000,
            art_url: String::new(),
        };

        save_cached_stems(&dir, StemModelKind::HtDemucs, &meta, &stems).unwrap();
        assert!(has_cached_stems(&dir, StemModelKind::HtDemucs, "spotify:track:test123"));
        assert!(has_any_cached_stems_for_uri(&dir, "spotify:track:test123"));
        let loaded = load_cached_stems(&dir, StemModelKind::HtDemucs, "spotify:track:test123").unwrap();
        assert_eq!(loaded.sample_rate, 44_100);
        assert_eq!(loaded.stems, stems.stems);

        let entries = list_cached_stems(&dir);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "Test Track");

        let (count, bytes) = cache_stats(&dir);
        assert_eq!(count, 1);
        assert!(bytes > 20);

        delete_cached_stems_for_uri(&dir, "spotify:track:test123").unwrap();
        assert!(!has_any_cached_stems_for_uri(&dir, "spotify:track:test123"));
        assert_eq!(list_cached_stems(&dir).len(), 0);

        save_cached_stems(&dir, StemModelKind::HtDemucs, &meta, &stems).unwrap();
        delete_all_cached_stems(&dir).unwrap();
        assert!(!has_cached_stems(&dir, StemModelKind::HtDemucs, "spotify:track:test123"));
        assert_eq!(list_cached_stems(&dir).len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
