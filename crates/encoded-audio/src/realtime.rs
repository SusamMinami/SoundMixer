use crate::feedback::{PlaybackFeedback, ToneMixer};
use crate::{
    build_iec61937_pause_burst_for_codec, inspect_encoded_frames, pack_iec61937_burst,
    validate_iec61937_burst, EncodeError, EncodedAudioCodec, Iec61937Burst,
    StreamingSurroundEncoder, SurroundEncoder, ENCODED_CHANNELS, ENCODED_SAMPLE_RATE,
};
use ringbuf::{
    traits::{Consumer, Observer, Producer, Split},
    HeapCons, HeapProd, HeapRb,
};
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub const MAX_IEC61937_BURST_BYTES: usize = 24_576;
const DEFAULT_PCM_CAPACITY_FRAMES: usize = 24_576;
const DEFAULT_BURST_BUFFER_SECONDS: usize = 2;
const DEFAULT_IDLE_POLL_MICROS: u64 = 500;
const HDMI_UPMIX_FADE_IN_FRAMES: usize = ENCODED_SAMPLE_RATE as usize * 6;

#[derive(Debug, Clone, Copy)]
pub struct RealtimeEncoderConfig {
    pub pcm_capacity_frames: usize,
    pub burst_capacity: usize,
    pub idle_poll_micros: u64,
}

impl RealtimeEncoderConfig {
    pub fn for_codec(codec: EncodedAudioCodec) -> Self {
        let burst_capacity = (ENCODED_SAMPLE_RATE as usize * DEFAULT_BURST_BUFFER_SECONDS)
            .div_ceil(codec.frame_samples())
            .clamp(2, 256);
        Self {
            pcm_capacity_frames: DEFAULT_PCM_CAPACITY_FRAMES,
            burst_capacity,
            idle_poll_micros: DEFAULT_IDLE_POLL_MICROS,
        }
    }

