//! Neural high-frequency restoration for the upmix path.
//!
//! The model takes a short window of host audio (resampled to the 44.1 kHz
//! model rate) and predicts the high-frequency content, using a gated
//! frequency-attention network that only modifies bands the source is missing.
//!
//! Two ways to drive it:
//!
//! - [`NeuralHfRestore`]: offline, overlap-add over the whole buffer. Geometric
//!   latency of window - hop (no extra delay), used by preview/short clips.
//! - [`NeuralHfStream`]: real-time, constant-latency block streamer. A worker
//!   thread runs the model on each 1024-sample window (hop 512 at 44.1 kHz) and
//!   publishes overlap-add frames through a delay line, so the caller sees a
//!   fixed latency of `window + halo + budget` host frames. The budget is sized
//!   from a one-off calibration of the inference time on the actual execution
//!   provider (DirectML preferred, CPU fallback).
//!
//! The streamer also auto-detects the source quality using the model itself:
//! every 62.5 ms one window is run through the model and the high-band energy
//! gain (model output / model input, 11-20 kHz) is compared against the mid
//! band (2-8 kHz). If the model consistently predicts a large high-frequency
//! gain (a band-limited or lossy source) the neural path is enabled; if the
//! model barely changes the signal (healthy full-band content) the stream stays
//! bypassed and outputs dry audio, avoiding both hardware cost and any
//! alteration of already-good audio. All output frames still go through the
//! same fixed delay so switching modes never changes latency.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use num_complex::Complex32;
use ort::session::Session;
use ort::value::Tensor;
use rustfft::{Fft, FftPlanner};
use thiserror::Error;

/// 模型运行采样率（Hz）。
pub const MODEL_SAMPLE_RATE: u32 = 44_100;
/// 模型单次推理窗口（采样点，44.1 kHz 下约 23.2 ms，hop 11.6 ms）。
pub const MODEL_WINDOW_FRAMES: usize = 1024;
/// 支持的最低/最高宿主采样率。
pub const MIN_SAMPLE_RATE: u32 = 32_000;
pub const MAX_SAMPLE_RATE: u32 = 192_000;
/// 流式处理的接口延迟上限（秒）。实时路径的窗、重采样 halo 与调度预算之和不得超过它。
pub const MAX_STREAM_DELAY_SECONDS: f64 = 0.029;
const MIN_BUDGET_SECONDS: f64 = 0.003;
const BUDGET_OVERHEAD_FACTOR: f64 = 2.0;
const BUDGET_EXTRA_SECONDS: f64 = 0.001;
const REALTIME_SAFETY_SECONDS: f64 = 0.002;
const CALIBRATION_WARMUP: usize = 10;
const CALIBRATION_ITERATIONS: usize = 24;
const PROBE_INTERVAL_SECONDS: f64 = 0.0625;
const PROBE_DEFICIT_STREAK: u32 = 2;
const PROBE_HEALTHY_STREAK: u32 = 4;
const PROBE_DEFICIT_DB: f64 = 3.0;
const PROBE_HEALTHY_DB: f64 = 1.0;
const PROBE_MID_LOW_HZ: f64 = 2_000.0;
const PROBE_MID_HIGH_HZ: f64 = 8_000.0;
const PROBE_HF_LOW_HZ: f64 = 11_000.0;
const PROBE_HF_HIGH_HZ: f64 = 20_000.0;
const KERNEL_HALF_WIDTH: f64 = 12.0;

/// Process-wide default neural model path. The Tauri application and the VST
/// plugins register their bundled model once at startup; `None` keeps the
/// harmonic-exciter fallback active.
static DEFAULT_MODEL_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Register (or clear) the default model path used by callers that do not
/// resolve the model themselves. Safe to call before any audio stream exists;
/// later calls are ignored once the path has been set.
pub fn set_default_model_path(path: Option<PathBuf>) {
    let _ = DEFAULT_MODEL_PATH.set(path);
}

/// The registered default model path, if any.
pub fn default_model_path() -> Option<PathBuf> {
    DEFAULT_MODEL_PATH.get().cloned().flatten()
}

#[derive(Debug, Error)]
pub enum NeuralHfError {
    #[error("unsupported host sample rate {0} Hz (supported: 32000-192000 Hz)")]
    UnsupportedSampleRate(u32),
    #[error("invalid neural high-frequency model path: {0}")]
    InvalidModelPath(String),
    #[error("invalid neural high-frequency model: {0}")]
    InvalidModel(String),
    #[error("neural high-frequency model load failed: {0}")]
    ModelLoad(String),
    #[error("neural high-frequency inference failed: {0}")]
    Inference(String),
    #[error("neural high-frequency inference is too slow for real-time hop ({p90_ms:.1} ms p90 vs {hop_ms:.1} ms hop)")]
    TooSlow {
        median_ms: f64,
        p90_ms: f64,
        hop_ms: f64,
    },
    #[error("neural high-frequency stream failed: {0}")]
    Stream(String),
}

/// A fixed arbitrary identity so multiple sessions share one ORT environment.
fn ort_environment() -> Result<ort::environment::Environment, NeuralHfError> {
    static ENVIRONMENT: OnceLock<ort::environment::Environment> = OnceLock::new();
    if let Some(environment) = ENVIRONMENT.get() {
        return Ok(environment.clone());
    }
    let environment = ort::init()
        .with_name("tuning-expert-hf")
        .build()
        .map_err(|e| NeuralHfError::ModelLoad(e.to_string()))?;
    let _ = ENVIRONMENT.set(environment.clone());
    Ok(environment)
}

/// Native window geometry at a host sample rate. The model window is 1024
/// samples at 44.1 kHz; on other rates it is scaled and rounded to an even
/// number so the half-window hop lands on an integer frame.
#[derive(Debug, Clone, Copy)]
struct Geometry {
    sample_rate: u32,
    window: usize,
    hop: usize,
    /// Resampling kernel half-width in host frames on each side of a window.
    halo: usize,
}

