//! HTDemucs ONNX neural stem separation using `ort` (ONNX Runtime) + `rustfft`.

use crate::stem_model::{self, StemModelKind};
use ndarray::{Array2, Array3};
use oxify_audio::stem::{SeparatedStems, StemShared};
use rustfft::num_complex::Complex32;
use rustfft::FftPlanner;
use std::path::Path;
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
    pub ready_uri: Mutex<Option<String>>,
    pub error: Mutex<Option<String>>,
}

impl SeparationStatus {
    fn new() -> Self {
        Self {
            active: AtomicBool::new(false),
            progress_pct: AtomicU8::new(0),
            ready_uri: Mutex::new(None),
            error: Mutex::new(None),
        }
    }
}

pub fn separation_status() -> &'static SeparationStatus {
    static STATUS: OnceLock<SeparationStatus> = OnceLock::new();
    STATUS.get_or_init(SeparationStatus::new)
}

/// Computes Hann-windowed STFT `[4, 2048, frames]` (L_re, L_im, R_re, R_im) for a stereo chunk.
fn stft_htdemucs(chunk: &[Vec<f32>; 2]) -> Array3<f32> {
    let len = chunk[0].len();
    let pad = N_FFT / 2;
    let frames = (len / HOP_LEN) + 1;
    let mut out = Array3::<f32>::zeros((4, FREQ_BINS, frames));
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(N_FFT);
    let hann: Vec<f32> = (0..N_FFT)
        .map(|i| 0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / N_FFT as f32).cos()))
        .collect();
    let scale = 1.0 / (N_FFT as f32).sqrt();
    let mut buf = vec![Complex32::ZERO; N_FFT];

    for ch in 0..2 {
        for f in 0..frames {
            let center = f * HOP_LEN;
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
            for b in 0..FREQ_BINS {
                out[[ch * 2, b, f]] = buf[b].re * scale;
                out[[ch * 2 + 1, b, f]] = buf[b].im * scale;
            }
        }
    }
    out
}

/// Initializes ONNX Runtime dynamically from `<data_dir>/models` or system PATH.
fn init_ort(data_dir: &Path) -> Result<&'static ort::environment::Environment, String> {
    static INIT: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();
    let res = INIT.get_or_init(|| {
        #[cfg(target_os = "windows")]
        let lib_name = "onnxruntime.dll";
        #[cfg(target_os = "macos")]
        let lib_name = "libonnxruntime.dylib";
        #[cfg(all(unix, not(target_os = "macos")))]
        let lib_name = "libonnxruntime.so";

        let local = stem_model::models_dir(data_dir).join(lib_name);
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

/// Separates interleaved stereo `pcm` (at `sample_rate`) into 4 neural stems using the selected ONNX model.
pub fn separate_pcm(
    data_dir: &Path,
    kind: StemModelKind,
    track_uri: &str,
    pcm: &[f32],
    channels: usize,
    sample_rate: u32,
) -> Result<SeparatedStems, String> {
    let model_file = stem_model::model_path(data_dir, kind);
    if !model_file.is_file() {
        return Err(format!("Model not found: {}", model_file.display()));
    }
    let env = init_ort(data_dir)?;

    let mut session = ort::session::Session::builder(env)
        .map_err(|e| e.to_string())?
        .commit_from_file(&model_file)
        .map_err(|e| format!("Failed to load {}: {e}", kind.filename()))?;

    let ch = channels.max(1);
    let total_frames = pcm.len() / ch;
    let mut left = Vec::with_capacity(total_frames);
    let mut right = Vec::with_capacity(total_frames);
    for i in 0..total_frames {
        left.push(pcm[i * ch]);
        right.push(if ch >= 2 { pcm[i * ch + 1] } else { pcm[i * ch] });
    }

    let mut out_stems: [Vec<f32>; 4] = [
        vec![0.0; total_frames * 2],
        vec![0.0; total_frames * 2],
        vec![0.0; total_frames * 2],
        vec![0.0; total_frames * 2],
    ];

    let two_inputs = session.inputs().len() >= 2;
    let num_chunks = total_frames.div_ceil(CHUNK_SAMPLES).max(1);
    let status = separation_status();

    for c_idx in 0..num_chunks {
        let start = c_idx * CHUNK_SAMPLES;
        let end = (start + CHUNK_SAMPLES).min(total_frames);
        let valid = end - start;

        let mut seg_l = vec![0.0f32; CHUNK_SAMPLES];
        let mut seg_r = vec![0.0f32; CHUNK_SAMPLES];
        seg_l[..valid].copy_from_slice(&left[start..end]);
        seg_r[..valid].copy_from_slice(&right[start..end]);

        let mut wav = Array2::<f32>::zeros((2, CHUNK_SAMPLES));
        wav.row_mut(0).assign(&ndarray::ArrayView1::from(&seg_l));
        wav.row_mut(1).assign(&ndarray::ArrayView1::from(&seg_r));
        let wav_3d = wav.insert_axis(ndarray::Axis(0)).into_dyn();
        let wav_val = ort::value::Tensor::from_array(wav_3d).map_err(|e| e.to_string())?;

        let outputs = if two_inputs {
            let spec = stft_htdemucs(&[seg_l, seg_r]).insert_axis(ndarray::Axis(0)).into_dyn();
            let spec_val = ort::value::Tensor::from_array(spec).map_err(|e| e.to_string())?;
            session
                .run(ort::inputs![wav_val, spec_val])
                .map_err(|e| e.to_string())?
        } else {
            session
                .run(ort::inputs![wav_val])
                .map_err(|e| e.to_string())?
        };

        let (_, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| e.to_string())?;
        let shape = outputs[0].shape();
        // Expected shape: [1, S, 2, CHUNK_SAMPLES] where Demucs order is [drums, bass, other, vocals, (guitar, piano)]
        let s_count = shape.get(1).copied().unwrap_or(4) as usize;
        let stride_s = 2 * CHUNK_SAMPLES;
        // Map Demucs indices -> Oxify StemKind [Vocals=0, Drums=1, Bass=2, Other=3]
        let map_stem = |demucs_idx: usize| -> usize {
            match demucs_idx {
                0 => 1, // Drums
                1 => 2, // Bass
                2 => 3, // Other
                3 => 0, // Vocals
                _ => 3, // 6-stem Guitar/Piano -> Other
            }
        };

        for s in 0..s_count {
            let dst_stem = map_stem(s);
            let base = s * stride_s;
            if base + stride_s > data.len() {
                continue;
            }
            for i in 0..valid {
                let dst = (start + i) * 2;
                out_stems[dst_stem][dst] += data[base + i];
                out_stems[dst_stem][dst + 1] += data[base + CHUNK_SAMPLES + i];
            }
        }

        let pct = (((c_idx + 1) * 100) / num_chunks).min(100) as u8;
        status.progress_pct.store(pct, Ordering::Relaxed);
    }

    let result = SeparatedStems {
        track_uri: track_uri.to_string(),
        sample_rate: if sample_rate > 0 { sample_rate } else { SAMPLE_RATE as u32 },
        stems: out_stems,
    };
    StemShared::global().set_separated(Some(result.clone()));
    *status.ready_uri.lock().unwrap() = Some(track_uri.to_string());
    Ok(result)
}
