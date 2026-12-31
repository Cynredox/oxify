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

/// Computes inverse STFT (overlap-add) from `[4, 2048, frames]` (L_re, L_im, R_re, R_im) into stereo `[L, R]` of length `len`.
fn istft_htdemucs(spec: &[f32], frames: usize, len: usize) -> [Vec<f32>; 2] {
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
    let plane_stride = FREQ_BINS * frames;

    for ch in 0..2 {
        win_sum.fill(0.0);
        for f in 0..frames {
            buf.fill(Complex32::ZERO);
            let re_base = (ch * 2) * plane_stride;
            let im_base = (ch * 2 + 1) * plane_stride;
            for b in 0..FREQ_BINS {
                let off = b * frames + f;
                let c = Complex32::new(spec[re_base + off], spec[im_base + off]);
                buf[b] = c;
                if b > 0 && b < FREQ_BINS {
                    buf[N_FFT - b] = c.conj();
                }
            }
            ifft.process(&mut buf);
            let center = f * HOP_LEN;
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

        let two_inputs = session.inputs().len() >= 2;
        let num_chunks = total_frames.div_ceil(CHUNK_SAMPLES).max(1);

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

            let map_stem = |demucs_idx: usize| -> usize {
                match demucs_idx {
                    0 => 1, // Drums
                    1 => 2, // Bass
                    2 => 3, // Other / Samples
                    3 => 0, // Vocals
                    _ => 3, // 6-stem Guitar/Piano -> Samples
                }
            };

            // HTDemucs ONNX models may output a 4D time-domain tensor [1, S, 2, CHUNK_SAMPLES]
            // and/or a 5D frequency-domain tensor [1, S, 4, FREQ_BINS, frames] that must be ISTFT'd and summed.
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
                            out_stems[dst_stem][dst] += data[base + i];
                            out_stems[dst_stem][dst + 1] += data[base + t_len + i];
                        }
                    }
                } else if shape.len() == 5 && shape.get(2).copied() == Some(4) && shape.get(3).copied() == Some(FREQ_BINS as i64) {
                    let s_count = shape[1] as usize;
                    let frames = shape[4] as usize;
                    let stride_s = 4 * FREQ_BINS * frames;
                    for s in 0..s_count {
                        let dst_stem = map_stem(s);
                        let base = s * stride_s;
                        if base + stride_s > data.len() {
                            continue;
                        }
                        let [il, ir] = istft_htdemucs(&data[base..base + stride_s], frames, CHUNK_SAMPLES);
                        for i in 0..valid {
                            let dst = (start + i) * 2;
                            out_stems[dst_stem][dst] += il[i];
                            out_stems[dst_stem][dst + 1] += ir[i];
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