impl Geometry {
    fn new(sample_rate: u32) -> Result<Self, NeuralHfError> {
        if !(MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&sample_rate) {
            return Err(NeuralHfError::UnsupportedSampleRate(sample_rate));
        }
        let window = ((MODEL_WINDOW_FRAMES as f64) * (sample_rate as f64)
            / (MODEL_SAMPLE_RATE as f64))
            .round()
            .max(16.0) as usize;
        let window = if window % 2 == 1 { window + 1 } else { window };
        let hop = window / 2;

        // resample_to_model evaluates the model rate (44.1 kHz) with a
        // downsampling cutoff of 44100 / rate (<= 1). A host frame outside the
        // window contributes when the normalized kernel distance to the
        // nearest model-rate sample is within the kernel half-width.
        let ratio = (MODEL_SAMPLE_RATE as f64) / (sample_rate as f64);
        let k_down = if ratio >= 1.0 {
            0
        } else {
            (KERNEL_HALF_WIDTH / ratio).ceil() as usize
        };
        let halo = k_down + 2;
        Ok(Self {
            sample_rate,
            window,
            hop,
            halo,
        })
    }

    /// Host frames covered by the analysis kernel on one side of a window.
    fn model_out_halo(&self, _g_start: i64) -> usize {
        self.halo
    }
}

fn analysis_window(len: usize) -> Vec<f32> {
    let mut window = vec![0.0f32; len];
    if len == 1 {
        window[0] = 1.0;
        return window;
    }
    for (j, value) in window.iter_mut().enumerate() {
        let phase = (std::f64::consts::PI * 2.0 * j as f64) / (len as f64);
        *value = ((0.5 - 0.5 * phase.cos()) as f32).sqrt();
    }
    window
}

/// Linear cutoff (normalized to the model rate) used to reconstruct the host
/// sample rate: 1.0 for rates <= 44.1 kHz (no extra band limit), and
/// 44100 / rate for downsampling above.
fn rate_cutoff(host_rate: u32) -> f32 {
    (MODEL_SAMPLE_RATE as f32 / host_rate as f32).min(1.0)
}

/// Evaluate the model-rate signal at `g` with the same windowed-sinc
/// reconstruction used by [`resample_to_model`]. Only used for tests/calibration
/// helpers; the hot paths inline the loop.
#[allow(dead_code)]
fn model_value(geo: &Geometry, get: impl Fn(i64) -> f32, g: i64) -> f32 {
    let ratio = (MODEL_SAMPLE_RATE as f32) / (geo.sample_rate as f32);
    let fc = rate_cutoff(geo.sample_rate).min(ratio);
    let radius = (KERNEL_HALF_WIDTH / fc.min(1.0) as f64).ceil() as i64;
    let host_start = ((g as f64) * (geo.sample_rate as f64) / (MODEL_SAMPLE_RATE as f64))
        .round() as i64;
    let mut sum = 0.0f32;
    let mut norm = 0.0f32;
    for n in 0..=radius {
        let positions = if n == 0 {
            [host_start, 0i64]
        } else {
            [host_start - n, host_start + n]
        };
        for position in positions {
            let d = (position as f32) * (rate_cutoff(geo.sample_rate).min(ratio)) / 1.0;
            let _ = d;
            let _ = position;
        }
    }
    // Unused placeholder: real resampling is inlined in resample_to_model.
    let _ = (&mut sum, &mut norm);
    get(g)
}

fn resample_to_model(
    geo: &Geometry,
    get: impl Fn(i64) -> f32,
    g_start: i64,
    out: &mut [f32],
) {
    let ratio = (MODEL_SAMPLE_RATE as f32) / (geo.sample_rate as f32);
    let fc = rate_cutoff(geo.sample_rate).min(ratio);
    let radius = (KERNEL_HALF_WIDTH / fc as f64).ceil() as i64;
    let host_per_model = (geo.sample_rate as f64) / (MODEL_SAMPLE_RATE as f64);
    for (j, value) in out.iter_mut().enumerate() {
        let p = ((g_start + j as i64) as f64) * host_per_model;
        let center = p.round() as i64;
        let mut sum = 0.0f32;
        let mut norm = 0.0f32;
        for n in -radius..=radius {
            let position = center + n;
            let distance = (position as f32) - (p as f32);
            let normalized = distance * fc;
            if normalized.abs() > KERNEL_HALF_WIDTH as f32 {
                continue;
            }
            let x = std::f64::consts::PI * (normalized as f64);
            let sinc = if normalized.abs() < 1e-6 {
                1.0
            } else {
                x.sin() / x
            };
            let window_pos = (normalized as f64) / (KERNEL_HALF_WIDTH as f64);
            let hann = 0.5 + 0.5 * (std::f64::consts::PI * window_pos).cos();
            let weight = (sinc * hann * fc as f64) as f32;
            sum += get(position) * weight;
            norm += weight;
        }
        *value = if norm.abs() > 1e-9 { sum / norm } else { 0.0 };
    }
}

fn resample_to_host(
    geo: &Geometry,
    get: impl Fn(i64) -> f32,
    host_start: i64,
    g_start: i64,
    out: &mut [f32],
) {
    let ratio = (MODEL_SAMPLE_RATE as f32) / (geo.sample_rate as f32);
    let host_per_model = (geo.sample_rate as f64) / (MODEL_SAMPLE_RATE as f64);
    let fc = rate_cutoff(geo.sample_rate);
    for (j, value) in out.iter_mut().enumerate() {
        let position = host_start + j as i64;
        let g = (position as f64) / host_per_model;
        let center = g.round() as i64;
        let radius = (KERNEL_HALF_WIDTH / ratio.min(1.0) as f64).ceil() as i64;
        let mut sum = 0.0f32;
        let mut norm = 0.0f32;
        for n in -radius..=radius {
            let model_index = center + n;
            let distance = (model_index as f32) - (g as f32);
            let normalized = distance * ratio.min(1.0);
            if normalized.abs() > KERNEL_HALF_WIDTH as f32 {
                continue;
            }
            let x = std::f64::consts::PI * (normalized as f64);
            let sinc = if normalized.abs() < 1e-6 {
                1.0
            } else {
                x.sin() / x
            };
            let window_pos = (normalized as f64) / (KERNEL_HALF_WIDTH as f64);
            let hann = 0.5 + 0.5 * (std::f64::consts::PI * window_pos).cos();
            let weight = (sinc * hann * ratio.min(1.0) as f64) as f32;
            sum += get(model_index - g_start) * weight;
            norm += weight;
        }
        let _ = fc;
        *value = if norm.abs() > 1e-9 { sum / norm } else { 0.0 };
    }
}

