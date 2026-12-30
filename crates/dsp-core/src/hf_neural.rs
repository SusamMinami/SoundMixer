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
//!   conservatively fixed before loading. On confirmed deficit, a separate
//!   lifecycle thread loads and calibrates the execution provider; until it
//!   is ready the worker emits aligned dry audio (DirectML preferred).
//!
//! Every 62.5 ms the streamer examines the input spectrum for a persistent,
//! abrupt cutoff at or below 13 kHz. Two consecutive deficit probes enable the
//! neural path; four non-deficit/indeterminate probes bypass it. This is a
//! conservative restoration eligibility heuristic, not a codec identifier or
//! proof of audio quality. Independent stereo power avoids phase cancellation.
//! Bypassed probes do not invoke the neural model. Both paths retain the same
//! fixed delay so switching modes never changes latency. A never-triggered
//! stream owns no ONNX session; a warm session is retired after sustained
//! dry playback or inactivity.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use num_complex::Complex32;
use ort::session::Session;
use ort::value::TensorRef;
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
const MODEL_IDLE_RELEASE: Duration = Duration::from_secs(5);
const MODEL_RETRY_COOLDOWN: Duration = Duration::from_secs(5);
const MODEL_POLL_INTERVAL: Duration = Duration::from_millis(50);
const PROBE_EDGE_HZ: [f64; 4] = [8_000.0, 10_000.0, 12_000.0, 13_000.0];
const PROBE_BAND_HZ: f64 = 2_000.0;
const PROBE_MIN_PRE_MID_DB: f64 = -35.0;
const PROBE_MIN_EDGE_DROP_DB: f64 = 12.0;
const PROBE_MIN_CURVATURE_DB: f64 = 6.0;
const PROBE_MIN_TAIL_DROP_DB: f64 = 20.0;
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

/// Input-only, fixed-rate spectral cutoff eligibility. Power is averaged per
/// FFT bin; compare adjacent equal-width bands and require evidence of an
/// abrupt edge, not merely natural treble rolloff or quiet/sparse audio.
fn spectral_cutoff_deficit(power: &[f64]) -> Option<bool> {
    if power.len() != MODEL_WINDOW_FRAMES / 2 + 1
        || power.iter().any(|v| !v.is_finite() || *v < 0.0)
    {
        return None;
    }
    let bin_hz = MODEL_SAMPLE_RATE as f64 / MODEL_WINDOW_FRAMES as f64;
    let mean = |lo: f64, hi: f64| {
        let mut sum = 0.0;
        let mut count = 0;
        for (i, &value) in power.iter().enumerate() {
            let hz = i as f64 * bin_hz;
            if hz >= lo && hz < hi {
                sum += value;
                count += 1;
            }
        }
        sum / (count.max(1) as f64)
    };
    let mid = mean(2_000.0, 8_000.0);
    if mid < 1e-9 {
        return None;
    }
    let floor = (mid * 1e-12).max(1e-12);
    let db = |x: f64, y: f64| 10.0 * (x.max(floor) / y.max(floor)).log10();
    for edge in PROBE_EDGE_HZ {
        let prev = mean(edge - 2.0 * PROBE_BAND_HZ, edge - PROBE_BAND_HZ);
        let pre = mean(edge - PROBE_BAND_HZ, edge);
        let post = mean(edge, edge + PROBE_BAND_HZ);
        let tail = mean(edge + PROBE_BAND_HZ, edge + 2.0 * PROBE_BAND_HZ);
        let drop = db(pre, post);
        if db(pre, mid) >= PROBE_MIN_PRE_MID_DB
            && drop >= PROBE_MIN_EDGE_DROP_DB
            && drop - db(prev, pre) >= PROBE_MIN_CURVATURE_DB
            && db(pre, tail) >= PROBE_MIN_TAIL_DROP_DB
        {
            return Some(true);
        }
    }
    Some(false)
}

/// Independent stereo channel power avoids anti-phase cancellation.
#[cfg(test)]
fn input_cutoff_deficit(input: &[f32], fft: &dyn Fft<f32>) -> Option<bool> {
    let n = MODEL_WINDOW_FRAMES;
    let mut power = vec![0.0; n / 2 + 1];
    let mut buf = vec![Complex32::default(); n];
    let mut scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
    input_cutoff_deficit_with_scratch(input, fft, &mut power, &mut buf, &mut scratch)
}

fn input_cutoff_deficit_with_scratch(
    input: &[f32], fft: &dyn Fft<f32>, power: &mut [f64],
    buf: &mut [Complex32], scratch: &mut [Complex32],
) -> Option<bool> {
    let n = MODEL_WINDOW_FRAMES;
    if input.len() != n * 2 || input.iter().any(|x| !x.is_finite()) {
        return None;
    }
    power.fill(0.0);
    for channel in 0..2 {
        for (slot, &sample) in buf
            .iter_mut()
            .zip(&input[channel * n..(channel + 1) * n])
        {
            *slot = Complex32::new(sample, 0.0);
        }
        fft.process_with_scratch(buf, scratch);
        for (sum, bin) in power.iter_mut().zip(buf.iter()) {
            *sum += 0.5 * (bin.norm_sqr() as f64);
        }
    }
    spectral_cutoff_deficit(power)
}