    fn validate(self, frame_samples: usize) -> Result<Self, EncodeError> {
        if self.pcm_capacity_frames < frame_samples * 2
            || self.pcm_capacity_frames > ENCODED_SAMPLE_RATE as usize * 2
        {
            return Err(EncodeError::InvalidInput(
                "realtime PCM queue must hold between two codec frames and two seconds of audio"
                    .to_string(),
            ));
        }
        if !(2..=256).contains(&self.burst_capacity) {
            return Err(EncodeError::InvalidInput(
                "realtime burst queue capacity must be between 2 and 256".to_string(),
            ));
        }
        if !(100..=10_000).contains(&self.idle_poll_micros) {
            return Err(EncodeError::InvalidInput(
                "encoder idle poll interval must be between 100 and 10000 microseconds".to_string(),
            ));
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcmQueueWrite {
    Queued { frames: usize },
    DroppedFull { frames: usize },
    RejectedStopped { frames: usize },
    InvalidLayout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RealtimeEncoderState {
    Starting,
    Running,
    Faulted,
    Stopped,
}

impl RealtimeEncoderState {
    fn as_u8(self) -> u8 {
        match self {
            Self::Starting => 0,
            Self::Running => 1,
            Self::Faulted => 2,
            Self::Stopped => 3,
        }
    }

    fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Running,
            2 => Self::Faulted,
            3 => Self::Stopped,
            _ => Self::Starting,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RealtimeEncoderDiagnostics {
    pub codec: EncodedAudioCodec,
    pub state: RealtimeEncoderState,
    pub pcm_frames_queued: u64,
    pub pcm_frames_consumed: u64,
    pub pcm_frames_dropped: u64,
    pub pcm_invalid_callbacks: u64,
    pub pcm_high_water_frames: u64,
    pub encoded_frames: u64,
    pub burst_high_water: u64,
    pub burst_queue_full_waits: u64,
    pub output_audio_bytes: u64,
    pub output_pause_bytes: u64,
    pub output_pause_bursts: u64,
    pub silent_frames_skipped: u64,
    pub silent_bursts_reused: u64,
    pub silent_bypass_entries: u64,
    pub encoder_errors: u64,
    pub last_error: Option<String>,
}

#[derive(Default)]
struct RealtimeCounters {
    pcm_frames_queued: AtomicU64,
    pcm_frames_consumed: AtomicU64,
    pcm_frames_dropped: AtomicU64,
    pcm_invalid_callbacks: AtomicU64,
    pcm_high_water_frames: AtomicU64,
    encoded_frames: AtomicU64,
    burst_high_water: AtomicU64,
    burst_queue_full_waits: AtomicU64,
    output_audio_bytes: AtomicU64,
    output_pause_bytes: AtomicU64,
    output_pause_bursts: AtomicU64,
    silent_frames_skipped: AtomicU64,
    silent_bursts_reused: AtomicU64,
    silent_bypass_entries: AtomicU64,
    encoder_errors: AtomicU64,
}

struct RealtimeControl {
    feedback: Arc<PlaybackFeedback>,
    codec: EncodedAudioCodec,
    stop_requested: AtomicBool,
    state: AtomicU8,
    counters: RealtimeCounters,
    last_error: Mutex<Option<String>>,
}

impl RealtimeControl {
    fn new(codec: EncodedAudioCodec) -> Self {
        Self {
            codec,
            feedback: Arc::new(PlaybackFeedback::default()),
            stop_requested: AtomicBool::new(false),
            state: AtomicU8::new(RealtimeEncoderState::Starting.as_u8()),
            counters: RealtimeCounters::default(),
            last_error: Mutex::new(None),
        }
    }

    fn state(&self) -> RealtimeEncoderState {
        RealtimeEncoderState::from_u8(self.state.load(Ordering::Acquire))
    }

    fn set_state(&self, state: RealtimeEncoderState) {
        self.state.store(state.as_u8(), Ordering::Release);
    }

    fn fail(&self, error: impl Into<String>) {
        let error = error.into();
        *self
            .last_error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(error);
        self.counters.encoder_errors.fetch_add(1, Ordering::Relaxed);
        self.set_state(RealtimeEncoderState::Faulted);
        self.stop_requested.store(true, Ordering::Release);
    }

    fn diagnostics(&self) -> RealtimeEncoderDiagnostics {
        RealtimeEncoderDiagnostics {
            codec: self.codec,
            state: self.state(),
            pcm_frames_queued: self.counters.pcm_frames_queued.load(Ordering::Relaxed),
            pcm_frames_consumed: self.counters.pcm_frames_consumed.load(Ordering::Relaxed),
            pcm_frames_dropped: self.counters.pcm_frames_dropped.load(Ordering::Relaxed),
            pcm_invalid_callbacks: self.counters.pcm_invalid_callbacks.load(Ordering::Relaxed),
            pcm_high_water_frames: self.counters.pcm_high_water_frames.load(Ordering::Relaxed),
            encoded_frames: self.counters.encoded_frames.load(Ordering::Relaxed),
            burst_high_water: self.counters.burst_high_water.load(Ordering::Relaxed),
            burst_queue_full_waits: self.counters.burst_queue_full_waits.load(Ordering::Relaxed),
            output_audio_bytes: self.counters.output_audio_bytes.load(Ordering::Relaxed),
            output_pause_bytes: self.counters.output_pause_bytes.load(Ordering::Relaxed),
            output_pause_bursts: self.counters.output_pause_bursts.load(Ordering::Relaxed),
            silent_frames_skipped: self.counters.silent_frames_skipped.load(Ordering::Relaxed),
            silent_bursts_reused: self.counters.silent_bursts_reused.load(Ordering::Relaxed),
            silent_bypass_entries: self.counters.silent_bypass_entries.load(Ordering::Relaxed),
            encoder_errors: self.counters.encoder_errors.load(Ordering::Relaxed),
            last_error: self
                .last_error
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone(),
        }
    }
}

pub struct RealtimePcmQueueWriter {
    mixer: ToneMixer,
    producer: HeapProd<i32>,
    control: Arc<RealtimeControl>,
    fade_in: Option<HdmiUpmixFadeIn>,
}

struct HdmiUpmixFadeIn {
    started: bool,
    elapsed_frames: usize,
}

impl HdmiUpmixFadeIn {
    const fn new() -> Self {
        Self {
            started: false,
            elapsed_frames: 0,
        }
    }

    fn gain_for_frame(&mut self, frame: &[f32]) -> f32 {
        if !self.started {
            if !frame.iter().any(|sample| float_to_s32(*sample) != 0) {
                return 1.0;
            }
            self.started = true;
        }
        if self.elapsed_frames >= HDMI_UPMIX_FADE_IN_FRAMES {
            return 1.0;
        }
        let position = self.elapsed_frames as f32 / HDMI_UPMIX_FADE_IN_FRAMES as f32;
        self.elapsed_frames += 1;
        position * position * (3.0 - 2.0 * position)
    }
}

impl RealtimePcmQueueWriter {
    fn new(producer: HeapProd<i32>, control: Arc<RealtimeControl>, startup_fade: bool) -> Self {
        Self {
            producer,
            control,
            mixer: ToneMixer::default(),
            fade_in: startup_fade.then(HdmiUpmixFadeIn::new),
        }
    }

    /// Queues one complete Process Tap callback without allocating or taking a lock.
    ///
    /// If there is not enough room for the whole callback, all its frames are
    /// dropped so the encoder never sees a partial interleaved frame.
    pub fn push_interleaved_f32(&mut self, samples: &[f32]) -> PcmQueueWrite {
        if samples.is_empty() || samples.len() % ENCODED_CHANNELS != 0 {
            self.control
                .counters
                .pcm_invalid_callbacks
                .fetch_add(1, Ordering::Relaxed);
            return PcmQueueWrite::InvalidLayout;
        }
        let frames = samples.len() / ENCODED_CHANNELS;
        if self.control.stop_requested.load(Ordering::Acquire)
            || matches!(
                self.control.state(),
                RealtimeEncoderState::Faulted | RealtimeEncoderState::Stopped
            )
        {
            self.control
                .counters
                .pcm_frames_dropped
                .fetch_add(frames as u64, Ordering::Relaxed);
            return PcmQueueWrite::RejectedStopped { frames };
        }
        if self.producer.vacant_len() < samples.len() {
            self.control
                .counters
                .pcm_frames_dropped
                .fetch_add(frames as u64, Ordering::Relaxed);
            return PcmQueueWrite::DroppedFull { frames };
        }
        // Publish once per callback and return to the normal bulk path
        // after startup, without any per-frame ring synchronization.
        let mut peaks = [0.; ENCODED_CHANNELS];
        let mut fade = self.fade_in.as_mut().filter(|f| f.elapsed_frames < HDMI_UPMIX_FADE_IN_FRAMES);
        self.mixer.begin(&self.control.feedback, ENCODED_SAMPLE_RATE);
        let converted = samples.chunks_exact(ENCODED_CHANNELS).flat_map(|frame| {
            let gain = fade.as_mut().map_or(1.0, |f| f.gain_for_frame(frame));
            let mut out: [f32; ENCODED_CHANNELS] = std::array::from_fn(|i| frame[i] * gain);
            self.mixer.frame(&mut out, ENCODED_SAMPLE_RATE, &mut peaks);
            out.map(float_to_s32)
        });
        let pushed = self.producer.push_iter(converted);
        self.control.feedback.publish(peaks);
        debug_assert_eq!(pushed, samples.len());
        self.control
            .counters
            .pcm_frames_queued
            .fetch_add(frames as u64, Ordering::Relaxed);
        update_max(
            &self.control.counters.pcm_high_water_frames,
            (self.producer.occupied_len() / ENCODED_CHANNELS) as u64,
        );
        PcmQueueWrite::Queued { frames }
    }

    pub fn available_frames(&self) -> usize {
        self.producer.vacant_len() / ENCODED_CHANNELS
    }
}

#[derive(Debug, Clone)]
pub struct Iec61937BurstSlot {
    codec: EncodedAudioCodec,
    data_type: u16,
    period_samples: usize,
    len: usize,
    bytes: [u8; MAX_IEC61937_BURST_BYTES],
}

impl Iec61937BurstSlot {
    fn from_burst(codec: EncodedAudioCodec, burst: &Iec61937Burst) -> Result<Self, EncodeError> {
        if burst.bytes.is_empty()
            || burst.bytes.len() > MAX_IEC61937_BURST_BYTES
            || burst.bytes.len() % 4 != 0
        {
            return Err(EncodeError::InvalidBurst(format!(
                "IEC 61937 burst size {} is outside the realtime slot contract",
                burst.bytes.len()
            )));
        }
        let mut slot = Self {
            codec,
            data_type: burst.data_type,
            period_samples: burst.period_samples,
            len: burst.bytes.len(),
            bytes: [0; MAX_IEC61937_BURST_BYTES],
        };
        slot.bytes[..slot.len].copy_from_slice(&burst.bytes);
        Ok(slot)
    }

    pub fn codec(&self) -> EncodedAudioCodec {
        self.codec
    }

    pub fn data_type(&self) -> u16 {
        self.data_type
    }

    pub fn period_samples(&self) -> usize {
        self.period_samples
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    fn same_encoded_burst(&self, other: &Self) -> bool {
        self.codec == other.codec
            && self.data_type == other.data_type
            && self.period_samples == other.period_samples
            && self.as_bytes() == other.as_bytes()
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct BurstReadReport {
    pub audio_bytes: usize,
    pub pause_bytes: usize,
    pub audio_bursts_completed: usize,
    pub pause_bursts_completed: usize,
}

pub struct Iec61937BurstQueueReader {
    consumer: HeapCons<Iec61937BurstSlot>,
    pause: Iec61937BurstSlot,
    current: Option<Iec61937BurstSlot>,
    current_offset: usize,
    control: Arc<RealtimeControl>,
}

impl Iec61937BurstQueueReader {
    fn new(
        consumer: HeapCons<Iec61937BurstSlot>,
        control: Arc<RealtimeControl>,
    ) -> Result<Self, EncodeError> {
        let pause = build_iec61937_pause_burst_for_codec(control.codec);
        Ok(Self {
            consumer,
            pause: Iec61937BurstSlot::from_burst(control.codec, &pause)?,
            current: None,
            current_offset: 0,
            control,
        })
    }

    /// Fills a bit-exact 16-bit stereo carrier buffer.
    ///
    /// Real bursts are never split semantically, although a Core Audio callback
    /// may consume them in several byte ranges. If no real burst is ready at a
    /// period boundary, a complete 3-frame IEC 61937 pause burst is emitted.
    pub fn fill_carrier(&mut self, output: &mut [u8]) -> Result<BurstReadReport, EncodeError> {
        if output.len() % 4 != 0 {
            return Err(EncodeError::InvalidInput(
                "encoded output buffer must contain complete 16-bit stereo carrier frames"
                    .to_string(),
            ));
        }
        let mut report = BurstReadReport::default();
        let mut written = 0;
        while written < output.len() {
            if self.current_offset == 0 {
                self.current = self.consumer.try_pop();
            }
            let is_audio = self.current.is_some();
            let source = self
                .current
                .as_ref()
                .map(Iec61937BurstSlot::as_bytes)
                .unwrap_or_else(|| self.pause.as_bytes());
            let copied = (source.len() - self.current_offset).min(output.len() - written);
            output[written..written + copied]
                .copy_from_slice(&source[self.current_offset..self.current_offset + copied]);
            written += copied;
            self.current_offset += copied;
            if is_audio {
                report.audio_bytes += copied;
            } else {
                report.pause_bytes += copied;
            }
            if self.current_offset == source.len() {
                self.current_offset = 0;
                self.current = None;
                if is_audio {
                    report.audio_bursts_completed += 1;
                } else {
                    report.pause_bursts_completed += 1;
                }
            }
        }
        self.control
            .counters
            .output_audio_bytes
            .fetch_add(report.audio_bytes as u64, Ordering::Relaxed);
        self.control
            .counters
            .output_pause_bytes
            .fetch_add(report.pause_bytes as u64, Ordering::Relaxed);
        self.control
            .counters
            .output_pause_bursts
            .fetch_add(report.pause_bursts_completed as u64, Ordering::Relaxed);
        Ok(report)
    }

    pub fn queued_bursts(&self) -> usize {
        self.consumer.occupied_len()
    }
}

pub struct RealtimeEncoderThread {
    control: Arc<RealtimeControl>,
    worker: Option<JoinHandle<()>>,
}

impl RealtimeEncoderThread {
    pub fn feedback(&self) -> Arc<PlaybackFeedback> {
        self.control.feedback.clone()
    }

    pub fn diagnostics(&self) -> RealtimeEncoderDiagnostics {
        self.control.diagnostics()
    }

    pub fn request_stop(&self) {
        self.control.stop_requested.store(true, Ordering::Release);
    }

    pub fn stop(mut self) -> RealtimeEncoderDiagnostics {
        self.stop_and_join();
        self.control.diagnostics()
    }

    fn stop_and_join(&mut self) {
        self.request_stop();
        if let Some(worker) = self.worker.take() {
            if worker.join().is_err() {
                self.control.fail("realtime encoder thread panicked");
            }
        }
    }
}

impl Drop for RealtimeEncoderThread {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

/// Spawns the regular realtime encoder with startup fade disabled.
pub fn spawn_realtime_encoder(
    encoder: Box<dyn SurroundEncoder>,
    config: RealtimeEncoderConfig,
) -> Result<
    (
        RealtimePcmQueueWriter,
        Iec61937BurstQueueReader,
        RealtimeEncoderThread,
    ),
    EncodeError,
> {
    spawn_realtime_encoder_with_fade(encoder, config, false)
}

/// Spawns the regular realtime encoder with an explicit PCM startup fade.
pub fn spawn_realtime_encoder_with_fade(
    encoder: Box<dyn SurroundEncoder>,
    config: RealtimeEncoderConfig,
    startup_fade: bool,
) -> Result<
    (
        RealtimePcmQueueWriter,
        Iec61937BurstQueueReader,
        RealtimeEncoderThread,
    ),
    EncodeError,
> {
    let codec = encoder.codec();
    let format = encoder.input_format();
    if format.sample_rate != ENCODED_SAMPLE_RATE
        || format.channels != ENCODED_CHANNELS
        || format.channel_layout != "5.1(side)"
        || format.sample_format != "s32le"
    {
        return Err(EncodeError::InvalidInput(
            "realtime encoder must accept 48 kHz 5.1(side) interleaved S32LE PCM".to_string(),
        ));
    }
    let frame_samples = encoder.frame_samples();
    if frame_samples == 0 || frame_samples != codec.frame_samples() {
        return Err(EncodeError::InvalidInput(
            "realtime encoder frame size does not match the transport codec".to_string(),
        ));
    }
    let config = config.validate(frame_samples)?;
    let pcm_capacity_samples = config
        .pcm_capacity_frames
        .checked_mul(ENCODED_CHANNELS)
        .ok_or_else(|| EncodeError::InvalidInput("PCM queue capacity overflow".to_string()))?;
    let (pcm_producer, pcm_consumer) = HeapRb::<i32>::new(pcm_capacity_samples).split();
    let (burst_producer, burst_consumer) =
        HeapRb::<Iec61937BurstSlot>::new(config.burst_capacity).split();
    let control = Arc::new(RealtimeControl::new(codec));
    let writer = RealtimePcmQueueWriter::new(pcm_producer, control.clone(), startup_fade);
    let reader = Iec61937BurstQueueReader::new(burst_consumer, control.clone())?;
    let worker_control = control.clone();
    let worker = thread::Builder::new()
        .name(format!("{}-encoder", codec.display_name().to_lowercase()))
        .spawn(move || {
            run_encoder_worker(
                encoder,
                pcm_consumer,
                burst_producer,
                worker_control,
                frame_samples,
                Duration::from_micros(config.idle_poll_micros),
            )
        })
        .map_err(|error| {
            EncodeError::ProcessFailed(format!("unable to start realtime encoder thread: {error}"))
        })?;
    Ok((
        writer,
        reader,
        RealtimeEncoderThread {
            control,
            worker: Some(worker),
        },
    ))
}

/// Spawns the persistent streaming encoder with startup fade disabled.
pub fn spawn_streaming_realtime_encoder(
    encoder: Box<dyn StreamingSurroundEncoder>,
    config: RealtimeEncoderConfig,
) -> Result<
    (
        RealtimePcmQueueWriter,
        Iec61937BurstQueueReader,
        RealtimeEncoderThread,
    ),
    EncodeError,
> {
    spawn_streaming_realtime_encoder_with_fade(encoder, config, false)
}

/// Spawns the persistent streaming encoder with an explicit PCM startup fade.
pub fn spawn_streaming_realtime_encoder_with_fade(
    encoder: Box<dyn StreamingSurroundEncoder>,
    config: RealtimeEncoderConfig,
    startup_fade: bool,
) -> Result<
    (
        RealtimePcmQueueWriter,
        Iec61937BurstQueueReader,
        RealtimeEncoderThread,
    ),
    EncodeError,
> {
    let codec = encoder.codec();
    let format = encoder.input_format();
    if format.sample_rate != ENCODED_SAMPLE_RATE
        || format.channels != ENCODED_CHANNELS
        || format.channel_layout != "5.1(side)"
        || format.sample_format != "s32le"
    {
        return Err(EncodeError::InvalidInput(
            "streaming encoder must accept 48 kHz 5.1(side) interleaved S32LE PCM".to_string(),
        ));
    }
    let frame_samples = encoder.frame_samples();
    if frame_samples == 0 || frame_samples != codec.frame_samples() {
        return Err(EncodeError::InvalidInput(
            "streaming encoder frame size does not match the transport codec".to_string(),
        ));
    }
    let config = config.validate(frame_samples)?;
    let pcm_capacity_samples = config
        .pcm_capacity_frames
        .checked_mul(ENCODED_CHANNELS)
        .ok_or_else(|| EncodeError::InvalidInput("PCM queue capacity overflow".to_string()))?;
    let (pcm_producer, pcm_consumer) = HeapRb::<i32>::new(pcm_capacity_samples).split();
    let (burst_producer, burst_consumer) =
        HeapRb::<Iec61937BurstSlot>::new(config.burst_capacity).split();
    let control = Arc::new(RealtimeControl::new(codec));
    let writer = RealtimePcmQueueWriter::new(pcm_producer, control.clone(), startup_fade);
    let reader = Iec61937BurstQueueReader::new(burst_consumer, control.clone())?;
    let worker_control = control.clone();
    let worker = thread::Builder::new()
        .name(format!(
            "{}-streaming-encoder",
            codec.display_name().to_lowercase()
        ))
        .spawn(move || {
            run_streaming_encoder_worker(
                encoder,
                pcm_consumer,
                burst_producer,
                worker_control,
                frame_samples,
                Duration::from_micros(config.idle_poll_micros),
            )
        })
        .map_err(|error| {
            EncodeError::ProcessFailed(format!(
                "unable to start persistent encoder thread: {error}"
            ))
        })?;
    Ok((
        writer,
        reader,
        RealtimeEncoderThread {
            control,
            worker: Some(worker),
        },
    ))
}

fn run_encoder_worker(
    mut encoder: Box<dyn SurroundEncoder>,
    mut pcm_consumer: HeapCons<i32>,
    mut burst_producer: HeapProd<Iec61937BurstSlot>,
    control: Arc<RealtimeControl>,
    frame_samples: usize,
    idle_poll: Duration,
) {
    let sample_count = frame_samples * ENCODED_CHANNELS;
    let mut pcm = vec![0_i32; sample_count];
    let mut encoded = Vec::new();
    control.set_state(RealtimeEncoderState::Running);
    while !control.stop_requested.load(Ordering::Acquire) {
        if pcm_consumer.occupied_len() < sample_count {
            thread::sleep(idle_poll);
            continue;
        }
        if pcm_consumer.pop_slice(&mut pcm) != sample_count {
            control.fail("PCM queue returned a partial codec frame");
            break;
        }
        control
            .counters
            .pcm_frames_consumed
            .fetch_add(frame_samples as u64, Ordering::Relaxed);
        encoded.clear();
        let info = match encoder.encode(&pcm, &mut encoded) {
            Ok(info) => info,
            Err(error) => {
                control.fail(format!(
                    "{} realtime encode failed: {error}",
                    control.codec.display_name()
                ));
                break;
            }
        };
        if encoded.is_empty() && info.frame_count == 0 {
            continue;
        }
        let frames = match inspect_encoded_frames(control.codec, &encoded) {
            Ok(frames) => frames,
            Err(error) => {
                control.fail(format!(
                    "realtime encoder emitted an invalid bitstream: {error}"
                ));
                break;
            }
        };
        if frames.len() != info.frame_count
            || frames.len() != info.frame_sizes.len()
            || info.samples_per_frame != frame_samples
            || frames
                .iter()
                .zip(&info.frame_sizes)
                .any(|(frame, size)| frame.payload.len() != *size)
        {
            control.fail("realtime encoder frame metadata does not match its bitstream");
            break;
        }
        for frame in frames {
            if frame.samples != frame_samples {
                control.fail(format!(
                    "encoded frame period {} does not match expected {frame_samples}",
                    frame.samples
                ));
                break;
            }
            let burst = match pack_iec61937_burst(control.codec, &frame.payload) {
                Ok(burst) => burst,
                Err(error) => {
                    control.fail(format!("IEC 61937 packing failed: {error}"));
                    break;
                }
            };
            if let Err(error) = validate_iec61937_burst(control.codec, &burst.bytes) {
                control.fail(format!("IEC 61937 validation failed: {error}"));
                break;
            }
            let mut pending = match Iec61937BurstSlot::from_burst(control.codec, &burst) {
                Ok(slot) => slot,
                Err(error) => {
                    control.fail(error.to_string());
                    break;
                }
            };
            loop {
                match burst_producer.try_push(pending) {
                    Ok(()) => {
                        control
                            .counters
                            .encoded_frames
                            .fetch_add(1, Ordering::Relaxed);
                        update_max(
                            &control.counters.burst_high_water,
                            burst_producer.occupied_len() as u64,
                        );
                        break;
                    }
                    Err(slot) => {
                        pending = slot;
                        control
                            .counters
                            .burst_queue_full_waits
                            .fetch_add(1, Ordering::Relaxed);
                        if control.stop_requested.load(Ordering::Acquire) {
                            break;
                        }
                        thread::sleep(idle_poll);
                    }
                }
            }
            if control.stop_requested.load(Ordering::Acquire) {
                break;
            }
        }
    }
    if control.state() != RealtimeEncoderState::Faulted {
        control.set_state(RealtimeEncoderState::Stopped);
    }
}

fn run_streaming_encoder_worker(
    mut encoder: Box<dyn StreamingSurroundEncoder>,
    mut pcm_consumer: HeapCons<i32>,
    mut burst_producer: HeapProd<Iec61937BurstSlot>,
    control: Arc<RealtimeControl>,
    frame_samples: usize,
    idle_poll: Duration,
) {
    const MAXIMUM_IN_FLIGHT_FRAMES: usize = 32;
    const REQUIRED_IDENTICAL_SILENT_BURSTS: u8 = 2;

    let sample_count = frame_samples * ENCODED_CHANNELS;
    let mut pcm = vec![0_i32; sample_count];
    let mut encoded = Vec::new();
    let mut pending_inputs = VecDeque::with_capacity(MAXIMUM_IN_FLIGHT_FRAMES);
    let mut silence = StreamingSilenceReuse::new(REQUIRED_IDENTICAL_SILENT_BURSTS);
    control.set_state(RealtimeEncoderState::Running);
    while !control.stop_requested.load(Ordering::Acquire) {
        let mut progressed = false;

        while pending_inputs.len() < MAXIMUM_IN_FLIGHT_FRAMES
            && pcm_consumer.occupied_len() >= sample_count
        {
            if pcm_consumer.pop_slice(&mut pcm) != sample_count {
                control.fail("PCM queue returned a partial streaming codec frame");
                break;
            }
            progressed = true;
            control
                .counters
                .pcm_frames_consumed
                .fetch_add(frame_samples as u64, Ordering::Relaxed);
            let silent = pcm_is_silent(&pcm);
            // FFmpeg can keep several frames buffered indefinitely. Preserve that
            // latency and FIFO order, but only park known silent frames. Never
            // skip past a pending frame that may contain programme audio.
            if silent && pending_inputs.iter().all(|&zero| zero) {
                if let Some(burst) = &silence.confirmed_burst {
                    if !silence.bypass_active {
                        silence.bypass_active = true;
                        control
                            .counters
                            .silent_bypass_entries
                            .fetch_add(1, Ordering::Relaxed);
                    }
                    if !queue_reused_silent_burst(&mut burst_producer, &control, burst, idle_poll) {
                        break;
                    }
                    control
                        .counters
                        .silent_frames_skipped
                        .fetch_add(1, Ordering::Relaxed);
                    control
                        .counters
                        .silent_bursts_reused
                        .fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            }
            if !silent {
                silence.reset_for_audio();
            }
            if let Err(e) = encoder.submit_pcm(&pcm) {
                control.fail(format!(
                    "{} persistent submit failed: {e}",
                    control.codec.display_name()
                ));
                break;
            }
            pending_inputs.push_back(silent);
        }
        if control.state() == RealtimeEncoderState::Faulted {
            break;
        }
        loop {
            encoded.clear();
            let info = match encoder.try_receive(&mut encoded) {
                Ok(Some(info)) => info,
                Ok(None) => break,
                Err(error) => {
                    control.fail(format!(
                        "{} persistent receive failed: {error}",
                        control.codec.display_name()
                    ));
                    break;
                }
            };
            if info.frame_count == 0 || info.frame_count > pending_inputs.len() {
                control.fail("persistent encoder returned an invalid in-flight frame count");
                break;
            }
            if let Err(error) = queue_encoded_output(
                &mut burst_producer,
                &control,
                &encoded,
                &info,
                frame_samples,
                idle_poll,
                &mut pending_inputs,
                &mut silence,
            ) {
                control.fail(error);
                break;
            }
            progressed = true;
        }
        if control.state() == RealtimeEncoderState::Faulted {
            break;
        }

        if !progressed {
            // Fewer wakeups when parked, still below one 48 kHz DTS/AC-3 period.
            thread::sleep(if silence.bypass_active {
                idle_poll.max(Duration::from_millis(3))
            } else {
                idle_poll
            });
        }
    }
    if control.state() != RealtimeEncoderState::Faulted {
        control.set_state(RealtimeEncoderState::Stopped);
    }
}

struct StreamingSilenceReuse {
    candidate_burst: Option<Iec61937BurstSlot>,
    confirmed_burst: Option<Iec61937BurstSlot>,
    identical_silent_outputs: u8,
    required_identical_silent_outputs: u8,
    bypass_active: bool,
}

impl StreamingSilenceReuse {
    fn new(required_identical_silent_outputs: u8) -> Self {
        Self {
            candidate_burst: None,
            confirmed_burst: None,
            identical_silent_outputs: 0,
            required_identical_silent_outputs,
            bypass_active: false,
        }
    }

    fn observe_output(&mut self, input_was_silent: bool, burst: &Iec61937BurstSlot) {
        if !input_was_silent {
            self.reset_for_audio();
            return;
        }
        // Repeated bit-identical output keeps codec delay, ringing, or
        // nondeterministic dither from enabling an unsafe silence bypass.
        let matches_candidate = self
            .candidate_burst
            .as_ref()
            .is_some_and(|candidate| candidate.same_encoded_burst(burst));
        if matches_candidate {
            self.identical_silent_outputs = self.identical_silent_outputs.saturating_add(1);
        } else {
            self.candidate_burst = Some(burst.clone());
            self.identical_silent_outputs = 1;
        }
        if self.identical_silent_outputs >= self.required_identical_silent_outputs {
            self.confirmed_burst = Some(burst.clone());
        }
    }

    fn reset_for_audio(&mut self) {
        self.candidate_burst = None;
        self.confirmed_burst = None;
        self.identical_silent_outputs = 0;
        self.bypass_active = false;
    }
}

fn pcm_is_silent(pcm: &[i32]) -> bool {
    pcm.iter().all(|sample| *sample == 0)
}

fn queue_reused_silent_burst(
    burst_producer: &mut HeapProd<Iec61937BurstSlot>,
    control: &RealtimeControl,
    burst: &Iec61937BurstSlot,
    idle_poll: Duration,
) -> bool {
    let mut pending = burst.clone();
    loop {
        match burst_producer.try_push(pending) {
            Ok(()) => {
                update_max(
                    &control.counters.burst_high_water,
                    burst_producer.occupied_len() as u64,
                );
                return true;
            }
            Err(slot) => {
                pending = slot;
                control
                    .counters
                    .burst_queue_full_waits
                    .fetch_add(1, Ordering::Relaxed);
                if control.stop_requested.load(Ordering::Acquire) {
                    return false;
                }
                thread::sleep(idle_poll);
            }
        }
    }
}

fn queue_encoded_output(
    burst_producer: &mut HeapProd<Iec61937BurstSlot>,
    control: &RealtimeControl,
    encoded: &[u8],
    info: &crate::EncodedFrameInfo,
    frame_samples: usize,
    idle_poll: Duration,
    pending_inputs: &mut VecDeque<bool>,
    silence: &mut StreamingSilenceReuse,
) -> Result<(), String> {
    let frames = inspect_encoded_frames(control.codec, encoded)
        .map_err(|error| format!("persistent encoder emitted an invalid bitstream: {error}"))?;
    if frames.len() != info.frame_count
        || frames.len() != info.frame_sizes.len()
        || info.samples_per_frame != frame_samples
        || frames
            .iter()
            .zip(&info.frame_sizes)
            .any(|(frame, size)| frame.payload.len() != *size)
    {
        return Err("persistent encoder frame metadata does not match its bitstream".to_string());
    }
    if frames.len() != info.frame_count || pending_inputs.len() < frames.len() {
        return Err("persistent encoder output cannot be matched to submitted PCM".to_string());
    }
    for frame in frames {
        if frame.samples != frame_samples {
            return Err(format!(
                "encoded frame period {} does not match expected {frame_samples}",
                frame.samples
            ));
        }
        let burst = pack_iec61937_burst(control.codec, &frame.payload)
            .map_err(|error| format!("IEC 61937 packing failed: {error}"))?;
        validate_iec61937_burst(control.codec, &burst.bytes)
            .map_err(|error| format!("IEC 61937 validation failed: {error}"))?;
        let mut pending = Iec61937BurstSlot::from_burst(control.codec, &burst)
            .map_err(|error| error.to_string())?;
        let input_was_silent = pending_inputs
            .pop_front()
            .ok_or_else(|| "persistent encoder output exceeded submitted PCM".to_string())?;
        silence.observe_output(input_was_silent, &pending);
        loop {
            match burst_producer.try_push(pending) {
                Ok(()) => {
                    control
                        .counters
                        .encoded_frames
                        .fetch_add(1, Ordering::Relaxed);
                    update_max(
                        &control.counters.burst_high_water,
                        burst_producer.occupied_len() as u64,
                    );
                    break;
                }
                Err(slot) => {
                    pending = slot;
                    control
                        .counters
                        .burst_queue_full_waits
                        .fetch_add(1, Ordering::Relaxed);
                    if control.stop_requested.load(Ordering::Acquire) {
                        return Ok(());
                    }
                    thread::sleep(idle_poll);
                }
            }
        }
    }
    Ok(())
}

fn float_to_s32(sample: f32) -> i32 {
    if !sample.is_finite() {
        return 0;
    }
    (sample.clamp(-1.0, 1.0) as f64 * 2_147_483_648.0)
        .round()
        .clamp(i32::MIN as f64, i32::MAX as f64) as i32
}

fn update_max(target: &AtomicU64, candidate: u64) {
    let mut current = target.load(Ordering::Relaxed);
    while candidate > current {
        match target.compare_exchange_weak(current, candidate, Ordering::Relaxed, Ordering::Relaxed)
        {
            Ok(_) => break,
            Err(actual) => current = actual,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        probe_ffmpeg_encoders, EncodedFrameInfo, EncoderPcmFormat, FfmpegPersistentEncoder,
    };
    use std::collections::VecDeque;
    use std::sync::atomic::AtomicU64;
    use std::time::Instant;

    struct TestAc3Encoder;

    impl SurroundEncoder for TestAc3Encoder {
        fn codec(&self) -> EncodedAudioCodec {
            EncodedAudioCodec::Ac3
        }

        fn input_format(&self) -> EncoderPcmFormat {
            EncoderPcmFormat::default()
        }

        fn frame_samples(&self) -> usize {
            EncodedAudioCodec::Ac3.frame_samples()
        }

        fn encode(
            &mut self,
            pcm: &[i32],
            encoded: &mut Vec<u8>,
        ) -> Result<EncodedFrameInfo, EncodeError> {
            assert_eq!(
                pcm.len(),
                EncodedAudioCodec::Ac3.frame_samples() * ENCODED_CHANNELS
            );
            encoded.clear();
            encoded.resize(2_560, 0);
            encoded[0..2].copy_from_slice(&[0x0b, 0x77]);
            encoded[4] = 36;
            encoded[5] = 8 << 3;
            Ok(EncodedFrameInfo {
                frame_count: 1,
                frame_sizes: vec![encoded.len()],
                samples_per_frame: EncodedAudioCodec::Ac3.frame_samples(),
            })
        }
    }

    struct TestStreamingAc3Encoder {
        submitted_frames: Arc<AtomicU64>,
        pending: VecDeque<Vec<u8>>,
    }

    impl TestStreamingAc3Encoder {
        fn new(submitted_frames: Arc<AtomicU64>) -> Self {
            Self {
                submitted_frames,
                pending: VecDeque::new(),
            }
        }
    }

    fn test_ac3_frame(marker: u8) -> Vec<u8> {
        let mut encoded = vec![0_u8; 2_560];
        encoded[0..2].copy_from_slice(&[0x0b, 0x77]);
        encoded[4] = 36;
        encoded[5] = 8 << 3;
        encoded[128] = marker;
        encoded
    }

    impl StreamingSurroundEncoder for TestStreamingAc3Encoder {
        fn codec(&self) -> EncodedAudioCodec {
            EncodedAudioCodec::Ac3
        }

        fn input_format(&self) -> EncoderPcmFormat {
            EncoderPcmFormat::default()
        }

        fn frame_samples(&self) -> usize {
            EncodedAudioCodec::Ac3.frame_samples()
        }

        fn submit_pcm(&mut self, pcm: &[i32]) -> Result<(), EncodeError> {
            assert_eq!(
                pcm.len(),
                EncodedAudioCodec::Ac3.frame_samples() * ENCODED_CHANNELS
            );
            self.submitted_frames.fetch_add(1, Ordering::Relaxed);
            let marker = if pcm.iter().all(|sample| *sample == 0) {
                0x22
            } else {
                0x55
            };
            self.pending.push_back(test_ac3_frame(marker));
            Ok(())
        }

        fn try_receive(
            &mut self,
            encoded: &mut Vec<u8>,
        ) -> Result<Option<EncodedFrameInfo>, EncodeError> {
            let Some(frame) = self.pending.pop_front() else {
                return Ok(None);
            };
            let frame_size = frame.len();
            encoded.clear();
            encoded.extend_from_slice(&frame);
            Ok(Some(EncodedFrameInfo {
                frame_count: 1,
                frame_sizes: vec![frame_size],
                samples_per_frame: EncodedAudioCodec::Ac3.frame_samples(),
            }))
        }
    }

    #[test]
    fn streaming_silence_confirmation_requires_identical_zero_input_bursts_bits_ut() {
        let first = pack_iec61937_burst(EncodedAudioCodec::Ac3, &test_ac3_frame(0x22)).unwrap();
        let different = pack_iec61937_burst(EncodedAudioCodec::Ac3, &test_ac3_frame(0x23)).unwrap();
        let first = Iec61937BurstSlot::from_burst(EncodedAudioCodec::Ac3, &first).unwrap();
        let different = Iec61937BurstSlot::from_burst(EncodedAudioCodec::Ac3, &different).unwrap();
        let mut state = StreamingSilenceReuse::new(2);

        state.observe_output(true, &first);
        assert!(state.confirmed_burst.is_none());
        state.observe_output(true, &different);
        assert!(state.confirmed_burst.is_none());
        state.observe_output(true, &different);
        assert!(state.confirmed_burst.is_some());
        state.observe_output(false, &different);
        assert!(state.confirmed_burst.is_none());
        assert!(!state.bypass_active);
    }

    #[test]
    fn streaming_worker_reuses_silence_then_resumes_without_stale_inflight_frames_bits_ut() {
        let frame_samples = EncodedAudioCodec::Ac3.frame_samples();
        let config = RealtimeEncoderConfig {
            pcm_capacity_frames: frame_samples * 2,
            burst_capacity: 16,
            idle_poll_micros: 100,
        };
        let submitted = Arc::new(AtomicU64::new(0));
        let encoder = TestStreamingAc3Encoder::new(submitted.clone());
        let (mut writer, reader, worker) =
            spawn_streaming_realtime_encoder(Box::new(encoder), config).unwrap();
        let silence = vec![0.0_f32; frame_samples * ENCODED_CHANNELS];

        let deadline = Instant::now() + Duration::from_secs(2);
        while worker.diagnostics().silent_frames_skipped < 2 && Instant::now() < deadline {
            if writer.available_frames() >= frame_samples {
                assert_eq!(
                    writer.push_interleaved_f32(&silence),
                    PcmQueueWrite::Queued {
                        frames: frame_samples
                    }
                );
            }
            thread::sleep(Duration::from_millis(1));
        }
        let diagnostics = worker.diagnostics();
        assert!(diagnostics.silent_frames_skipped >= 2);
        assert!(diagnostics.silent_bursts_reused >= 2);
        assert!(diagnostics.silent_bypass_entries >= 1);
        assert_eq!(diagnostics.encoder_errors, 0);
        assert_eq!(
            reader.queued_bursts(),
            diagnostics.encoded_frames as usize + diagnostics.silent_bursts_reused as usize
        );

        let submitted_before_resume = submitted.load(Ordering::Relaxed);
        assert_eq!(
            writer.push_interleaved_f32(&silence),
            PcmQueueWrite::Queued {
                frames: frame_samples
            }
        );
        let deadline = Instant::now() + Duration::from_secs(1);
        while worker.diagnostics().silent_frames_skipped < 3 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(submitted.load(Ordering::Relaxed), submitted_before_resume);

        let audio = vec![0.25_f32; frame_samples * ENCODED_CHANNELS];
        assert_eq!(
            writer.push_interleaved_f32(&audio),
            PcmQueueWrite::Queued {
                frames: frame_samples
            }
        );
        let deadline = Instant::now() + Duration::from_secs(1);
        while submitted.load(Ordering::Relaxed) == submitted_before_resume
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(1));
        }
        assert!(submitted.load(Ordering::Relaxed) > submitted_before_resume);
        let diagnostics = worker.stop();
        assert_eq!(diagnostics.state, RealtimeEncoderState::Stopped);
        assert_eq!(diagnostics.encoder_errors, 0);
        assert_eq!(
            diagnostics.pcm_frames_consumed,
            diagnostics.encoded_frames * frame_samples as u64
                + diagnostics.silent_frames_skipped * frame_samples as u64
        );
    }

    #[test]
    fn pcm_queue_write_is_all_or_nothing_bits_ut() {
        let control = Arc::new(RealtimeControl::new(EncodedAudioCodec::Ac3));
        let (producer, _consumer) = HeapRb::<i32>::new(ENCODED_CHANNELS * 2).split();
        let mut writer = RealtimePcmQueueWriter::new(producer, control, false);
        assert_eq!(
            writer.push_interleaved_f32(&[0.25; ENCODED_CHANNELS * 2]),
            PcmQueueWrite::Queued { frames: 2 }
        );
        assert_eq!(
            writer.push_interleaved_f32(&[0.5; ENCODED_CHANNELS]),
            PcmQueueWrite::DroppedFull { frames: 1 }
        );
        assert_eq!(
            writer.push_interleaved_f32(&[0.0; ENCODED_CHANNELS - 1]),
            PcmQueueWrite::InvalidLayout
        );
        writer.control.stop_requested.store(true, Ordering::Release);
        assert_eq!(
            writer.push_interleaved_f32(&[0.0; ENCODED_CHANNELS]),
            PcmQueueWrite::RejectedStopped { frames: 1 }
        );
    }

    #[test]
    fn realtime_encoders_keep_startup_fade_disabled_by_default_bits_ut() {
        let config = RealtimeEncoderConfig {
            pcm_capacity_frames: EncodedAudioCodec::Ac3.frame_samples() * 2,
            burst_capacity: 4,
            idle_poll_micros: 100,
        };
        let (writer, _reader, worker) =
            spawn_realtime_encoder(Box::new(TestAc3Encoder), config).unwrap();
        assert!(writer.fade_in.is_none());
        worker.stop();

        let submitted = Arc::new(AtomicU64::new(0));
        let (writer, _reader, worker) = spawn_streaming_realtime_encoder(
            Box::new(TestStreamingAc3Encoder::new(submitted.clone())),
            config,
        )
        .unwrap();
        assert!(writer.fade_in.is_none());
        worker.stop();

        let (writer, _reader, worker) =
            spawn_realtime_encoder_with_fade(Box::new(TestAc3Encoder), config, true).unwrap();
        assert!(writer.fade_in.is_some());
        worker.stop();

        let (writer, _reader, worker) = spawn_streaming_realtime_encoder_with_fade(
            Box::new(TestStreamingAc3Encoder::new(submitted)),
            config,
            true,
        )
        .unwrap();
        assert!(writer.fade_in.is_some());
        worker.stop();
    }

    #[test]
    fn hdmi_upmix_fade_waits_for_first_audible_frame_and_reaches_unity_in_six_seconds_bits_ut() {
        assert_eq!(HDMI_UPMIX_FADE_IN_FRAMES, 288_000);
        let mut fade = HdmiUpmixFadeIn::new();
        let silence = [0.0_f32; ENCODED_CHANNELS];
        for _ in 0..4_800 {
            assert_eq!(fade.gain_for_frame(&silence), 1.0);
        }
        let inaudible = [1e-12_f32; ENCODED_CHANNELS];
        assert_eq!(fade.gain_for_frame(&inaudible), 1.0);
        assert!(!fade.started);

        let audible = [0.5_f32; ENCODED_CHANNELS];
        assert_eq!(fade.gain_for_frame(&audible), 0.0);
        assert!(fade.started);
        assert_eq!(fade.elapsed_frames, 1);
        for index in 1..HDMI_UPMIX_FADE_IN_FRAMES {
            let gain = fade.gain_for_frame(&audible);
            let position = index as f32 / HDMI_UPMIX_FADE_IN_FRAMES as f32;
            let expected = position * position * (3.0 - 2.0 * position);
            assert!(
                (gain - expected).abs() < 1e-6,
                "frame {index}: gain {gain} != {expected}"
            );
            if index == HDMI_UPMIX_FADE_IN_FRAMES / 2 {
                assert!((gain - 0.5).abs() < 1e-6);
            }
        }
        assert_eq!(fade.elapsed_frames, HDMI_UPMIX_FADE_IN_FRAMES);
        assert_eq!(fade.gain_for_frame(&audible), 1.0);
        assert_eq!(fade.gain_for_frame(&silence), 1.0);
    }

    #[test]
    fn live_cue_uses_the_existing_queue_after_fade_and_clears_on_silence() {
        let control = Arc::new(RealtimeControl::new(EncodedAudioCodec::DtsCore));
        let (producer, mut consumer) = HeapRb::<i32>::new(512 * ENCODED_CHANNELS).split();
        let mut writer = RealtimePcmQueueWriter::new(producer, control.clone(), true);
        let silent = [0.0; 512 * ENCODED_CHANNELS];
        let mut output = [0; 512 * ENCODED_CHANNELS];
        assert!(control.feedback.request(4));
        assert!(!control.feedback.request(5));
        for block in 0..60 {
            assert_eq!(writer.push_interleaved_f32(&silent), PcmQueueWrite::Queued { frames: 512 });
            assert_eq!(consumer.pop_slice(&mut output), output.len());
            let peaks = control.feedback.take_peaks();
            for frame in output.chunks_exact(6) {
                assert!(frame.iter().enumerate().all(|(i, v)| i == 4 || *v == 0));
            }
            if block == 1 {
                assert!(peaks[4] > 0.007);
                assert!(output.iter().any(|v| *v != 0));
            }
            if block >= 57 {
                assert_eq!(peaks, [0.; 6]);
                assert!(output.iter().all(|v| *v == 0));
            }
        }
        assert!(!writer.fade_in.as_ref().unwrap().started);
        assert!(!control.feedback.pending());
    }

    #[test]
    fn hdmi_upmix_pcm_writer_fades_before_encoding_bits_ut() {
        fn push_and_drain(
            writer: &mut RealtimePcmQueueWriter,
            consumer: &mut HeapCons<i32>,
            samples: &[f32],
        ) {
            let frames = samples.len() / ENCODED_CHANNELS;
            assert_eq!(
                writer.push_interleaved_f32(samples),
                PcmQueueWrite::Queued { frames }
            );
            let mut drained = vec![0_i32; samples.len()];
            assert_eq!(consumer.pop_slice(&mut drained), samples.len());
        }

        let control = Arc::new(RealtimeControl::new(EncodedAudioCodec::Ac3));
        let (producer, mut consumer) = HeapRb::<i32>::new(2_048 * ENCODED_CHANNELS).split();
        let mut writer = RealtimePcmQueueWriter::new(producer, control, true);
        let silence = [0.0_f32; ENCODED_CHANNELS];
        let audible = [0.8_f32; ENCODED_CHANNELS];

        push_and_drain(&mut writer, &mut consumer, &silence);
        assert!(!writer.fade_in.as_ref().unwrap().started);

        assert_eq!(
            writer.push_interleaved_f32(&audible),
            PcmQueueWrite::Queued { frames: 1 }
        );
        let mut first = [1_i32; ENCODED_CHANNELS];
        assert_eq!(consumer.pop_slice(&mut first), ENCODED_CHANNELS);
        assert!(first.iter().all(|sample| *sample == 0));
        assert_eq!(writer.fade_in.as_ref().unwrap().elapsed_frames, 1);

        let chunk_frames = 1_024;
        let chunk = vec![0.8_f32; chunk_frames * ENCODED_CHANNELS];
        let mut remaining = HDMI_UPMIX_FADE_IN_FRAMES / 2 - 1;
        while remaining > 0 {
            let count = remaining.min(chunk_frames);
            push_and_drain(
                &mut writer,
                &mut consumer,
                &chunk[..count * ENCODED_CHANNELS],
            );
            remaining -= count;
        }

        assert_eq!(
            writer.fade_in.as_ref().unwrap().elapsed_frames,
            HDMI_UPMIX_FADE_IN_FRAMES / 2
        );
        assert_eq!(
            writer.push_interleaved_f32(&audible),
            PcmQueueWrite::Queued { frames: 1 }
        );
        let mut midpoint = [0_i32; ENCODED_CHANNELS];
        assert_eq!(consumer.pop_slice(&mut midpoint), ENCODED_CHANNELS);
        let expected_midpoint = float_to_s32(0.8 * 0.5);
        assert!(midpoint.iter().all(|sample| *sample == expected_midpoint));

        let mut remaining = HDMI_UPMIX_FADE_IN_FRAMES - (HDMI_UPMIX_FADE_IN_FRAMES / 2 + 1);
        while remaining > 0 {
            let count = remaining.min(chunk_frames);
            push_and_drain(
                &mut writer,
                &mut consumer,
                &chunk[..count * ENCODED_CHANNELS],
            );
            remaining -= count;
        }
        assert_eq!(
            writer.fade_in.as_ref().unwrap().elapsed_frames,
            HDMI_UPMIX_FADE_IN_FRAMES
        );
        assert_eq!(
            writer.push_interleaved_f32(&audible),
            PcmQueueWrite::Queued { frames: 1 }
        );
        let mut full = [0_i32; ENCODED_CHANNELS];
        assert_eq!(consumer.pop_slice(&mut full), ENCODED_CHANNELS);
        let expected_full = float_to_s32(0.8);
        assert!(full.iter().all(|sample| *sample == expected_full));
    }

    #[test]
    fn hdmi_upmix_fade_state_does_not_advance_when_pcm_queue_drops_bits_ut() {
        let control = Arc::new(RealtimeControl::new(EncodedAudioCodec::Ac3));
        let (producer, mut consumer) = HeapRb::<i32>::new(ENCODED_CHANNELS).split();
        let mut writer = RealtimePcmQueueWriter::new(producer, control, true);
        let audible = [0.8_f32; ENCODED_CHANNELS];

        assert_eq!(
            writer.push_interleaved_f32(&audible),
            PcmQueueWrite::Queued { frames: 1 }
        );
        assert_eq!(
            writer.push_interleaved_f32(&audible),
            PcmQueueWrite::DroppedFull { frames: 1 }
        );
        assert_eq!(writer.fade_in.as_ref().unwrap().elapsed_frames, 1);

        let mut drained = [0_i32; ENCODED_CHANNELS];
        assert_eq!(consumer.pop_slice(&mut drained), ENCODED_CHANNELS);
        assert_eq!(
            writer.push_interleaved_f32(&audible),
            PcmQueueWrite::Queued { frames: 1 }
        );
        assert_eq!(writer.fade_in.as_ref().unwrap().elapsed_frames, 2);
    }

    #[test]
    fn pcm_writer_without_startup_fade_keeps_full_gain_immediately_bits_ut() {
        let control = Arc::new(RealtimeControl::new(EncodedAudioCodec::Ac3));
        let (producer, mut consumer) = HeapRb::<i32>::new(ENCODED_CHANNELS).split();
        let mut writer = RealtimePcmQueueWriter::new(producer, control, false);
        assert!(writer.fade_in.is_none());

        let audible = [0.8_f32; ENCODED_CHANNELS];
        assert_eq!(
            writer.push_interleaved_f32(&audible),
            PcmQueueWrite::Queued { frames: 1 }
        );
        let mut output = [0_i32; ENCODED_CHANNELS];
        assert_eq!(consumer.pop_slice(&mut output), ENCODED_CHANNELS);
        let expected = float_to_s32(0.8);
        assert!(output.iter().all(|sample| *sample == expected));
    }

    #[test]
    fn empty_burst_queue_emits_complete_pause_bursts_bits_ut() {
        let control = Arc::new(RealtimeControl::new(EncodedAudioCodec::Ac3));
        let (_producer, consumer) = HeapRb::<Iec61937BurstSlot>::new(2).split();
        let mut reader = Iec61937BurstQueueReader::new(consumer, control).unwrap();
        let mut carrier = [0_u8; 24];
        let report = reader.fill_carrier(&mut carrier).unwrap();
        assert_eq!(report.pause_bursts_completed, 2);
        assert_eq!(report.pause_bytes, carrier.len());
        assert_eq!(&carrier[..12], &carrier[12..]);
        assert_eq!(
            &carrier[..8],
            &[0x72, 0xf8, 0x1f, 0x4e, 0x03, 0x00, 0x00, 0x00]
        );
    }

    #[test]
    fn eac3_pause_burst_uses_four_carrier_frames_bits_ut() {
        let control = Arc::new(RealtimeControl::new(EncodedAudioCodec::Eac3));
        let (_producer, consumer) = HeapRb::<Iec61937BurstSlot>::new(2).split();
        let mut reader = Iec61937BurstQueueReader::new(consumer, control).unwrap();
        let mut carrier = [0_u8; 32];
        let report = reader.fill_carrier(&mut carrier).unwrap();
        assert_eq!(report.pause_bursts_completed, 2);
        assert_eq!(&carrier[..16], &carrier[16..]);
    }

    #[test]
    fn encoder_thread_moves_exact_pcm_frames_to_burst_ring_bits_ut() {
        let config = RealtimeEncoderConfig {
            pcm_capacity_frames: EncodedAudioCodec::Ac3.frame_samples() * 2,
            burst_capacity: 4,
            idle_poll_micros: 100,
        };
        let (mut writer, mut reader, worker) =
            spawn_realtime_encoder(Box::new(TestAc3Encoder), config).unwrap();
        let samples = vec![0.1_f32; EncodedAudioCodec::Ac3.frame_samples() * ENCODED_CHANNELS];
        assert_eq!(
            writer.push_interleaved_f32(&samples),
            PcmQueueWrite::Queued {
                frames: EncodedAudioCodec::Ac3.frame_samples()
            }
        );
        let deadline = Instant::now() + Duration::from_secs(1);
        while worker.diagnostics().encoded_frames == 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(worker.diagnostics().encoded_frames, 1);

        let mut carrier = vec![0_u8; EncodedAudioCodec::Ac3.frame_samples() * 4];
        let report = reader.fill_carrier(&mut carrier).unwrap();
        assert_eq!(report.audio_bytes, carrier.len());
        assert_eq!(report.pause_bytes, 0);
        validate_iec61937_burst(EncodedAudioCodec::Ac3, &carrier).unwrap();

        let diagnostics = worker.stop();
        assert_eq!(diagnostics.state, RealtimeEncoderState::Stopped);
        assert_eq!(
            diagnostics.pcm_frames_consumed,
            EncodedAudioCodec::Ac3.frame_samples() as u64
        );
    }

    #[test]
    fn persistent_encoder_reaches_real_burst_prefill_watermark_bits_ut() {
        let availability = probe_ffmpeg_encoders();
        for codec in [
            EncodedAudioCodec::Ac3,
            EncodedAudioCodec::Eac3,
            EncodedAudioCodec::DtsCore,
        ] {
            let available = match codec {
                EncodedAudioCodec::Ac3 => availability.ac3_available,
                EncodedAudioCodec::Eac3 => availability.eac3_available,
                EncodedAudioCodec::DtsCore => availability.dts_core_available,
            };
            if !available {
                continue;
            }
            let encoder = FfmpegPersistentEncoder::discover(codec).unwrap();
            let (mut writer, reader, worker) = spawn_streaming_realtime_encoder(
                Box::new(encoder),
                RealtimeEncoderConfig::for_codec(codec),
            )
            .unwrap();
            let (submitted_frames, target_bursts) = match codec {
                EncodedAudioCodec::Ac3 => (16, 2),
                EncodedAudioCodec::Eac3 => (16, 2),
                EncodedAudioCodec::DtsCore => (24, 6),
            };
            let pcm_frames = submitted_frames * codec.frame_samples();
            let samples = vec![0.0_f32; pcm_frames * ENCODED_CHANNELS];
            assert_eq!(
                writer.push_interleaved_f32(&samples),
                PcmQueueWrite::Queued { frames: pcm_frames }
            );
            let deadline = Instant::now() + Duration::from_secs(5);
            while reader.queued_bursts() < target_bursts && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(2));
            }
            assert!(
                reader.queued_bursts() >= target_bursts,
                "{} prefill only reached {}/{} bursts",
                codec.display_name(),
                reader.queued_bursts(),
                target_bursts
            );
            let diagnostics = worker.stop();
            assert_eq!(diagnostics.state, RealtimeEncoderState::Stopped);
            assert_eq!(diagnostics.encoder_errors, 0);
        }
    }

    #[test]
    fn realtime_config_buffers_every_codec_for_two_seconds_bits_ut() {
        for codec in [
            EncodedAudioCodec::Ac3,
            EncodedAudioCodec::Eac3,
            EncodedAudioCodec::DtsCore,
        ] {
            let config = RealtimeEncoderConfig::for_codec(codec);
            let buffered_frames = config.burst_capacity * codec.frame_samples();
            assert!(
                buffered_frames >= ENCODED_SAMPLE_RATE as usize * DEFAULT_BURST_BUFFER_SECONDS,
                "{} burst buffer only covers {:.3} seconds",
                codec.display_name(),
                buffered_frames as f64 / ENCODED_SAMPLE_RATE as f64
            );
            assert!(
                buffered_frames
                    < ENCODED_SAMPLE_RATE as usize * DEFAULT_BURST_BUFFER_SECONDS
                        + codec.frame_samples()
            );
        }
    }
}