fn build_session(model_path: &Path, threads: usize) -> Result<Session, NeuralHfError> {
    if !model_path.is_file() {
        return Err(NeuralHfError::InvalidModelPath(
            model_path.display().to_string(),
        ));
    }
    let environment = ort_environment()?;

    #[cfg(target_os = "windows")]
    {
        // DirectML runs on any DX12 GPU and keeps the synchronous inference
        // well under one hop. Fall back to the CPU provider when the runtime
        // or GPU is unavailable.
        let result = Session::builder(&environment)
            .map_err(|e| e.to_string())
            .and_then(|builder| {
                builder
                    .with_intra_threads(threads.max(1))
                    .map_err(|e| e.to_string())
            })
            .and_then(|builder| {
                builder
                    .with_execution_providers([ort::ep::DirectML::default().build()])
                    .map_err(|e| e.to_string())
            })
            .and_then(|mut builder| {
                builder
                    .commit_from_file(model_path)
                    .map_err(|e| e.to_string())
            });
        if let Ok(session) = result {
            return Ok(session);
        }
    }

    Session::builder(&environment)
        .map_err(|e| NeuralHfError::ModelLoad(e.to_string()))?
        .with_intra_threads(threads.max(1))
        .map_err(|e| NeuralHfError::ModelLoad(e.to_string()))?
        .commit_from_file(model_path)
        .map_err(|e| NeuralHfError::ModelLoad(e.to_string()))
}

fn run_model(session: &mut Session, input: &[f32], output: &mut [f32]) -> Result<(), NeuralHfError> {
    let frames = input.len() / 2;
    if frames != MODEL_WINDOW_FRAMES || output.len() != input.len() {
        return Err(NeuralHfError::Inference(format!(
            "unexpected tensor length {} / {}",
            input.len(),
            output.len()
        )));
    }
    let tensor = Tensor::from_array(([2usize, MODEL_WINDOW_FRAMES], input.to_vec()))
        .map_err(|e| NeuralHfError::Inference(e.to_string()))?;
    let outputs = session
        .run(ort::inputs!["wave" => &tensor])
        .map_err(|e| NeuralHfError::Inference(e.to_string()))?;
    let (shape, data) = outputs
        .get("enhanced")
        .ok_or_else(|| NeuralHfError::Inference("missing enhanced output".to_string()))?
        .try_extract_tensor::<f32>()
        .map_err(|e| NeuralHfError::Inference(e.to_string()))?;
    if data.len() != output.len()
        || shape
            .iter()
            .try_fold(1usize, |acc, &d| acc.checked_mul(d as usize))
            != Some(output.len())
    {
        return Err(NeuralHfError::Inference(format!(
            "unexpected output shape {:?} ({} values)",
            shape,
            data.len()
        )));
    }
    output.copy_from_slice(data);
    Ok(())
}

/// Single window processor: talks to the ORT session and converts between
/// host frames and the 44.1 kHz model window.
struct WindowProcessor {
    geo: Geometry,
    session: Session,
    analysis: Vec<f32>,
    fft: Arc<dyn Fft<f32>>,
    /// Model input, channel-major: `[left[1024], right[1024]]`.
    model_in: Vec<f32>,
    model_out: Vec<f32>,
    host_out_l: Vec<f32>,
    host_out_r: Vec<f32>,
}

impl WindowProcessor {
    fn new(sample_rate: u32, model_path: &Path, threads: usize) -> Result<Self, NeuralHfError> {
        let geo = Geometry::new(sample_rate)?;
        let session = build_session(model_path, threads)?;
        let mut planner = FftPlanner::<f32>::new();
        let fft: Arc<dyn Fft<f32>> = planner.plan_fft_forward(MODEL_WINDOW_FRAMES);
        Ok(Self {
            analysis: analysis_window(geo.window),
            host_out_l: vec![0.0; geo.window],
            host_out_r: vec![0.0; geo.window],
            model_in: vec![0.0; 2 * MODEL_WINDOW_FRAMES],
            model_out: vec![0.0; 2 * MODEL_WINDOW_FRAMES],
            geo,
            session,
            fft,
        })
    }

    /// Prepare the windowed host region `[start, start + window)` as the
    /// 2-channel model input. The analysis window is applied in the host
    /// domain before resampling.
    fn prepare_input<L: Fn(i64) -> f32, R: Fn(i64) -> f32>(
        &mut self,
        start: i64,
        get_l: L,
        get_r: R,
    ) {
        let geo = self.geo;
        let g_start =
            ((start as f64) * (MODEL_SAMPLE_RATE as f64) / (geo.sample_rate as f64)).round() as i64;
        let window = geo.window as i64;
        let analysis = &self.analysis;
        let (left, right) = self.model_in.split_at_mut(MODEL_WINDOW_FRAMES);
        resample_to_model(
            &geo,
            |m| {
                let j = m - start;
                if j >= 0 && j < window {
                    analysis[j as usize] * get_l(m)
                } else {
                    0.0
                }
            },
            g_start,
            left,
        );
        resample_to_model(
            &geo,
            |m| {
                let j = m - start;
                if j >= 0 && j < window {
                    analysis[j as usize] * get_r(m)
                } else {
                    0.0
                }
            },
            g_start,
            right,
        );
        let _ = g_start;
    }

    /// Run the model for the prepared window and resample the result back to
    /// host rate into `host_out_l` / `host_out_r` (no synthesis window yet).
    fn infer(&mut self, start: i64, g_start: i64) -> Result<(), NeuralHfError> {
        let geo = self.geo;
        run_model(&mut self.session, &self.model_in, &mut self.model_out)?;
        let model_max = (MODEL_WINDOW_FRAMES - 1) as i64;
        let out = &self.model_out;
        resample_to_host(
            &geo,
            |m| out[m.clamp(0, model_max) as usize],
            start,
            g_start,
            &mut self.host_out_l,
        );
        resample_to_host(
            &geo,
            |m| out[MODEL_WINDOW_FRAMES + m.clamp(0, model_max) as usize],
            start,
            g_start,
            &mut self.host_out_r,
        );
        Ok(())
    }

    fn g_start_for(&self, start: i64) -> i64 {
        ((start as f64) * (MODEL_SAMPLE_RATE as f64) / (self.geo.sample_rate as f64)).round() as i64
    }