fn advance_probe_streaks(
    deficit: Option<bool>,
    deficit_streak: &mut u32,
    healthy_streak: &mut u32,
) {
    if deficit == Some(true) {
        *deficit_streak = deficit_streak.saturating_add(1).min(PROBE_DEFICIT_STREAK);
        *healthy_streak = 0;
    } else {
        // Unknown/quiet frames break the deficit streak. A bounded
        // four-probe release avoids leaving the model on during silence.
        *healthy_streak = healthy_streak.saturating_add(1).min(PROBE_HEALTHY_STREAK);
        *deficit_streak = 0;
    }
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

#[cfg(test)]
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

#[cfg(test)]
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

// The windowed-sinc kernel is periodic at a rational sample-rate ratio.
// Compute each phase once for ordinary audio rates; exotic rates use bounded
// stack scratch rather than an unbounded table. Positions are integer/rational,
// not absolute f32 sample indices (which lose fractional phase over time).
const MAX_CACHED_PHASES: i64 = 1024; // includes the 640 phases at 192 kHz
const MAX_KERNEL_RADIUS: usize = 53; // ceil(12 * 192000 / 44100)
const MAX_KERNEL_TAPS: usize = 2 * MAX_KERNEL_RADIUS + 1;

struct StereoResampler {
    source_step: i64,
    phase_count: i64,
    cutoff: f32,
    radius: i64,
    table: Vec<f32>, // each row: taps in original order, then normalization
}

impl StereoResampler {
    fn new(source_rate: u32, destination_rate: u32, cutoff: f32) -> Self {
        let (mut a, mut b) = (source_rate as i64, destination_rate as i64);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let source_step = source_rate as i64 / a;
        let phase_count = destination_rate as i64 / a;
        let radius = (KERNEL_HALF_WIDTH / cutoff as f64).ceil() as i64;
        debug_assert!(radius as usize <= MAX_KERNEL_RADIUS);
        let mut this = Self { source_step, phase_count, cutoff, radius, table: Vec::new() };
        if phase_count <= MAX_CACHED_PHASES && source_step != phase_count {
            let stride = this.stride();
            this.table.reserve_exact(phase_count as usize * stride);
            let mut row = [0.0f32; MAX_KERNEL_TAPS + 1];
            for phase in 0..phase_count {
                this.build_row(phase, &mut row[..stride]);
                this.table.extend_from_slice(&row[..stride]);
            }
        }
        this
    }

    fn stride(&self) -> usize {
        (2 * self.radius + 2) as usize
    }

    fn build_row(&self, phase: i64, row: &mut [f32]) {
        let frac = phase as f64 / self.phase_count as f64;
        let centered = if phase * 2 >= self.phase_count { frac - 1.0 } else { frac };
        let mut norm = 0.0f32;
        for n in -self.radius..=self.radius {
            let distance = (n as f64 - centered) as f32;
            let normalized = distance * self.cutoff;
            let w = if normalized.abs() > KERNEL_HALF_WIDTH as f32 {
                0.0
            } else {
                let x = std::f64::consts::PI * normalized as f64;
                let sinc = if normalized.abs() < 1e-6 { 1.0 } else { x.sin() / x };
                let hann = 0.5 + 0.5 * (x / KERNEL_HALF_WIDTH).cos();
                (sinc * hann * self.cutoff as f64) as f32
            };
            row[(n + self.radius) as usize] = w;
            norm += w;
        }
        row[row.len() - 1] = norm;
    }

    fn sample(&self, index: i64, get: &impl Fn(i64) -> (f32, f32)) -> (f32, f32) {
        if self.source_step == self.phase_count {
            return get(index);
        }
        let product = index * self.source_step;
        let phase = product.rem_euclid(self.phase_count);
        let center = product.div_euclid(self.phase_count)
            + i64::from(phase * 2 >= self.phase_count);
        let stride = self.stride();
        let mut scratch = [0.0f32; MAX_KERNEL_TAPS + 1];
        let row = if self.table.is_empty() {
            self.build_row(phase, &mut scratch[..stride]);
            &scratch[..stride]
        } else {
            let start = phase as usize * stride;
            &self.table[start..start + stride]
        };
        let mut l = 0.0f32;
        let mut r = 0.0f32;
        let first = center - self.radius;
        for (offset, &weight) in row[..stride - 1].iter().enumerate() {
            if weight == 0.0 {
                continue;
            }
            let (sl, sr) = get(first + offset as i64);
            l += sl * weight;
            r += sr * weight;
        }
        let norm = row[stride - 1];
        if norm.abs() > 1e-9 { (l / norm, r / norm) } else { (0.0, 0.0) }
    }

    fn process(
        &self,
        start: i64,
        get: impl Fn(i64) -> (f32, f32),
        left: &mut [f32],
        right: &mut [f32],
    ) {
        debug_assert_eq!(left.len(), right.len());
        for (j, (l, r)) in left.iter_mut().zip(right).enumerate() {
            (*l, *r) = self.sample(start + j as i64, &get);
        }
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
                builder.with_intra_op_spinning(false).map_err(|e| e.to_string())
            })
            .and_then(|builder| {
                builder.with_inter_op_spinning(false).map_err(|e| e.to_string())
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
        .with_intra_op_spinning(false)
        .map_err(|e| NeuralHfError::ModelLoad(e.to_string()))?
        .with_inter_op_spinning(false)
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
    let tensor = TensorRef::from_array_view(([2usize, MODEL_WINDOW_FRAMES], input))
        .map_err(|e| NeuralHfError::Inference(e.to_string()))?;
    let outputs = session
        .run(ort::inputs!["wave" => tensor])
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
    session: Option<Session>,
    analysis: Vec<f32>,
    fft: Arc<dyn Fft<f32>>,
    probe_power: Vec<f64>,
    probe_buf: Vec<Complex32>,
    probe_scratch: Vec<Complex32>,
    to_model: StereoResampler,
    to_host: StereoResampler,
    /// Model input, channel-major: `[left[1024], right[1024]]`.
    model_in: Vec<f32>,
    model_out: Vec<f32>,
    host_out_l: Vec<f32>,
    host_out_r: Vec<f32>,
}

impl WindowProcessor {
    fn new(sample_rate: u32, model_path: &Path, threads: usize) -> Result<Self, NeuralHfError> {
        let mut processor = Self::new_cpu(sample_rate)?;
        processor.session = Some(build_session(model_path, threads)?);
        Ok(processor)
    }

    /// Input detector/resampler only. No ONNX environment or provider access.
    fn new_cpu(sample_rate: u32) -> Result<Self, NeuralHfError> {
        let geo = Geometry::new(sample_rate)?;
        let mut planner = FftPlanner::<f32>::new();
        let fft: Arc<dyn Fft<f32>> = planner.plan_fft_forward(MODEL_WINDOW_FRAMES);
        Ok(Self {
            analysis: analysis_window(geo.window),
            to_model: StereoResampler::new(sample_rate, MODEL_SAMPLE_RATE, rate_cutoff(sample_rate)),
            to_host: StereoResampler::new(MODEL_SAMPLE_RATE, sample_rate, rate_cutoff(sample_rate)),
            host_out_l: vec![0.0; geo.window],
            host_out_r: vec![0.0; geo.window],
            model_in: vec![0.0; 2 * MODEL_WINDOW_FRAMES],
            model_out: vec![0.0; 2 * MODEL_WINDOW_FRAMES],
            geo,
            session: None,
            probe_power: vec![0.0; MODEL_WINDOW_FRAMES / 2 + 1],
            probe_buf: vec![Complex32::default(); MODEL_WINDOW_FRAMES],
            probe_scratch: vec![Complex32::default(); fft.get_inplace_scratch_len()],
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
        self.to_model.process(
            g_start,
            |m| {
                let j = m - start;
                if j >= 0 && j < window {
                    let a = analysis[j as usize];
                    (a * get_l(m), a * get_r(m))
                } else {
                    (0.0, 0.0)
                }
            },
            left,
            right,
        );
    }

    /// Run the model for the prepared window and resample the result back to
    /// host rate into `host_out_l` / `host_out_r` (no synthesis window yet).
    fn infer(&mut self, start: i64, g_start: i64) -> Result<(), NeuralHfError> {
        let session = self.session.as_mut()
            .ok_or_else(|| NeuralHfError::Inference("model is not resident".into()))?;
        run_model(session, &self.model_in, &mut self.model_out)?;
        let model_max = (MODEL_WINDOW_FRAMES - 1) as i64;
        let out = &self.model_out;
        self.to_host.process(
            start,
            |m| {
                let i = (m - g_start).clamp(0, model_max) as usize;
                (out[i], out[MODEL_WINDOW_FRAMES + i])
            },
            &mut self.host_out_l,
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

    /// Inspect input only, including independent stereo channel power.
    fn probe_deficit(&mut self) -> Option<bool> {
        input_cutoff_deficit_with_scratch(&self.model_in, self.fft.as_ref(),
            &mut self.probe_power, &mut self.probe_buf, &mut self.probe_scratch)
    }

    fn calibrate(&mut self) -> Result<(f64, f64), NeuralHfError> {
        // Budget the actual host-rate hot path, not just ONNX inference.
        let n = self.geo.window * 4;
        let input: Vec<f32> = (0..n * 2).map(|i| 0.02 * (i as f32 * 0.37).sin()).collect();
        let get = |i: i64, channel: usize| input[i.rem_euclid(n as i64) as usize * 2 + channel];
        let probe_every = ((PROBE_INTERVAL_SECONDS * self.geo.sample_rate as f64
            / self.geo.hop as f64).round() as usize).max(1);
        let mut times = Vec::with_capacity(CALIBRATION_ITERATIONS);
        for step in 0..CALIBRATION_WARMUP + CALIBRATION_ITERATIONS {
            let start = step as i64 * self.geo.hop as i64;
            let g_start = self.g_start_for(start);
            let started = Instant::now();
            self.prepare_input(start, |i| get(i, 0), |i| get(i, 1));
            if step % probe_every == 0 {
                std::hint::black_box(self.probe_deficit());
            }
            self.infer(start, g_start)?;
            if step >= CALIBRATION_WARMUP {
                times.push(started.elapsed().as_secs_f64());
            }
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
    // Independent dry queue: a late worker must never fall back to the
    // current (undelayed) callback input. Retire samples as output advances.
    dry: VecDeque<f32>,
    dry_base: i64,
    last_push: Instant,
    ready_base: i64,
    produced_frames: i64,
    stop: bool,
    // One-way external scene policy for a live latency epoch. A normal
    // stream rebuild is required to re-enable repair after this is false.
    repair_allowed: bool,
    error: Option<NeuralHfError>,
    neural_active: bool,
    model_loading: bool,
    model_resident: bool,
    model_load_attempts: u64,
    model_releases: u64,
    model_error: Option<NeuralHfError>,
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

/// Reserve the upper end of the existing delay budget before model loading.
fn fixed_stream_timing(geo: &Geometry) -> Result<(usize, usize), NeuralHfError> {
    let hop_seconds = geo.hop as f64 / geo.sample_rate as f64;
    stream_timing(geo, (hop_seconds - REALTIME_SAFETY_SECONDS).max(0.0) * 0.9)
}

/// All potentially slow provider creation, warm-up and retirement happen on
/// a dedicated lifecycle thread, never the audio callback/window worker.
enum ModelCommand {
    Load,
    Release(Session),
}

type ModelFactory = Arc<dyn Fn() -> Result<Session, NeuralHfError> + Send + Sync>;

fn load_calibrated_model(
    geo: Geometry, model_path: &Path, threads: usize, budget_frames: usize,
) -> Result<Session, NeuralHfError> {
    let mut p = WindowProcessor::new(geo.sample_rate, model_path, threads)?;
    let (median, p90) = p.calibrate()?;
    stream_timing(&geo, p90)?;
    let budget = budget_frames as f64 / geo.sample_rate as f64;
    if p90 > budget {
        return Err(NeuralHfError::TooSlow {
            median_ms: median * 1000.0,
            p90_ms: p90 * 1000.0,
            hop_ms: geo.hop as f64 / geo.sample_rate as f64 * 1000.0,
        });
    }
    Ok(p.session.take().expect("eager session"))
}

struct ModelService {
    commands: Sender<ModelCommand>,
    results: Receiver<Result<Session, NeuralHfError>>,
}

impl ModelService {
    fn start(
        factory: ModelFactory, shared: Arc<Shared>,
    ) -> Result<Self, NeuralHfError> {
        let (commands, rx) = mpsc::channel();
        let (tx, results) = mpsc::channel();
        thread::Builder::new().name("hf-model-lifecycle".into()).spawn(move || {
            while let Ok(command) = rx.recv() {
                match command {
                    ModelCommand::Load => {
                        // If the stream closed before this queued request began,
                        // do not initialize an execution provider unnecessarily.
                        {
                            let state = shared.state.lock().unwrap();
                            if state.stop || !state.repair_allowed {
                                break;
                            }
                        }
                        let result = factory();
                        if tx.send(result).is_err() {
                            break; // Session, if any, is dropped here.
                        }
                        shared.wake.notify_all();
                    }
                    ModelCommand::Release(session) => {
                        drop(session);
                        shared.state.lock().unwrap().model_releases += 1;
                        shared.wake.notify_all();
                    }
                }
            }
        }).map_err(|e| NeuralHfError::Stream(format!("failed to spawn model lifecycle thread: {e}")))?;
        Ok(Self { commands, results })
    }

    fn request(&self) -> Result<(), NeuralHfError> {
        self.commands.send(ModelCommand::Load)
            .map_err(|_| NeuralHfError::Stream("model lifecycle thread closed".into()))
    }

    fn retire(&self, session: Session) {
        // If the lifecycle thread panicked, the rejected command drops the
        // session here on the window worker, still never the caller thread.
        let _ = self.commands.send(ModelCommand::Release(session));
    }
}

fn set_model_lifecycle(shared: &Shared, loading: bool, resident: bool) {
    let mut state = shared.state.lock().unwrap();
    state.model_loading = loading;
    state.model_resident = resident;
}

fn set_model_error(shared: &Shared, error: NeuralHfError) {
    shared.state.lock().unwrap().model_error = Some(error);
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
    let mut state = shared.state.lock().unwrap();
    state.neural_active = active && state.repair_allowed;
}

fn publish_dry(shared: &Shared, local: &[f32], need_start: i64, from: i64, to: i64) {
    if from >= to {
        return;
    }
    let mut state = shared.state.lock().unwrap();
    if !state.repair_allowed { return; }
    for i in from..to {
        let idx = (i - need_start) as usize * 2;
        state.ready.push_back(local[idx]);
        state.ready.push_back(local[idx + 1]);
    }
    state.produced_frames = to;
    shared.wake.notify_all();
}

fn publish_ola(
    shared: &Shared, acc: &OlaAcc, local: &[f32], need_start: i64,
    from: i64, to: i64, fade_in: bool, fade_out: bool,
) {
    if from >= to {
        return;
    }
    let mut state = shared.state.lock().unwrap();
    if !state.repair_allowed { return; }
    for i in from..to {
        let (mut l, mut r) = acc.value(i);
        if fade_in || fade_out {
            let fraction = (i - from + 1) as f32 / (to - from) as f32;
            let wet = if fade_out { 1.0 - fraction } else { fraction };
            let idx = (i - need_start) as usize * 2;
            l = wet * l + (1.0 - wet) * local[idx];
            r = wet * r + (1.0 - wet) * local[idx + 1];
        }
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

fn worker_loop(
    mut processor: WindowProcessor, shared: Arc<Shared>, factory: ModelFactory,
) {
    let geo = processor.geo;
    let window = geo.window;
    let hop = geo.hop;
    let analysis = processor.analysis.clone();
    let probe_every =
        ((PROBE_INTERVAL_SECONDS * geo.sample_rate as f64 / hop as f64).round() as i64).max(1);
    let release_frames = geo.sample_rate as i64 * MODEL_IDLE_RELEASE.as_secs() as i64;
    let mut s: i64 = 0;
    let mut produced: i64 = 0;
    let mut acc = OlaAcc::new();
    let mut neural = false;
    let mut primed = false;
    let mut wet_started = false;
    let mut deficit_streak = 0u32;
    let mut healthy_streak = 0u32;
    let mut next_probe: i64 = 1;
    let mut local = Vec::with_capacity((window + 2 * geo.halo) * 2);
    let mut service: Option<ModelService> = None;
    let mut loading = false;
    let mut pending_valid = false;
    let mut blocked = false;
    let mut retry_after = Instant::now();
    let mut dry_since = 0i64;

    'stream: loop {
        let start = (s - 1) * hop as i64;
        let need_start = start - geo.halo as i64;
        let need_end = start + window as i64 + geo.halo as i64;
        let mut idle = false;
        {
            let mut state = shared.state.lock().unwrap();
            loop {
                if state.stop || !state.repair_allowed || state.error.is_some() {
                    break 'stream;
                }
                if state.pushed_frames >= need_end {
                    break;
                }
                // A stopped input clock must not retain a warmed GPU session
                // indefinitely. Also poll an outstanding load while no new
                // samples are arriving (the loader does not hold this lock).
                if loading || processor.session.is_some() {
                    if state.last_push.elapsed() >= MODEL_IDLE_RELEASE {
                        idle = true;
                        break;
                    }
                    let (next, _) = shared.wake.wait_timeout(state, MODEL_POLL_INTERVAL).unwrap();
                    state = next;
                } else {
                    state = shared.wake.wait(state).unwrap();
                }
            }
            if !idle {
                let base = state.input_base;
                let available = state.input.len() / 2;
                local.clear();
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
            }
        }

        if idle {
            neural = false;
            primed = false;
            wet_started = false;
            deficit_streak = 0;
            healthy_streak = PROBE_HEALTHY_STREAK;
            blocked = false;
            pending_valid = false;
            dry_since = produced;
            acc.reset(start);
            set_neural_active(&shared, false);
            if let Some(session) = processor.session.take() {
                if let Some(service) = &service {
                    service.retire(session);
                }
            }
        }

        // Check completed loads only after taking any real input snapshot or
        // an explicit idle timeout. A stale result is discarded below after
        // the current probe, so it cannot enable the wrong source.
        let result = if loading {
            match service.as_ref().expect("loading implies a service").results.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err(NeuralHfError::Stream(
                    "model lifecycle thread disconnected".into(),
                ))),
            }
        } else {
            None
        };
        if idle {
            if let Some(result) = result {
                loading = false;
                match result {
                    Ok(session) => service.as_ref().unwrap().retire(session),
                    Err(error) => {
                        set_model_error(&shared, error);
                        blocked = true;
                        retry_after = Instant::now() + MODEL_RETRY_COOLDOWN;
                    }
                }
            }
            set_model_lifecycle(&shared, loading, false);
            // Do not spin when a cold load is still outstanding and input
            // remains stopped. There is no audio to delay.
            let state = shared.state.lock().unwrap();
            if !state.stop && state.pushed_frames < need_end && loading {
                let _ = shared.wake.wait_timeout(state, MODEL_POLL_INTERVAL).unwrap();
            }
            continue;
        }

        let get = |i: i64, channel: usize| -> f32 {
            let idx = ((i - need_start) as usize) * 2 + channel;
            local[idx]
        };
        let target = s * hop as i64;
        let probe_due = s >= 1 && s >= next_probe;
        // A result arriving between scheduled probes must still be validated
        // against the current signal. Do not accelerate the streak clock.
        let validate_result = matches!(&result, Some(Ok(_))) && !probe_due;
        let g_start = processor.g_start_for(start);
        let mut prepared = false;
        let mut deactivate = false;
        if probe_due {
            processor.prepare_input(start, |i| get(i, 0), |i| get(i, 1));
            prepared = true;
            next_probe = s + probe_every;
            let deficit = processor.probe_deficit();
            if deficit == Some(true) {
                dry_since = target;
            }
            advance_probe_streaks(deficit, &mut deficit_streak, &mut healthy_streak);
            if healthy_streak >= PROBE_HEALTHY_STREAK {
                pending_valid = false;
                blocked = false;
                if neural {
                    deactivate = true;
                    dry_since = target;
                }
            }
        }

        let result_has_deficit = if validate_result {
            processor.prepare_input(start, |i| get(i, 0), |i| get(i, 1));
            prepared = true;
            processor.probe_deficit() == Some(true)
        } else {
            deficit_streak >= PROBE_DEFICIT_STREAK
        };
        if let Some(result) = result {
            loading = false;
            match result {
                Ok(session) if pending_valid && deficit_streak >= PROBE_DEFICIT_STREAK
                    && result_has_deficit => {
                    processor.session = Some(session);
                }
                Ok(session) => {
                    service.as_ref().unwrap().retire(session);
                    if !result_has_deficit {
                        deficit_streak = 0;
                    }
                }
                Err(error) => {
                    set_model_error(&shared, error);
                    // Retry only on a new deficit episode after cooldown.
                    blocked = true;
                    retry_after = Instant::now() + MODEL_RETRY_COOLDOWN;
                }
            }
            pending_valid = false;
            set_model_lifecycle(&shared, false, processor.session.is_some());
        }

        if !neural && processor.session.is_none() && !loading && !blocked
            && deficit_streak >= PROBE_DEFICIT_STREAK && Instant::now() >= retry_after
        {
            // A callback can prohibit HF while this window is being
            // analyzed. Do not launch a fresh model in a prohibited scene.
            if !shared.state.lock().unwrap().repair_allowed {
                break 'stream;
            }
            let result = (|| {
                if service.is_none() {
                    service = Some(ModelService::start(
                        Arc::clone(&factory), Arc::clone(&shared),
                    )?);
                }
                service.as_ref().unwrap().request()
            })();
            match result {
                Ok(()) => {
                    loading = true;
                    pending_valid = true;
                    let mut state = shared.state.lock().unwrap();
                    state.model_loading = true;
                    state.model_load_attempts += 1;
                    state.model_error = None;
                }
                Err(error) => {
                    blocked = true;
                    retry_after = Instant::now() + MODEL_RETRY_COOLDOWN;
                    // A disconnected service can be recreated, but not in
                    // this same deficit episode.
                    service = None;
                    set_model_error(&shared, error);
                }
            }
        }

        if !shared.state.lock().unwrap().repair_allowed {
            break 'stream;
        }
        if !neural && processor.session.is_some() && deficit_streak >= PROBE_DEFICIT_STREAK {
            neural = true;
            primed = false;
            wet_started = false;
            acc.reset(start);
        }

        if neural {
            if !prepared {
                processor.prepare_input(start, |i| get(i, 0), |i| get(i, 1));
            }
            match processor.infer(start, g_start) {
                Ok(()) => {
                    acc.accumulate(start, &analysis, &processor.host_out_l, &processor.host_out_r);
                    if primed {
                        publish_ola(&shared, &acc, &local, need_start, produced, target,
                            !wet_started, deactivate);
                        wet_started = true;
                        set_neural_active(&shared, !deactivate);
                    } else {
                        // First window primes OLA; no incomplete wet frame
                        // is published or reported active.
                        publish_dry(&shared, &local, need_start, produced, target);
                        primed = true;
                    }
                    if deactivate {
                        neural = false;
                        primed = false;
                        wet_started = false;
                        set_neural_active(&shared, false);
                        acc.reset(start);
                    }
                    acc.trim_before(target);
                }
                Err(error) => {
                    // Async model errors are not fatal stream errors: the
                    // caller must keep the fixed delay and dry fallback.
                    set_model_error(&shared, error);
                    blocked = true;
                    retry_after = Instant::now() + MODEL_RETRY_COOLDOWN;
                    neural = false;
                    primed = false;
                    wet_started = false;
                    set_neural_active(&shared, false);
                    if let Some(session) = processor.session.take() {
                        service.as_ref().unwrap().retire(session);
                    }
                    set_model_lifecycle(&shared, false, false);
                    acc.reset(start);
                    publish_dry(&shared, &local, need_start, produced, target);
                }
            }
        } else {
            publish_dry(&shared, &local, need_start, produced, target);
            if healthy_streak >= PROBE_HEALTHY_STREAK && target - dry_since >= release_frames {
                if let Some(session) = processor.session.take() {
                    service.as_ref().unwrap().retire(session);
                    set_model_lifecycle(&shared, false, false);
                }
            }
        }
        produced = target;
        prune_input(&shared, s * hop as i64 - geo.halo as i64);
        s += 1;
    }
    if let Some(session) = processor.session.take() {
        if let Some(service) = &service {
            service.retire(session);
        }
    }
    set_model_lifecycle(&shared, false, false);
    set_neural_active(&shared, false);
    // Closing the service channel lets an outstanding load finish and drop
    // its session on the lifecycle thread; we never join it here.
}

impl NeuralHfStream {
    /// Start a CPU-only stream. The fixed delay is reserved up front.
    /// A missing model path still lets callers use their existing fallback;
    /// provider/model failures discovered after start stay aligned dry.
    pub fn new(sample_rate: u32, model_path: &Path, threads: usize) -> Result<Self, NeuralHfError> {
        if !model_path.is_file() {
            return Err(NeuralHfError::InvalidModelPath(model_path.display().to_string()));
        }
        let processor = WindowProcessor::new_cpu(sample_rate)?;
        let geo = processor.geo;
        let (budget_frames, delay_frames) = fixed_stream_timing(&geo)?;
        let model_path = model_path.to_path_buf();
        let factory: ModelFactory = Arc::new(move || load_calibrated_model(
            geo, &model_path, threads, budget_frames,
        ));
        Self::start(processor, delay_frames, factory)
    }

    fn start(
        processor: WindowProcessor, delay_frames: usize, factory: ModelFactory,
    ) -> Result<Self, NeuralHfError> {
        let geo = processor.geo;
        let sample_rate = geo.sample_rate;
        let shared = Arc::new(Shared {
            state: Mutex::new(StreamState {
                input: VecDeque::new(),
                input_base: 0,
                pushed_frames: 0,
                ready: VecDeque::new(),
                dry: VecDeque::new(),
                dry_base: 0,
                last_push: Instant::now(),
                ready_base: 0,
                produced_frames: 0,
                stop: false,
                repair_allowed: true,
                error: None,
                neural_active: false,
                model_loading: false,
                model_resident: false,
                model_load_attempts: 0,
                model_releases: 0,
                model_error: None,
            }),
            wake: Condvar::new(),
        });
        let worker_shared = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("hf-neural".to_string())
            .spawn(move || worker_loop(processor, worker_shared, factory))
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

    /// Stop restoration for this live latency epoch. This is intentionally
    /// one-way: do not rebuild or recalibrate an ONNX session from an audio
    /// callback after the host has cached the stream's latency. The existing
    /// dry queue keeps exactly the same alignment. The window worker exits
    /// and retires its session asynchronously; already-started provider
    /// loading may finish and is discarded without publishing wet output.
    pub fn disable_repair(&self) {
        let mut state = self.shared.state.lock().unwrap();
        if state.repair_allowed {
            state.repair_allowed = false;
            state.neural_active = false;
            // The independent dry queue contains all accepted samples;
            // discard any queued wet output and unused worker input.
            state.ready.clear();
            state.ready_base = state.produced_frames;
            state.input.clear();
            state.input_base = state.pushed_frames;
            self.shared.wake.notify_all();
        }
    }

    /// True while the neural restoration path is currently enabled for the
    /// detected source quality.
    pub fn is_neural_active(&self) -> bool {
        self.shared.state.lock().unwrap().neural_active
    }

    /// A resident model owns an ONNX session; the driver may cache resources
    /// beyond its release. Cold/bypassed input need not own a session.
    pub fn is_model_resident(&self) -> bool {
        self.shared.state.lock().unwrap().model_resident
    }

    pub fn is_model_loading(&self) -> bool {
        self.shared.state.lock().unwrap().model_loading
    }

    /// Non-fatal delayed model failure. The stream remains aligned dry.
    pub fn take_model_error(&self) -> Option<NeuralHfError> {
        self.shared.state.lock().unwrap().model_error.take()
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
        if state.repair_allowed {
            state.input.extend(interleaved.iter().take(frames * 2).copied());
        }
        state.dry.extend(interleaved.iter().take(frames * 2).copied());
        state.pushed_frames += frames as i64;
        state.last_push = Instant::now();
        self.shared.wake.notify_all();
        frames
    }

    /// Pull fixed-delay output. A late worker is replaced with corresponding
    /// delayed dry input; initial latency or not-yet-pushed input is silence.
    /// This prevents the caller's current dry block from shifting alignment.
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
            while state.dry_base < i && !state.dry.is_empty() {
                state.dry.pop_front();
                state.dry.pop_front();
                state.dry_base += 1;
            }
            let dry = if state.dry_base == i && state.dry.len() >= 2 {
                state.dry_base += 1;
                (state.dry.pop_front().unwrap_or(0.0), state.dry.pop_front().unwrap_or(0.0))
            } else {
                (0.0, 0.0)
            };
            let out = if state.repair_allowed && state.ready_base == i
                && state.produced_frames > i && state.ready.len() >= 2 {
                state.ready_base += 1;
                (state.ready.pop_front().unwrap_or(0.0), state.ready.pop_front().unwrap_or(0.0))
            } else {
                dry
            };
            interleaved[filled * 2] = out.0;
            interleaved[filled * 2 + 1] = out.1;
            filled += 1;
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
        // VST/Tauri can drop a stream on a callback. Do not join a GPU
        // worker or provider teardown on that thread. The stop flag wakes
        // the window worker, which retires the model and closes the loader.
        drop(self.worker.take());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_power(cutoff: Option<f64>) -> Vec<f64> {
        (0..=MODEL_WINDOW_FRAMES / 2)
            .map(|i| {
                let hz = i as f64 * MODEL_SAMPLE_RATE as f64 / MODEL_WINDOW_FRAMES as f64;
                match cutoff {
                    // Squared magnitude of zero-phase eighth-order Butterworth.
                    Some(fc) => (1.0 + (hz / fc).powi(16)).powi(-2),
                    None => 1.0,
                }
            })
            .collect()
    }

    #[test]
    fn cutoff_probe_discriminates_severe_and_mild_band_limits() {
        assert_eq!(spectral_cutoff_deficit(&synthetic_power(Some(12_000.0))), Some(true));
        assert_eq!(spectral_cutoff_deficit(&synthetic_power(Some(8_000.0))), Some(true));
        assert_eq!(spectral_cutoff_deficit(&synthetic_power(Some(16_000.0))), Some(false));
        assert_eq!(spectral_cutoff_deficit(&synthetic_power(None)), Some(false));
    }

    #[test]
    fn cutoff_probe_rejects_silence_smooth_rolloff_and_invalid_power() {
        assert_eq!(spectral_cutoff_deficit(&vec![0.0; MODEL_WINDOW_FRAMES / 2 + 1]), None);
        let smooth: Vec<f64> = (0..=MODEL_WINDOW_FRAMES / 2)
            .map(|i| 1.0 / (i as f64 + 1.0).powi(2))
            .collect();
        assert_eq!(spectral_cutoff_deficit(&smooth), Some(false));
        let mut invalid = synthetic_power(None);
        invalid[20] = f64::NAN;
        assert_eq!(spectral_cutoff_deficit(&invalid), None);
    }

    #[test]
    fn cutoff_probe_detects_antiphase_stereo_without_mono_cancellation() {
        let n = MODEL_WINDOW_FRAMES;
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(n);
        let ifft = planner.plan_fft_inverse(n);
        let mut spectrum: Vec<Complex32> = (0..n)
            .map(|i| {
                let hz = i.min(n - i) as f64 * MODEL_SAMPLE_RATE as f64 / n as f64;
                Complex32::new(if hz < 12_000.0 { 1.0 } else { 0.0 }, 0.0)
            })
            .collect();
        ifft.process(&mut spectrum);
        let left: Vec<f32> = spectrum.iter().map(|x| x.re / n as f32).collect();
        let mut anti = left.clone();
        anti.extend(left.iter().map(|&x| -x));
        assert_eq!(input_cutoff_deficit(&anti, fft.as_ref()), Some(true));
        let mut impulse = vec![0.0; n * 2];
        impulse[0] = 1.0;
        impulse[n] = -1.0;
        assert_eq!(input_cutoff_deficit(&impulse, fft.as_ref()), Some(false));
    }

    #[test]
    fn cutoff_probe_streaks_require_consecutive_deficits_and_release_on_silence() {
        let (mut deficit, mut healthy) = (0, 0);
        advance_probe_streaks(Some(true), &mut deficit, &mut healthy);
        assert_eq!((deficit, healthy), (1, 0));
        advance_probe_streaks(None, &mut deficit, &mut healthy);
        assert_eq!((deficit, healthy), (0, 1));
        for _ in 0..3 {
            advance_probe_streaks(Some(true), &mut deficit, &mut healthy);
        }
        assert_eq!((deficit, healthy), (PROBE_DEFICIT_STREAK, 0));
        for _ in 0..5 {
            advance_probe_streaks(None, &mut deficit, &mut healthy);
        }
        assert_eq!((deficit, healthy), (0, PROBE_HEALTHY_STREAK));
    }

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
    fn cached_stereo_resampler_matches_direct_sinc_and_keeps_phase() {
        for rate in [32_000u32, 44_100, 48_000, 88_200, 96_000, 192_000, 48_001] {
            let geo = Geometry::new(rate).unwrap();
            let src = |i: i64| (i as f64 * 0.13).sin() as f32;
            let other = |i: i64| (i as f64 * 0.19).cos() as f32;
            let to_model = StereoResampler::new(rate, MODEL_SAMPLE_RATE, rate_cutoff(rate));
            let to_host = StereoResampler::new(MODEL_SAMPLE_RATE, rate, rate_cutoff(rate));
            for start in [-93, 0, 100] {
                let mut expected_l = vec![0.0; 128];
                let mut expected_r = expected_l.clone();
                let mut actual_l = expected_l.clone();
                let mut actual_r = expected_l.clone();
                resample_to_model(&geo, src, start, &mut expected_l);
                resample_to_model(&geo, other, start, &mut expected_r);
                to_model.process(start, |i| (src(i), other(i)), &mut actual_l, &mut actual_r);
                for (&a, &b) in actual_l.iter().zip(&expected_l).chain(actual_r.iter().zip(&expected_r)) {
                    assert!((a-b).abs() < 5e-5, "model rate={rate} at {start}: {a} vs {b}");
                }
                resample_to_host(&geo, src, start, 0, &mut expected_l);
                resample_to_host(&geo, other, start, 0, &mut expected_r);
                to_host.process(start, |i| (src(i), other(i)), &mut actual_l, &mut actual_r);
                for (&a, &b) in actual_l.iter().zip(&expected_l).chain(actual_r.iter().zip(&expected_r)) {
                    assert!((a-b).abs() < 5e-5, "host rate={rate} at {start}: {a} vs {b}");
                }
            }
            // Exactly periodic coordinates even many hours into playback.
            let kernel = &to_host;
            let cycle = 100_000_000i64;
            let offset = kernel.phase_count * cycle;
            let source_offset = kernel.source_step * cycle;
            let early = kernel.sample(17, &|i| (src(i), other(i)));
            let late = kernel.sample(17 + offset, &|i| (src(i-source_offset), other(i-source_offset)));
            assert_eq!(early, late, "phase drift at {rate}");
            assert!(kernel.table.len() <= MAX_CACHED_PHASES as usize * (MAX_KERNEL_TAPS+1));
        }
    }

    /// Synthetic real-model benchmark, deliberately excluded from ordinary tests.
    /// Run with --release --ignored --nocapture --test-threads=1.
    #[test]
    #[ignore = "manual performance measurement"]
    fn benchmark_neural_window_hot_path() {
        let path = model_path();
        assert!(path.is_file());
        for rate in [44_100u32, 48_000, 96_000, 192_000] {
            let mut p = WindowProcessor::new(rate, &path, 1).unwrap();
            let input = noise(p.geo.window * 4, 12345);
            let get = |i: i64, ch: usize| {
                input[(i.rem_euclid((input.len() / 2) as i64) as usize) * 2 + ch] * 0.1
            };
            let mut prepare = Vec::new();
            let mut model = Vec::new();
            let mut total = Vec::new();
            for step in 0..112 {
                let start = step * p.geo.hop as i64;
                let g = p.g_start_for(start);
                let begin = Instant::now();
                p.prepare_input(start, |i| get(i, 0), |i| get(i, 1));
                let prep = begin.elapsed().as_secs_f64() * 1e3;
                let infer_start = Instant::now();
                p.infer(start, g).unwrap();
                let infer = infer_start.elapsed().as_secs_f64() * 1e3;
                if step >= 12 {
                    prepare.push(prep);
                    model.push(infer);
                    total.push(begin.elapsed().as_secs_f64() * 1e3);
                }
                std::hint::black_box(&p.host_out_l);
            }
            let pct = |values: &mut Vec<f64>, p: usize| {
                values.sort_by(|a, b| a.total_cmp(b));
                values[(values.len() - 1) * p / 100]
            };
            println!("HF_BENCH rate={rate} prepare_p50={:.3} infer_resample_p50={:.3} total_p50={:.3} total_p90={:.3} total_p99={:.3} ms",
                pct(&mut prepare, 50), pct(&mut model, 50), pct(&mut total, 50),
                pct(&mut total, 90), pct(&mut total, 99));
            let (_, p90) = p.calibrate().unwrap();
            match stream_timing(&p.geo, p90) {
                Ok((_, delay)) => println!("HF_CALIBRATION rate={rate} p90={:.3} ms delay={:.3} ms", p90*1e3, delay as f64 / rate as f64 * 1e3),
                Err(error) => println!("HF_CALIBRATION rate={rate} fallback: {error}"),
            }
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
        assert!(!stream.is_model_loading() && !stream.is_model_resident());
        assert_eq!(stream.shared.state.lock().unwrap().model_load_attempts, 0);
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

    fn bandlimited_noise(frames: usize, seed: u32) -> Vec<f32> {
        let raw = noise(frames, seed);
        let half = 24i64;
        let cutoff = 10_000.0 / 48_000.0;
        let taps: Vec<f32> = (-half..=half).map(|k| {
            let d = k as f64;
            let x = 2.0 * std::f64::consts::PI * cutoff * d;
            let sinc = if k == 0 { 1.0 } else { x.sin() / x };
            let hann = 0.5 * (1.0 + (std::f64::consts::PI * d / half as f64).cos());
            (2.0 * cutoff * sinc * hann) as f32
        }).collect();
        let mut result = vec![0.0; raw.len()];
        for n in 0..frames {
            for (j, w) in taps.iter().enumerate() {
                let i = (n as i64 + j as i64 - half).rem_euclid(frames as i64) as usize;
                result[n*2] += raw[i*2] * w;
                result[n*2+1] += raw[i*2+1] * w;
            }
        }
        result
    }

    fn pump(
        stream: &mut NeuralHfStream, input: &[f32], position: &mut usize, paced: bool,
    ) -> Vec<f32> {
        let mut output = vec![0.0; input.len()];
        for (a, b) in input.chunks(1024).zip(output.chunks_mut(1024)) {
            let n = a.len() / 2;
            assert_eq!(stream.push(a), n);
            wait_for_output(stream, *position, n);
            assert_eq!(stream.pull_into(b), n);
            *position += n;
            if paced {
                thread::sleep(Duration::from_millis(10));
            }
        }
        output
    }

    fn model_counts(stream: &NeuralHfStream) -> (u64,u64) {
        let state = stream.shared.state.lock().unwrap();
        (state.model_load_attempts, state.model_releases)
    }

    fn wait_until(mut f: impl FnMut() -> bool, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while !f() {
            if Instant::now() > deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(5));
        }
        true
    }

    #[test]
    fn lazy_loader_is_nonblocking_and_failure_is_aligned_dry() {
        let processor = WindowProcessor::new_cpu(48_000).unwrap();
        let (_, delay) = fixed_stream_timing(&processor.geo).unwrap();
        let (unblock, gate) = mpsc::channel();
        let gate = Mutex::new(gate);
        let factory: ModelFactory = Arc::new(move || {
            let _ = gate.lock().unwrap().recv_timeout(Duration::from_secs(10));
            Err(NeuralHfError::ModelLoad("injected failure".into()))
        });
        let mut stream = NeuralHfStream::start(processor, delay, factory).unwrap();
        let mut position = 0;
        let mut all_input = Vec::new();
        let mut all_output = Vec::new();
        let signal = bandlimited_noise(48_000, 0x973f3cf9);
        let first = &signal[..1920*2]; // 40ms: one probe only.
        all_input.extend_from_slice(first);
        all_output.extend(pump(&mut stream, first, &mut position, false));
        assert_eq!(model_counts(&stream), (0,0));
        let second = &signal[1920*2..9600*2];
        all_input.extend_from_slice(second);
        all_output.extend(pump(&mut stream, second, &mut position, false));
        assert!(stream.is_model_loading());
        assert!(!stream.is_model_resident() && !stream.is_neural_active());
        assert_eq!(model_counts(&stream), (1,0));
        let bulk = &signal[9600*2..];
        all_input.extend_from_slice(bulk);
        all_output.extend(pump(&mut stream, bulk, &mut position, false));
        assert!(stream.is_model_loading());
        assert_eq!(&all_output[delay*2..], &all_input[..all_output.len()-delay*2]);
        // Finish load with an error while input remains deficient. Further
        // probes must not cause a load storm or corrupt aligned dry frames.
        unblock.send(()).unwrap();
        for _ in 0..10 {
            all_input.extend_from_slice(&signal[..4800*2]);
            all_output.extend(pump(&mut stream, &signal[..4800*2], &mut position, false));
            if !stream.is_model_loading() { break; }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!stream.is_model_loading() && !stream.is_model_resident());
        assert!(matches!(stream.take_model_error(), Some(NeuralHfError::ModelLoad(_))));
        assert!(!stream.has_failed());
        all_input.extend_from_slice(&signal);
        all_output.extend(pump(&mut stream, &signal, &mut position, false));
        assert_eq!(model_counts(&stream), (1,0));
        assert_eq!(stream.delay_frames(), delay);
        assert_eq!(&all_output[delay*2..], &all_input[..all_output.len()-delay*2]);
    }

    #[test]
    fn stale_load_result_is_retired_without_activation_and_drop_does_not_join() {
        let processor = WindowProcessor::new_cpu(48_000).unwrap();
        let (_, delay) = fixed_stream_timing(&processor.geo).unwrap();
        let (unblock, gate) = mpsc::channel();
        let gate = Mutex::new(gate);
        let path = model_path();
        let factory: ModelFactory = Arc::new(move || {
            gate.lock().unwrap().recv_timeout(Duration::from_secs(10))
                .map_err(|_| NeuralHfError::ModelLoad("test timeout".into()))?;
            // Real session: stale results must be destroyed, never inferred.
            build_session(&path, 1)
        });
        let mut stream = NeuralHfStream::start(processor, delay, factory).unwrap();
        let mut position = 0;
        let limited = bandlimited_noise(9600, 77);
        pump(&mut stream, &limited, &mut position, false);
        assert!(stream.is_model_loading());
        let healthy = noise(48_000 / 2, 123);
        pump(&mut stream, &healthy, &mut position, false);
        unblock.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while stream.is_model_loading() && Instant::now() < deadline {
            pump(&mut stream, &healthy[..4096], &mut position, false);
            assert!(!stream.is_neural_active());
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!stream.is_model_loading());
        assert!(!stream.is_model_resident() && !stream.is_neural_active());
        assert!(wait_until(|| model_counts(&stream).1 == 1, Duration::from_secs(10)));
        assert_eq!(model_counts(&stream), (1,1));

        // A second stream with an intentionally blocked load: dropping it
        // must not wait for provider creation. The pending lifecycle thread
        // can finish after the audio owner is gone.
        let processor = WindowProcessor::new_cpu(48_000).unwrap();
        let (_, delay) = fixed_stream_timing(&processor.geo).unwrap();
        let (unblock, gate) = mpsc::channel();
        let gate = Mutex::new(gate);
        let factory: ModelFactory = Arc::new(move || {
            let _ = gate.lock().unwrap().recv_timeout(Duration::from_secs(10));
            Err(NeuralHfError::ModelLoad("test cancelled".into()))
        });
        let mut stream = NeuralHfStream::start(processor, delay, factory).unwrap();
        pump(&mut stream, &limited, &mut 0, false);
        assert!(stream.is_model_loading());
        let started = Instant::now();
        drop(stream);
        assert!(started.elapsed() < Duration::from_millis(250));
        let _ = unblock.send(());
    }

    #[test]
    fn external_scene_disable_retires_active_model_and_keeps_aligned_dry() {
        let mut stream = NeuralHfStream::new(48_000, &model_path(), 1).unwrap();
        let delay = stream.delay_frames();
        let limited = bandlimited_noise(9600, 409);
        let mut total_input = Vec::new();
        let mut position = 0;
        let deadline = Instant::now() + Duration::from_secs(10);
        while !stream.is_neural_active() && Instant::now() < deadline {
            total_input.extend_from_slice(&limited);
            pump(&mut stream, &limited, &mut position, false);
            thread::sleep(Duration::from_millis(10));
        }
        assert!(stream.is_neural_active(), "{:?}", stream.take_model_error());
        assert_eq!(model_counts(&stream).0, 1);
        // Live change to Cinema must immediately use matching dry samples and
        // retire the model, preserving the latency advertised to the host.
        stream.disable_repair();
        assert!(!stream.is_neural_active());
        let emitted = position;
        total_input.extend_from_slice(&limited);
        let mut out = vec![0.0; limited.len()];
        for (input, output) in limited.chunks(1024).zip(out.chunks_mut(1024)) {
            assert_eq!(stream.push(input), input.len()/2);
            assert_eq!(stream.pull_into(output), output.len()/2);
        }
        assert_eq!(&out, &total_input[(emitted-delay)*2..(emitted-delay+out.len()/2)*2]);
        assert!(wait_until(|| model_counts(&stream).1 == 1, Duration::from_secs(10)));
        assert!(!stream.is_model_resident() && !stream.is_model_loading());
        assert_eq!(model_counts(&stream), (1,1));
        assert_eq!(stream.delay_frames(), delay);
        assert!(stream.shared.state.lock().unwrap().input.is_empty());
    }

    #[test]
    fn external_scene_disable_while_loading_discards_pending_session() {
        let processor = WindowProcessor::new_cpu(48_000).unwrap();
        let (_, delay) = fixed_stream_timing(&processor.geo).unwrap();
        let (unblock, gate) = mpsc::channel();
        let (entered_tx, entered_rx) = mpsc::channel();
        let gate = Mutex::new(gate);
        let path = model_path();
        let factory: ModelFactory = Arc::new(move || {
            let _ = entered_tx.send(());
            gate.lock().unwrap().recv_timeout(Duration::from_secs(10))
                .map_err(|_| NeuralHfError::ModelLoad("test timeout".into()))?;
            build_session(&path, 1)
        });
        let mut stream = NeuralHfStream::start(processor, delay, factory).unwrap();
        let mut position = 0;
        let limited = bandlimited_noise(9600, 194);
        pump(&mut stream, &limited, &mut position, false);
        assert!(stream.is_model_loading());
        entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        stream.disable_repair();
        unblock.send(()).unwrap();
        let mut out = vec![0.0; limited.len()];
        for (input, output) in limited.chunks(1024).zip(out.chunks_mut(1024)) {
            stream.push(input);
            stream.pull_into(output);
        }
        let mut expected = limited.clone();
        expected.extend_from_slice(&limited);
        assert_eq!(&out, &expected[(position-delay)*2..(position-delay+out.len()/2)*2]);
        assert!(wait_until(|| !stream.is_model_loading(), Duration::from_secs(10)));
        assert!(!stream.is_model_resident() && !stream.is_neural_active());
        assert_eq!(model_counts(&stream).0, 1);
        assert_eq!(stream.delay_frames(), delay);
    }

    #[test]
    fn warm_model_releases_on_silence_and_input_clock_idle_and_reloads() {
        let mut stream = NeuralHfStream::new(48_000, &model_path(), 1).unwrap();
        let delay = stream.delay_frames();
        let mut position = 0;
        let limited = bandlimited_noise(9600, 331);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !stream.is_neural_active() && Instant::now() < deadline {
            pump(&mut stream, &limited, &mut position, false);
            thread::sleep(Duration::from_millis(10));
        }
        assert!(stream.is_neural_active(), "{:?}", stream.take_model_error());
        assert!(stream.is_model_resident());
        assert_eq!(model_counts(&stream), (1,0));
        // Four unknown/silent probes bypass, followed by five seconds of
        // continuous dry playback. Use audio time, not wall-clock sleep.
        let silence = vec![0.0; 48_000*2];
        for _ in 0..7 {
            pump(&mut stream, &silence, &mut position, false);
        }
        assert!(!stream.is_neural_active() && !stream.is_model_resident());
        assert!(wait_until(|| model_counts(&stream).1 == 1, Duration::from_secs(10)));
        let deadline = Instant::now() + Duration::from_secs(10);
        while !stream.is_neural_active() && Instant::now() < deadline {
            pump(&mut stream, &limited, &mut position, false);
            thread::sleep(Duration::from_millis(10));
        }
        assert!(stream.is_neural_active(), "{:?}", stream.take_model_error());
        assert_eq!(model_counts(&stream).0, 2);
        // No pushes and no pulls: a wall-clock timeout must still release.
        assert!(wait_until(|| model_counts(&stream).1 == 2, Duration::from_secs(8)));
        assert!(!stream.is_model_resident() && !stream.is_neural_active());
        assert_eq!(stream.delay_frames(), delay);
    }

    #[test]
    #[ignore = "manual Windows process/GPU lifecycle sampling"]
    fn manual_model_lifecycle_measurement() {
        let mut stream = NeuralHfStream::new(48_000, &model_path(), 1).unwrap();
        let mut position = 0;
        let healthy = noise(48_000, 0xbee);
        let limited = bandlimited_noise(48_000, 0xfee);
        println!("HF_LIFECYCLE pid={} stage=cold", std::process::id());
        for _ in 0..2 { pump(&mut stream, &healthy, &mut position, true); }
        assert_eq!(model_counts(&stream), (0,0));
        println!("HF_LIFECYCLE stage=load");
        let deadline = Instant::now() + Duration::from_secs(12);
        while !stream.is_neural_active() && Instant::now() < deadline {
            pump(&mut stream, &limited, &mut position, true);
        }
        assert!(stream.is_neural_active(), "{:?}", stream.take_model_error());
        println!("HF_LIFECYCLE stage=active");
        for _ in 0..3 { pump(&mut stream, &limited, &mut position, true); }
        println!("HF_LIFECYCLE stage=healthy_hold");
        for _ in 0..7 { pump(&mut stream, &healthy, &mut position, true); }
        assert!(wait_until(|| model_counts(&stream).1 == 1, Duration::from_secs(10)));
        println!("HF_LIFECYCLE stage=released");
        assert!(!stream.is_model_resident());
        for _ in 0..3 { pump(&mut stream, &healthy, &mut position, true); }
        drop(stream);
        println!("HF_LIFECYCLE stage=post_drop");
        thread::sleep(Duration::from_secs(3));
        println!("HF_LIFECYCLE stage=done");
    }

    #[test]
    fn streaming_activates_for_lossy_source() {
        let path = model_path();
        let rate = 48_000u32;
        let frames = rate as usize * 3;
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
        assert!(!stream.is_model_loading() && !stream.is_model_resident());
        while pulled < frames {
            let chunk = 512.min(frames - pulled);
            if pushed < frames {
                let take = (frames - pushed).min(1024);
                stream.push(&input[pushed * 2..(pushed + take) * 2]);
                pushed += take;
            }
            wait_for_output(&stream, pulled, chunk);
            let got = stream.pull_into(&mut output[pulled * 2..(pulled + chunk) * 2]);
            assert_eq!(got, chunk);
            pulled += chunk;
            // Simulate elapsed playback time, not an instantaneous file
            // replay, while the independent loader initializes/calibrates.
            if !stream.is_neural_active() {
                thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(
            stream.is_neural_active(),
            "band-limited source should enable neural restoration: {:?}",
            stream.take_model_error()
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