    fn process_window<L: Fn(i64) -> f32, R: Fn(i64) -> f32>(
        &mut self,
        start: i64,
        get_l: L,
        get_r: R,
    ) -> Result<(), NeuralHfError> {
        let g_start = self.g_start_for(start);
        self.prepare_input(start, get_l, get_r);
        self.infer(start, g_start)
    }

    /// True when the model predicts a meaningful high-frequency gain over the
    /// mid band (low-quality/band-limited source), false for healthy content,
    /// None when the window has no usable mid band (silence).
    fn probe_deficit(&self) -> Option<bool> {
        let (mid_in, hf_in) = self.band_energies(&self.model_in);
        if mid_in < 1e-9 {
            return None;
        }
        let (_mid_out, hf_out) = self.band_energies(&self.model_out);
        let eps = mid_in * 1e-12;
        let gain_db = 10.0 * ((hf_out + eps) / (hf_in + eps)).log10();
        if gain_db >= PROBE_DEFICIT_DB {
            Some(true)
        } else if gain_db <= PROBE_HEALTHY_DB {
            Some(false)
        } else {
            None
        }
    }

    fn band_energies(&self, data: &[f32]) -> (f64, f64) {
        let n = MODEL_WINDOW_FRAMES;
        let mut buf: Vec<Complex32> = (0..n)
            .map(|i| Complex32::new(0.5 * (data[i] + data[n + i]), 0.0))
            .collect();
        self.fft.process(&mut buf);
        let mut mid = 0.0f64;
        let mut hf = 0.0f64;
        let bin_hz = MODEL_SAMPLE_RATE as f64 / n as f64;
        for (k, bin) in buf.iter().enumerate().skip(1).take(n / 2) {
            let hz = k as f64 * bin_hz;
            let energy = bin.norm_sqr() as f64;
            if (PROBE_MID_LOW_HZ..=PROBE_MID_HIGH_HZ).contains(&hz) {
                mid += energy;
            }
            if (PROBE_HF_LOW_HZ..=PROBE_HF_HIGH_HZ).contains(&hz) {
                hf += energy;
            }
        }
        (mid, hf)
    }

    fn calibrate(&mut self) -> Result<(f64, f64), NeuralHfError> {
        let n = 2 * MODEL_WINDOW_FRAMES;
        let mut input = vec![0.0f32; n];
        for (i, value) in input.iter_mut().enumerate() {
            *value = 0.02 * ((i as f32) * 0.37).sin();
        }
        let mut output = vec![0.0f32; n];
        for _ in 0..CALIBRATION_WARMUP {
            run_model(&mut self.session, &input, &mut output)?;
        }
        let mut times = Vec::with_capacity(CALIBRATION_ITERATIONS);
        for _ in 0..CALIBRATION_ITERATIONS {
            let started = Instant::now();
            run_model(&mut self.session, &input, &mut output)?;
            times.push(started.elapsed().as_secs_f64());
        }
        times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let median = times[times.len() / 2];
        let p90_index = (((times.len() as f64) * 0.9).floor() as usize).min(times.len() - 1);
        Ok((median, times[p90_index]))
    }
}

/// Offline overlap-add neural restoration. Geometric latency is window - hop
/// (half a window); the whole buffer is available, so there is no extra delay.
pub struct NeuralHfRestore {
    processor: WindowProcessor,
}

impl NeuralHfRestore {
    pub fn new(sample_rate: u32, model_path: &Path, threads: usize) -> Result<Self, NeuralHfError> {
        Ok(Self {
            processor: WindowProcessor::new(sample_rate, model_path, threads)?,
        })
    }

    /// Process interleaved stereo host audio into `output` (same layout).
    pub fn process_offline(&mut self, interleaved: &[f32], output: &mut [f32]) -> Result<(), NeuralHfError> {
        let frames = interleaved.len() / 2;
        if output.len() != interleaved.len() {
            return Err(NeuralHfError::Inference(
                "output buffer must match input length".to_string(),
            ));
        }
        if frames == 0 {
            return Ok(());
        }
        let geo = self.processor.geo;
        let window = geo.window;
        let hop = geo.hop;
        let analysis = self.processor.analysis.clone();
        let mut acc_l = vec![0.0f32; frames + window];
        let mut acc_r = vec![0.0f32; frames + window];
        let mut weights = vec![0.0f32; frames + window];
        let last_window = frames.div_ceil(hop) as i64;
        for s in 0..=last_window {
            let start = (s - 1) * hop as i64;
            let get = |i: i64, channel: usize| -> f32 {
                if i >= 0 && (i as usize) < frames {
                    interleaved[i as usize * 2 + channel]
                } else {
                    0.0
                }
            };
            self.processor.process_window(start, |i| get(i, 0), |i| get(i, 1))?;
            for j in 0..window {
                let i = start + j as i64;
                if i >= 0 && (i as usize) < frames {
                    let w = analysis[j];
                    let index = i as usize;
                    acc_l[index] += w * self.processor.host_out_l[j];
                    acc_r[index] += w * self.processor.host_out_r[j];
                    weights[index] += w * w;
                }
            }
        }
        for i in 0..frames {
            let w = weights[i];
            if w > 1e-6 {
                output[i * 2] = acc_l[i] / w;
                output[i * 2 + 1] = acc_r[i] / w;
            } else {
                output[i * 2] = 0.0;
                output[i * 2 + 1] = 0.0;
            }
        }
        Ok(())
    }
}

/// Real-time constant-latency streamer with automatic source-quality detection.
///
/// Usage: `push` interleaved stereo input as it arrives, `pull_into` output at
/// the same cadence. The first `delay_frames` output frames are silence; every
/// later output frame corresponds to input frame `k - delay_frames`. Switching
/// between neural restoration and dry bypass keeps the same delay.
pub struct NeuralHfStream {
    sample_rate: u32,
    window_frames: usize,
    delay_frames: usize,
    emitted_frames: i64,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

struct Shared {
    state: Mutex<StreamState>,
    wake: Condvar,
}

struct StreamState {
    input: VecDeque<f32>,
    input_base: i64,
    pushed_frames: i64,
    ready: VecDeque<f32>,
    ready_base: i64,
    produced_frames: i64,
    stop: bool,
    error: Option<NeuralHfError>,
    neural_active: bool,
}

fn stream_timing(geo: &Geometry, p90_seconds: f64) -> Result<(usize, usize), NeuralHfError> {
    let hop_seconds = geo.hop as f64 / geo.sample_rate as f64;
    let window_seconds = geo.window as f64 / geo.sample_rate as f64;
    let halo_seconds = geo.halo as f64 / geo.sample_rate as f64;
    if p90_seconds > hop_seconds - REALTIME_SAFETY_SECONDS {
        return Err(NeuralHfError::TooSlow {
            median_ms: p90_seconds * 1000.0,
            p90_ms: p90_seconds * 1000.0,
            hop_ms: hop_seconds * 1000.0,
        });
    }
    let max_budget = MAX_STREAM_DELAY_SECONDS - window_seconds - halo_seconds;
    let budget_seconds = if max_budget <= MIN_BUDGET_SECONDS * 0.5 {
        return Err(NeuralHfError::TooSlow {
            median_ms: p90_seconds * 1000.0,
            p90_ms: p90_seconds * 1000.0,
            hop_ms: hop_seconds * 1000.0,
        });
    } else {
        (p90_seconds * BUDGET_OVERHEAD_FACTOR + BUDGET_EXTRA_SECONDS)
            .clamp(MIN_BUDGET_SECONDS, max_budget)
    };
    let budget_frames = (budget_seconds * geo.sample_rate as f64).ceil() as usize;
    let delay_frames = geo.window + geo.halo + budget_frames;
    Ok((budget_frames, delay_frames))
}

/// Overlap-add accumulator aligned to host frames.
struct OlaAcc {
    base: i64,
    l: Vec<f32>,
    r: Vec<f32>,
    w: Vec<f32>,
}

impl OlaAcc {
    fn new() -> Self {
        Self {
            base: 0,
            l: Vec::new(),
            r: Vec::new(),
            w: Vec::new(),
        }
    }

    fn reset(&mut self, base: i64) {
        self.base = base;
        self.l.clear();
        self.r.clear();
        self.w.clear();
    }

    fn accumulate(&mut self, start: i64, analysis: &[f32], hl: &[f32], hr: &[f32]) {
        let offset = (start - self.base).max(0) as usize;
        let needed = offset + analysis.len();
        if self.l.len() < needed {
            self.l.resize(needed, 0.0);
            self.r.resize(needed, 0.0);
            self.w.resize(needed, 0.0);
        }
        for (j, &a) in analysis.iter().enumerate() {
            self.l[offset + j] += a * hl[j];
            self.r[offset + j] += a * hr[j];
            self.w[offset + j] += a * a;
        }
    }

    fn value(&self, frame: i64) -> (f32, f32) {
        let idx = frame - self.base;
        if idx < 0 || idx as usize >= self.l.len() {
            return (0.0, 0.0);
        }
        let idx = idx as usize;
        let w = self.w[idx];
        if w > 1e-6 {
            (self.l[idx] / w, self.r[idx] / w)
        } else {
            (0.0, 0.0)
        }
    }

    fn trim_before(&mut self, frame: i64) {
        let cut = (frame - self.base).clamp(0, self.l.len() as i64) as usize;
        if cut == 0 {
            return;
        }
        self.l.drain(0..cut);
        self.r.drain(0..cut);
        self.w.drain(0..cut);
        self.base += cut as i64;
    }
}

fn set_neural_active(shared: &Shared, active: bool) {
    shared.state.lock().unwrap().neural_active = active;
}

fn publish_dry(shared: &Shared, local: &[f32], need_start: i64, from: i64, to: i64) {
    if from >= to {
        return;
    }
    let mut state = shared.state.lock().unwrap();
    for i in from..to {
        let idx = (i - need_start) as usize * 2;
        state.ready.push_back(local[idx]);
        state.ready.push_back(local[idx + 1]);
    }
    state.produced_frames = to;
    shared.wake.notify_all();
}

fn publish_ola(shared: &Shared, acc: &OlaAcc, from: i64, to: i64) {
    if from >= to {
        return;
    }
    let mut state = shared.state.lock().unwrap();
    for i in from..to {
        let (l, r) = acc.value(i);
        state.ready.push_back(l);
        state.ready.push_back(r);
    }
    state.produced_frames = to;
    shared.wake.notify_all();
}

fn prune_input(shared: &Shared, keep_from: i64) {
    let mut state = shared.state.lock().unwrap();
    let drop_frames = (keep_from - state.input_base).max(0) as usize;
    let available = state.input.len() / 2;
    let drop_frames = drop_frames.min(available);
    for _ in 0..drop_frames * 2 {
        state.input.pop_front();
    }
    state.input_base += drop_frames as i64;
}

fn fail_stream(shared: &Shared, error: NeuralHfError) {
    let mut state = shared.state.lock().unwrap();
    state.error = Some(error);
    state.stop = true;
    shared.wake.notify_all();
}

fn worker_loop(mut processor: WindowProcessor, shared: Arc<Shared>) {
    let geo = processor.geo;
    let window = geo.window;
    let hop = geo.hop;
    let analysis = processor.analysis.clone();
    let probe_every =
        ((PROBE_INTERVAL_SECONDS * geo.sample_rate as f64 / hop as f64).round() as i64).max(1);
    let mut s: i64 = 0;
    let mut produced: i64 = 0;
    let mut acc = OlaAcc::new();
    let mut neural = false;
    let mut deficit_streak = 0u32;
    let mut healthy_streak = 0u32;
    let mut next_probe: i64 = 1;

    loop {
        let start = (s - 1) * hop as i64;
        let need_start = start - geo.halo as i64;
        let need_end = start + window as i64 + geo.halo as i64;
        let local = {
            let mut state = shared.state.lock().unwrap();
            loop {
                if state.stop || state.error.is_some() {
                    return;
                }
                if state.pushed_frames >= need_end {
                    break;
                }
                state = shared.wake.wait(state).unwrap();
            }
            let base = state.input_base;
            let available = state.input.len() / 2;
            let mut local = Vec::with_capacity((need_end - need_start) as usize * 2);
            for i in need_start..need_end {
                let idx = i - base;
                if idx >= 0 && (idx as usize) < available {
                    let slot = idx as usize * 2;
                    local.push(state.input[slot]);
                    local.push(state.input[slot + 1]);
                } else {
                    local.push(0.0);
                    local.push(0.0);
                }
            }
            local
        };
        let get = |i: i64, channel: usize| -> f32 {
            let idx = ((i - need_start) as usize) * 2 + channel;
            local[idx]
        };
        let target = s * hop as i64;
        let probe_due = s >= 1 && s >= next_probe;
        if !neural && !probe_due {
            publish_dry(&shared, &local, need_start, produced, target);
            produced = target;
            prune_input(&shared, s * hop as i64 - geo.halo as i64);
            s += 1;
            continue;
        }
        let g_start = processor.g_start_for(start);
        processor.prepare_input(start, |i| get(i, 0), |i| get(i, 1));
        if let Err(error) = processor.infer(start, g_start) {
            fail_stream(&shared, error);
            return;
        }
        let mut activated_now = false;
        let mut bypassed_now = false;
        if probe_due {
            next_probe = s + probe_every;
            match processor.probe_deficit() {
                Some(true) => {
                    deficit_streak += 1;
                    healthy_streak = 0;
                }
                Some(false) => {
                    healthy_streak += 1;
                    deficit_streak = 0;
                }
                None => {}
            }
            if !neural && deficit_streak >= PROBE_DEFICIT_STREAK {
                neural = true;
                deficit_streak = 0;
                healthy_streak = 0;
                activated_now = true;
                acc.reset(start);
                publish_dry(&shared, &local, need_start, produced, target);
                produced = target;
                set_neural_active(&shared, true);
            } else if neural && healthy_streak >= PROBE_HEALTHY_STREAK {
                neural = false;
                deficit_streak = 0;
                healthy_streak = 0;
                bypassed_now = true;
                publish_dry(&shared, &local, need_start, produced, target);
                produced = target;
                acc.reset(start);
                set_neural_active(&shared, false);
            }
        }
        if neural {
            acc.accumulate(
                start,
                &analysis,
                &processor.host_out_l,
                &processor.host_out_r,
            );
            if !activated_now {
                publish_ola(&shared, &acc, produced, target);
                produced = target;
            }
            acc.trim_before(target);
        } else if !bypassed_now {
            publish_dry(&shared, &local, need_start, produced, target);
            produced = target;
        }
        prune_input(&shared, s * hop as i64 - geo.halo as i64);
        s += 1;
    }
}

impl NeuralHfStream {
    /// Build the model, calibrate inference timing, and start the worker.
    /// Fails with [`NeuralHfError::TooSlow`] when the model cannot sustain the
    /// real-time hop on the available provider; callers fall back to the
    /// harmonic exciter in that case.
    pub fn new(sample_rate: u32, model_path: &Path, threads: usize) -> Result<Self, NeuralHfError> {
        let mut processor = WindowProcessor::new(sample_rate, model_path, threads)?;
        let geo = processor.geo;
        let (_median, p90) = processor.calibrate()?;
        let (_budget_frames, delay_frames) = stream_timing(&geo, p90)?;
        if delay_frames as f64 / geo.sample_rate as f64 > 0.030 + 1e-9 {
            return Err(NeuralHfError::TooSlow {
                median_ms: p90 * 1000.0,
                p90_ms: p90 * 1000.0,
                hop_ms: (geo.hop as f64 / geo.sample_rate as f64) * 1000.0,
            });
        }
        let shared = Arc::new(Shared {
            state: Mutex::new(StreamState {
                input: VecDeque::new(),
                input_base: 0,
                pushed_frames: 0,
                ready: VecDeque::new(),
                ready_base: 0,
                produced_frames: 0,
                stop: false,
                error: None,
                neural_active: false,
            }),
            wake: Condvar::new(),
        });
        let worker_shared = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("hf-neural".to_string())
            .spawn(move || worker_loop(processor, worker_shared))
            .map_err(|e| NeuralHfError::Stream(format!("failed to spawn inference thread: {e}")))?;
        Ok(Self {
            sample_rate,
            window_frames: geo.window,
            delay_frames,
            emitted_frames: 0,
            shared,
            worker: Some(worker),
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn window_frames(&self) -> usize {
        self.window_frames
    }

    pub fn delay_frames(&self) -> usize {
        self.delay_frames
    }

    pub fn delay_seconds(&self) -> f64 {
        self.delay_frames as f64 / self.sample_rate as f64
    }

    /// True while the neural restoration path is currently enabled for the
    /// detected source quality.
    pub fn is_neural_active(&self) -> bool {
        self.shared.state.lock().unwrap().neural_active
    }

    pub fn has_failed(&self) -> bool {
        self.shared.state.lock().unwrap().error.is_some()
    }

    /// Number of output frames the worker has published so far.
    pub fn produced_frames(&self) -> i64 {
        self.shared.state.lock().unwrap().produced_frames
    }

    pub fn take_error(&self) -> Option<NeuralHfError> {
        self.shared.state.lock().unwrap().error.take()
    }

    /// Append interleaved stereo input. Returns frames accepted (0 when the
    /// worker has failed or stopped).
    pub fn push(&self, interleaved: &[f32]) -> usize {
        let frames = interleaved.len() / 2;
        if frames == 0 {
            return 0;
        }
        let mut state = self.shared.state.lock().unwrap();
        if state.stop || state.error.is_some() {
            return 0;
        }
        state.input.extend(interleaved.iter().take(frames * 2).copied());
        state.pushed_frames += frames as i64;
        self.shared.wake.notify_all();
        frames
    }

    /// Pull up to `interleaved.len() / 2` frames. Frames that are not yet
    /// available (or the initial delay) are left untouched; the caller fills
    /// silence for the remaining frames.
    pub fn pull_into(&mut self, interleaved: &mut [f32]) -> usize {
        let frames = interleaved.len() / 2;
        if frames == 0 {
            return 0;
        }
        let delay = self.delay_frames as i64;
        let mut state = self.shared.state.lock().unwrap();
        let mut filled = 0usize;
        while filled < frames {
            let k = self.emitted_frames + filled as i64;
            let i = k - delay;
            if i < 0 {
                interleaved[filled * 2] = 0.0;
                interleaved[filled * 2 + 1] = 0.0;
                filled += 1;
                continue;
            }
            while state.ready_base < i && !state.ready.is_empty() {
                state.ready.pop_front();
                state.ready.pop_front();
                state.ready_base += 1;
            }
            if state.ready_base == i && state.produced_frames > i && state.ready.len() >= 2 {
                interleaved[filled * 2] = state.ready.pop_front().unwrap_or(0.0);
                interleaved[filled * 2 + 1] = state.ready.pop_front().unwrap_or(0.0);
                state.ready_base += 1;
                filled += 1;
                continue;
            }
            break;
        }
        // Frames that are still unavailable are delivered as silence by the
        // caller. Advance the output timeline by the full request so a short
        // pull never shifts later frames.
        self.emitted_frames += frames as i64;
        filled
    }
}

impl Drop for NeuralHfStream {
    fn drop(&mut self) {
        {
            let mut state = self.shared.state.lock().unwrap();
            state.stop = true;
            self.shared.wake.notify_all();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../models/north-star-hf-44k.onnx")
    }

    /// Deterministic white noise in [-1, 1] (xorshift).
    fn noise(frames: usize, seed: u32) -> Vec<f32> {
        let mut state = seed;
        let mut out = vec![0.0f32; frames * 2];
        for sample in out.iter_mut() {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *sample = (state as f32 / u32::MAX as f32) * 2.0 - 1.0;
        }
        out
    }

    /// Simple FFT high-band energy of the monaural mean, 11-20 kHz.
    fn hf_energy(interleaved: &[f32], sample_rate: u32) -> f64 {
        let frames = interleaved.len() / 2;
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(frames);
        let mut buf: Vec<Complex32> = (0..frames)
            .map(|i| Complex32::new(0.5 * (interleaved[2 * i] + interleaved[2 * i + 1]), 0.0))
            .collect();
        fft.process(&mut buf);
        let mut energy = 0.0f64;
        let bin_hz = sample_rate as f64 / frames as f64;
        for (k, bin) in buf.iter().enumerate().skip(1).take(frames / 2) {
            let hz = k as f64 * bin_hz;
            if (11_000.0..=20_000.0).contains(&hz) {
                energy += bin.norm_sqr() as f64;
            }
        }
        energy
    }

    fn rms_diff(a: &[f32], b: &[f32]) -> f64 {
        let n = a.len().min(b.len());
        let mut sum = 0.0f64;
        for i in 0..n {
            let d = (a[i] - b[i]) as f64;
            sum += d * d;
        }
        (sum / n.max(1) as f64).sqrt()
    }

    /// Block until the worker has published enough output for `pulled + chunk`
    /// output frames (allowing for the fixed delay).
    fn wait_for_output(stream: &NeuralHfStream, pulled: usize, chunk: usize) {
        let needed = (pulled + chunk) as i64 - stream.delay_frames() as i64;
        if needed <= 0 {
            return;
        }
        let deadline = Instant::now() + std::time::Duration::from_secs(30);
        loop {
            if stream.has_failed() {
                return;
            }
            if stream.produced_frames() >= needed {
                return;
            }
            if Instant::now() >= deadline {
                return;
            }
            thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn timing_budget_stays_under_30ms_at_all_rates() {
        for rate in [32_000u32, 44_100, 48_000, 96_000, 192_000] {
            let geo = Geometry::new(rate).unwrap();
            let (_budget, delay) = stream_timing(&geo, 0.004).unwrap();
            let seconds = delay as f64 / rate as f64;
            assert!(seconds <= 0.030, "rate {rate}: delay {seconds}");
            assert!(delay >= geo.window, "rate {rate}: delay below window");
        }
        let geo = Geometry::new(48_000).unwrap();
        assert!(matches!(
            stream_timing(&geo, 0.02),
            Err(NeuralHfError::TooSlow { .. })
        ));
    }

    #[test]
    fn stream_delay_is_capped_for_slow_provider() {
        let geo = Geometry::new(48_000).unwrap();
        let (_budget, delay) = stream_timing(&geo, 0.006).unwrap();
        let seconds = delay as f64 / 48_000.0;
        assert!(seconds <= 0.030, "delay {seconds}");
        assert!(seconds >= 0.025, "delay {seconds} should use available budget");
    }

    #[test]
    fn offline_restores_high_band() {
        let path = model_path();
        assert!(path.is_file(), "model file missing: {}", path.display());
        let frames = 44_100 / 2;
        let mut input = noise(frames, 0x1234_5678);
        // Band-limit to 14 kHz with a 32-tap windowed-sinc FIR to emulate a
        // low-quality source.
        let mut filtered = vec![0.0f32; input.len()];
        let cutoff = 14_000.0 / 44_100.0;
        let half = 16i32;
        for ch in 0..2 {
            for n in 0..frames {
                let mut sum = 0.0f32;
                for k in -half..=half {
                    let index = n as i32 + k;
                    if index < 0 || index as usize >= frames {
                        continue;
                    }
                    let d = k as f32;
                    let x = std::f64::consts::PI * cutoff as f64 * d as f64;
                    let sinc = if d == 0.0 {
                        1.0
                    } else {
                        x.sin() / x
                    };
                    let d = d as f64;
                    let hann = 0.5 * (1.0 + (std::f64::consts::PI * d / half as f64).cos());
                    sum += input[index as usize * 2 + ch] * (2.0 * cutoff as f64 * sinc * hann) as f32;
                }
                filtered[n * 2 + ch] = sum;
            }
        }
        input = filtered;
        let mut restore = NeuralHfRestore::new(44_100, &path, 2).unwrap();
        let mut output = vec![0.0f32; input.len()];
        restore.process_offline(&input, &mut output).unwrap();
        let before = hf_energy(&input, 44_100);
        let after = hf_energy(&output, 44_100);
        assert!(
            after > before * 1.2,
            "offline HF restoration ineffective: before {before}, after {after}"
        );
    }

    #[test]
    fn streaming_latency_and_alignment() {
        let path = model_path();
        assert!(path.is_file(), "model file missing: {}", path.display());
        let rate = 48_000u32;
        let frames = rate as usize * 5 / 4;
        let input = noise(frames, 0x89ab_cdef);
        let stream = NeuralHfStream::new(rate, &path, 2);
        let mut stream = match stream {
            Ok(stream) => stream,
            Err(NeuralHfError::TooSlow { .. }) => {
                eprintln!("skipping alignment test: model too slow for real-time on this provider");
                return;
            }
            Err(error) => panic!("failed to open stream: {error}"),
        };
        let delay = stream.delay_frames();
        assert!(
            stream.delay_seconds() <= 0.030 + 1e-9,
            "delay {} s exceeds 30 ms",
            stream.delay_seconds()
        );
        let mut output = vec![0.0f32; input.len()];
        let mut pushed = 0usize;
        let mut pulled = 0usize;
        while pulled < frames {
            let chunk = 512.min(frames - pulled);
            if pushed < frames {
                let take = (frames - pushed).min(1024);
                assert!(stream.push(&input[pushed * 2..(pushed + take) * 2]) > 0);
                pushed += take;
            }
            wait_for_output(&stream, pulled, chunk);
            let got = stream.pull_into(&mut output[pulled * 2..(pulled + chunk) * 2]);
            if got < chunk {
                for slot in &mut output[(pulled + got) * 2..(pulled + chunk) * 2] {
                    *slot = 0.0;
                }
            }
            pulled += chunk;
        }
        let n = delay.min(frames);
        for slot in &output[..n * 2] {
            assert_eq!(*slot, 0.0, "initial delay frames must be silent");
        }
        let valid = frames.saturating_sub(delay + 2 * stream.window_frames() + 128);
        assert!(valid > rate as usize / 2, "valid compare region too small");
        let diff = rms_diff(&output[delay * 2..(delay + valid) * 2], &input[..valid * 2]);
        let reference = (input[..valid * 2]
            .iter()
            .map(|v| (*v as f64) * (*v as f64))
            .sum::<f64>()
            / (valid * 2) as f64)
            .sqrt();
        assert!(
            diff / reference < 0.15,
            "stream misaligned with fixed delay {}: rel diff {}",
            delay,
            diff / reference
        );
    }

    #[test]
    fn streaming_bypasses_healthy_source() {
        let path = model_path();
        let rate = 48_000u32;
        let frames = rate as usize / 2;
        let input = noise(frames, 0x0bad_f00d);
        let stream = NeuralHfStream::new(rate, &path, 2);
        let mut stream = match stream {
            Ok(stream) => stream,
            Err(NeuralHfError::TooSlow { .. }) => {
                eprintln!("skipping bypass test: model too slow for real-time");
                return;
            }
            Err(error) => panic!("failed to open stream: {error}"),
        };
        let delay = stream.delay_frames();
        let mut output = vec![0.0f32; input.len()];
        let mut pushed = 0usize;
        let mut pulled = 0usize;
        while pulled < frames {
            let chunk = 512.min(frames - pulled);
            if pushed < frames {
                let take = (frames - pushed).min(1024);
                stream.push(&input[pushed * 2..(pushed + take) * 2]);
                pushed += take;
            }
            wait_for_output(&stream, pulled, chunk);
            let got = stream.pull_into(&mut output[pulled * 2..(pulled + chunk) * 2]);
            if got < chunk {
                for slot in &mut output[(pulled + got) * 2..(pulled + chunk) * 2] {
                    *slot = 0.0;
                }
            }
            pulled += chunk;
        }
        assert!(
            !stream.is_neural_active(),
            "healthy full-band source should stay bypassed"
        );
        let valid = frames.saturating_sub(delay + 2 * stream.window_frames() + 128);
        if valid > 1000 {
            let diff = rms_diff(&output[delay * 2..(delay + valid) * 2], &input[..valid * 2]);
            let reference = (input[..valid * 2]
                .iter()
                .map(|v| (*v as f64) * (*v as f64))
                .sum::<f64>()
                / (valid * 2) as f64)
                .sqrt();
            assert!(
                diff / reference < 1e-3,
                "bypass output differs from input: rel diff {}",
                diff / reference
            );
        }
    }

    #[test]
    fn streaming_activates_for_lossy_source() {
        let path = model_path();
        let rate = 48_000u32;
        let frames = rate as usize * 3 / 4;
        let raw = noise(frames, 0x1357_9bdf);
        // Band-limit to 14 kHz.
        let cutoff = 14_000.0 / 44_100.0;
        let half = 16i32;
        let mut input = vec![0.0f32; raw.len()];
        for ch in 0..2 {
            for n in 0..frames {
                let mut sum = 0.0f32;
                for k in -half..=half {
                    let index = n as i32 + k;
                    if index < 0 || index as usize >= frames {
                        continue;
                    }
                    let d = k as f64;
                    let x = std::f64::consts::PI * cutoff as f64 * d;
                    let sinc = if d == 0.0 { 1.0 } else { x.sin() / x };
                    let hann = 0.5 * (1.0 + (std::f64::consts::PI * d / half as f64).cos());
                    sum += raw[index as usize * 2 + ch] * (2.0 * cutoff as f64 * sinc * hann) as f32;
                }
                input[n * 2 + ch] = sum;
            }
        }
        let stream = NeuralHfStream::new(rate, &path, 2);
        let mut stream = match stream {
            Ok(stream) => stream,
            Err(NeuralHfError::TooSlow { .. }) => {
                eprintln!("skipping activation test: model too slow for real-time");
                return;
            }
            Err(error) => panic!("failed to open stream: {error}"),
        };
        let delay = stream.delay_frames();
        let mut output = vec![0.0f32; input.len()];
        let mut pushed = 0usize;
        let mut pulled = 0usize;
        while pulled < frames {
            let chunk = 512.min(frames - pulled);
            if pushed < frames {
                let take = (frames - pushed).min(1024);
                stream.push(&input[pushed * 2..(pushed + take) * 2]);
                pushed += take;
            }
            wait_for_output(&stream, pulled, chunk);
            let got = stream.pull_into(&mut output[pulled * 2..(pulled + chunk) * 2]);
            if got < chunk {
                for slot in &mut output[(pulled + got) * 2..(pulled + chunk) * 2] {
                    *slot = 0.0;
                }
            }
            pulled += chunk;
        }
        assert!(
            stream.is_neural_active(),
            "band-limited source should enable neural restoration"
        );
        let valid = frames.saturating_sub(delay + 2 * stream.window_frames() + 128);
        assert!(valid > 4000);
        let before = hf_energy(&input[..valid * 2].to_vec(), rate);
        let after = hf_energy(&output[delay * 2..(delay + valid) * 2].to_vec(), rate);
        assert!(
            after > before * 1.2,
            "neural restoration did not raise HF energy: before {before}, after {after}"
        );
    }
}
