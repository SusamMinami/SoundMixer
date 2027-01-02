#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio_output;
mod audition;
mod auth;
mod calibration;
mod diagnostic_log;
mod encoded_audio;
mod hdmi_capture;
#[cfg(target_os = "macos")]
mod local_ipc;
#[cfg(target_os = "macos")]
mod control;
#[cfg(target_os = "macos")]
use control::ipc_dispatch;
mod local_pairing;
#[cfg(target_os = "macos")]
mod macos_process_tap;
mod measurement_store;
mod microphone;
mod platform;
mod profile_store;
mod system_eq;
mod speaker_test_policy;

use audio_output::{
    list_output_devices, play_calibration_noise, play_channel_verification_tone,
    play_distance_test as play_distance_probe, play_mono_sweep, play_room_scan_noise,
    play_stereo_sweep, AudioOutputDevice,
};
use auth::{
    AccountPlan, AuthCapabilities, AuthClientConfig, AuthService, AuthStatus, PaymentOrder,
    PaymentProvider, SocialLoginCheck, SocialLoginStart, SocialProvider,
};
use calibration::{
    analyze_subwoofer_integration as analyze_subwoofer_response, estimate_subwoofer_crossover,
    CalibrationRequest, CalibrationResult, CalibrationSession, ChannelLayout,
    DistanceCompensationResult, ListeningMode, MeasurementChannel, MeasurementPoint,
    NoiseProfileSummary, SubwooferIntegrationResult, VerificationChannelResult,
};
use encoded_audio::{
    probe_encoded_audio_capabilities, EncodedAudioCapabilities, EncodedReceiverObservation,
    EncodedReceiverTestArm, EncodedReceiverTestController, EncodedReceiverTestReport,
    EncodedStreamingController, EncodedStreamingPhase, EncodedStreamingStatus,
};
use encoded_audio_core::{
    probe_ffmpeg_encoders, run_encoder_self_test, EncodedAudioCodec, EncodedAudioSelfTestResult,
    FfmpegPrototypeAvailability,
};
use local_pairing::{LocalPairingServer, ServerInfo as LocalServerInfo};
use measurement_store::{
    FailedMeasurementInfo, MeasurementSessionContext, MeasurementStore, RawRecordingInfo,
    RawRecordingKind,
};
use microphone::{
    list_input_devices, parse_calibration_file, AudioInputDevice, MicrophoneCalibrationProfile,
};
use platform::{current_platform_capabilities, PlatformCapabilities};
use profile_store::{
    GraphicEqBand, ProfileStore, SaveProfileRequest, SavedProfile, SavedProfileSummary,
};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(all(debug_assertions, target_os = "macos"))]
use std::time::Duration;
#[cfg(all(debug_assertions, target_os = "macos"))]
use system_eq::EqRealtimeDiagnostics;
use system_eq::{
    create_system_eq_backend, open_equalizer_apo_device_selector, EqBackendStatus, EqProfile,
    SystemEqBackend,
};
use speaker_test_policy::TestMode;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State};
use tokio::sync::Mutex;

struct AppState {
    auth: AuthService,
    calibration: Mutex<Option<CalibrationSession>>,
    correction: Mutex<Option<CalibrationResult>>,
    user_eq: Mutex<Vec<GraphicEqBand>>,
    runtime_profile_name: Mutex<String>,
    eq_backend: Box<dyn SystemEqBackend>,
    measurement_store: MeasurementStore,
    profiles: ProfileStore,
    local_pairing: Result<LocalPairingServer, String>,
    hdmi_operation: Arc<Mutex<()>>,
    #[cfg(target_os = "macos")]
    tone_status: std::sync::Mutex<serde_json::Value>,
    encoded_receiver_test: EncodedReceiverTestController,
    encoded_streaming: EncodedStreamingController,
}

// Share the existing HDMI operation gate with all PCM signal tests. Move the
// owned guard into spawn_blocking so a cancelled IPC request cannot release it
// early while an audio callback is still running.
fn acquire_audio_operation(state: &AppState) -> Result<tokio::sync::OwnedMutexGuard<()>, String> {
    state.hdmi_operation.clone().try_lock_owned()
        .map_err(|_| speaker_test_policy::AUDIO_BUSY.to_string())
}

async fn begin_pcm_test(
    state: &AppState,
    device_id: Option<String>,
    mode: TestMode,
    operation: &mut diagnostic_log::Operation,
) -> Result<(tokio::sync::OwnedMutexGuard<()>, String), String> {
    operation.stage("audio_operation_gate");
    let guard = acquire_audio_operation(state).map_err(|error| {
        operation.refused();
        error
    })?;
    // Keep the same controller-phase check while the audio operation guard is
    // held; the lightweight snapshot avoids hardware polling and logs refusals.
    let (phase, codec) = state.encoded_streaming.diagnostic_mode();
    operation.mode_snapshot(diagnostic_log::Details {
        encoded_phase: Some(encoded_phase_label(phase)),
        encoded_codec: codec.map(EncodedAudioCodec::display_name),
        selected_device: diagnostic_log::device_alias(device_id.as_deref()),
        ..Default::default()
    });
    operation.stage(if phase == EncodedStreamingPhase::Idle {
        "explicit_output_device"
    } else {
        "encoded_stream_not_idle"
    });
    let device_id = speaker_test_policy::require_pcm_test_target(
        phase == EncodedStreamingPhase::Idle,
        device_id,
    ).map_err(|error| {
        operation.refused();
        error
    })?;
    operation.stage("managed_eq_safety_policy");
    log_test_eq_snapshot(operation, state, Some(&device_id)).await;
    state.eq_backend.validate_speaker_test(&device_id, mode).map_err(|error| {
        operation.refused();
        error
    })?;
    operation.stage("prepared");
    Ok((guard, device_id))
}

#[derive(Debug, Clone, Serialize)]
struct ServerInfo {
    transport: String,
    secure_mobile_url: Option<String>,
    local_api_url: Option<String>,
    local_ca_url: Option<String>,
    lan_address: Option<String>,
    local_error: Option<String>,
    cloud_mobile_url: String,
    cloud_api_url: String,
}

#[derive(Debug, Clone, Serialize)]
struct MeasurementSessionInfo {
    id: String,
    sample_rate: u32,
    sweep_duration_seconds: f32,
    channels: Vec<MeasurementChannel>,
    listening_mode: ListeningMode,
    measurement_points: Vec<MeasurementPoint>,
    raw_directory: String,
}

#[derive(Debug, Clone, Serialize)]
struct MeasurementRecoveryInfo {
    session: MeasurementSessionInfo,
    context: MeasurementSessionContext,
    updated_at: u64,
    measurements: BTreeMap<u32, dsp_core::MeasurementResult>,
    failed_measurements: Vec<FailedMeasurementInfo>,
    raw_recordings: Vec<RawRecordingInfo>,
    raw_directory: String,
    noise_profile: Option<NoiseProfileSummary>,
    distance_compensation: Option<DistanceCompensationResult>,
}

#[derive(Debug, Clone, Serialize)]
struct UpmixPreview {
    output_frames: usize,
    latency_samples: usize,
    channel_rms_db: Vec<f32>,
    downmix_error_db: f32,
}

#[derive(Debug, Clone, Serialize)]
struct DistanceTestInfo {
    duration_seconds: f32,
    channel_count: usize,
    repeats: usize,
}

fn measurement_session_info(
    session: &CalibrationSession,
    store: &MeasurementStore,
) -> Result<MeasurementSessionInfo, String> {
    Ok(MeasurementSessionInfo {
        id: session.id.clone(),
        sample_rate: session.sweep.sample_rate,
        sweep_duration_seconds: session.sweep.duration_seconds,
        channels: session.channels.clone(),
        listening_mode: session.listening_mode,
        measurement_points: session.measurement_points.clone(),
        raw_directory: store.session_directory_path(&session.id)?,
    })
}

#[tauri::command]
fn get_server_info(state: State<'_, Arc<AppState>>) -> ServerInfo {
    let local = state
        .local_pairing
        .as_ref()
        .ok()
        .map(LocalPairingServer::info);
    let cloud_mobile_url = configured_url(
        "TUNING_EXPERT_MOBILE_URL",
        option_env!("TUNING_EXPERT_MOBILE_URL"),
        "https://mobile.samluo.top",
    );
    let cloud_api_url = configured_url(
        "TUNING_EXPERT_SIGNALING_URL",
        option_env!("TUNING_EXPERT_SIGNALING_URL"),
        &cloud_mobile_url,
    );
    ServerInfo {
        transport: "webrtc-datachannel".to_string(),
        secure_mobile_url: local
            .as_ref()
            .map(|info: &LocalServerInfo| info.secure_mobile_url.clone()),
        local_api_url: local.as_ref().map(|info| info.local_api_url.clone()),
        local_ca_url: local.as_ref().map(|info| info.local_ca_url.clone()),
        lan_address: local.as_ref().map(|info| info.lan_address.clone()),
        local_error: state.local_pairing.as_ref().err().cloned(),
        cloud_mobile_url,
        cloud_api_url,
    }
}

fn configured_url(name: &str, compiled: Option<&str>, fallback: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            compiled
                .map(str::to_string)
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_else(|| fallback.to_string())
        .trim_end_matches('/')
        .to_string()
}

#[tauri::command]
fn get_platform_capabilities() -> PlatformCapabilities {
    current_platform_capabilities()
}

#[tauri::command]
fn get_output_devices() -> Result<Vec<AudioOutputDevice>, String> {
    let operation = diagnostic_log::Operation::begin(
        "get_output_devices",
        Default::default(),
    );
    let result: Result<Vec<AudioOutputDevice>, String> = list_output_devices();
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
fn get_encoded_audio_capabilities(
    output_device_id: Option<String>,
) -> Result<EncodedAudioCapabilities, String> {
    let operation = diagnostic_log::Operation::begin(
        "get_encoded_audio_capabilities",
        diagnostic_log::Details {
            selected_device: diagnostic_log::device_alias(output_device_id.as_deref()),
            ..Default::default()
        },
    );
    let result: Result<EncodedAudioCapabilities, String> = probe_encoded_audio_capabilities(output_device_id.as_deref());
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn probe_encoded_audio_encoders() -> Result<FfmpegPrototypeAvailability, String> {
    tokio::task::spawn_blocking(probe_ffmpeg_encoders)
        .await
        .map_err(|error| format!("FFmpeg 能力探测任务失败: {error}"))
}

#[tauri::command]
async fn run_encoded_audio_self_test(
    codec: EncodedAudioCodec,
) -> Result<EncodedAudioSelfTestResult, String> {
    let operation = diagnostic_log::Operation::begin(
        "run_encoded_audio_self_test",
        diagnostic_log::Details {
            codec: Some(codec.display_name()),
            ..Default::default()
        },
    );
    let result: Result<EncodedAudioSelfTestResult, String> = tokio::task::spawn_blocking(move || run_encoder_self_test(codec))
        .await
        .map_err(|error| format!("编码自检任务失败: {error}"))?
        .map_err(|error| error.to_string());
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
fn arm_encoded_receiver_test(
    state: State<'_, Arc<AppState>>,
    output_device_id: String,
    codec: EncodedAudioCodec,
    sweep_mode: Option<bool>,
) -> Result<EncodedReceiverTestArm, String> {
    let operation = diagnostic_log::Operation::begin(
        "arm_encoded_receiver_test",
        diagnostic_log::Details {
            selected_device: diagnostic_log::device_alias(Some(&output_device_id)),
            codec: Some(codec.display_name()),
            route: Some(if sweep_mode.unwrap_or(false) { "encoded_five_slot_sweep" } else { "encoded_six_slot_sequence" }),
            expected_channels: Some(if sweep_mode.unwrap_or(false) { 5 } else { 6 }),
            ..Default::default()
        },
    );
    let result: Result<EncodedReceiverTestArm, String> = state
        .encoded_receiver_test
        .arm_with_mode(output_device_id, codec, sweep_mode.unwrap_or(false));
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn run_encoded_receiver_test(
    state: State<'_, Arc<AppState>>,
    token: String,
    safety_confirmed: bool,
) -> Result<EncodedReceiverTestReport, String> {
    let mut operation = diagnostic_log::Operation::begin(
        "run_encoded_receiver_test",
        diagnostic_log::Details { safety_confirmed: Some(safety_confirmed), ..Default::default() },
    );
    let state = state.inner().clone();
    operation.stage("audio_operation_gate");
    let guard = state.hdmi_operation.clone().try_lock_owned().map_err(|_| {
        operation.refused();
        "HDMI 正忙"
    })?;
    let (phase, codec) = state.encoded_streaming.diagnostic_mode();
    operation.mode_snapshot(diagnostic_log::Details {
        encoded_phase: Some(encoded_phase_label(phase)),
        encoded_codec: codec.map(EncodedAudioCodec::display_name),
        ..Default::default()
    });
    if phase != EncodedStreamingPhase::Idle {
        operation.stage("encoded_stream_not_idle");
        operation.refused();
        return Err("请先停止上混".into());
    }
    operation.stage("receiver_test_task");
    let result: Result<EncodedReceiverTestReport, String> = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        state.encoded_receiver_test.play(token, safety_confirmed)
    })
        .await
        .map_err(|error| format!("功放锁定测试任务失败: {error}"))?;
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn run_encoded_receiver_tone_test(
    state: State<'_, Arc<AppState>>,
    token: String,
    safety_confirmed: bool,
    channel: usize,
    duration: u32,
    frequency: u32,
    level: i32,
) -> Result<EncodedReceiverTestReport, String> {
    let mut operation = diagnostic_log::Operation::begin(
        "run_encoded_receiver_tone_test",
        diagnostic_log::Details {
            codec: Some("AC-3"),
            route: Some("encoded_single_slot"),
            channel: Some(channel),
            expected_channels: Some(6),
            safety_confirmed: Some(safety_confirmed),
            ..Default::default()
        },
    );
    let state = state.inner().clone();
    operation.stage("audio_operation_gate");
    let guard = state.hdmi_operation.clone().try_lock_owned().map_err(|_| {
        operation.refused();
        "HDMI 正忙"
    })?;
    let (phase, codec) = state.encoded_streaming.diagnostic_mode();
    operation.mode_snapshot(diagnostic_log::Details {
        encoded_phase: Some(encoded_phase_label(phase)),
        encoded_codec: codec.map(EncodedAudioCodec::display_name),
        ..Default::default()
    });
    if phase != EncodedStreamingPhase::Idle {
        operation.stage("encoded_stream_not_idle");
        operation.refused();
        return Err("请先停止上混".into());
    }
    operation.stage("receiver_tone_test_task");
    let result: Result<EncodedReceiverTestReport, String> = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        state.encoded_receiver_test.play_with_tone(
            token,
            safety_confirmed,
            Some((channel, duration, frequency, level)),
        )
    })
    .await
    .map_err(|error| format!("独立声道试听任务失败: {error}"))?;
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn record_encoded_receiver_observation(
    state: State<'_, Arc<AppState>>,
    test_id: String,
    receiver_locked: bool,
    observed_format: Option<String>,
) -> Result<EncodedReceiverObservation, String> {
    let operation = diagnostic_log::Operation::begin(
        "record_encoded_receiver_observation",
        diagnostic_log::Details {
            receiver_locked: Some(receiver_locked),
            ..Default::default()
        },
    );
    let state = state.inner().clone();
    let result: Result<EncodedReceiverObservation, String> = tokio::task::spawn_blocking(move || {
        state
            .encoded_receiver_test
            .record_observation(test_id, receiver_locked, observed_format)
    })
    .await
    .map_err(|error| format!("保存功放锁定测试结果失败: {error}"))?;
    operation.finish(result.is_ok());
    result
}

fn encoded_phase_label(phase: EncodedStreamingPhase) -> &'static str {
    match phase {
        EncodedStreamingPhase::Idle => "idle",
        EncodedStreamingPhase::Priming => "priming",
        EncodedStreamingPhase::Streaming => "streaming",
        EncodedStreamingPhase::RecoveringUnderrun => "recovering_underrun",
        EncodedStreamingPhase::RestoringPcm => "restoring_pcm",
        EncodedStreamingPhase::Faulted => "faulted",
    }
}

async fn active_feedback(
    state: &AppState,
    device: &str,
) -> Option<Arc<encoded_audio_core::feedback::PlaybackFeedback>> {
    if let Some(feedback) = state.encoded_streaming.feedback(device) {
        return Some(feedback);
    }
    state.eq_backend.upmix_feedback(device).await
}

#[tauri::command]
async fn read_upmix_levels(state: State<'_, Arc<AppState>>, device: String) -> Result<[f32; 6], String> {
    Ok(active_feedback(&state, &device).await.map_or([0.; 6], |f| f.take_peaks()))
}

#[tauri::command]
async fn audition_upmix_channel(
    state: State<'_, Arc<AppState>>,
    device: String,
    channel: usize,
) -> Result<(), String> {
    let feedback = active_feedback(&state, &device).await.ok_or("当前设备的上混尚未就绪")?;
    if !feedback.request(channel) {
        return Err("此声道不可用或前一次试听仍在等待".into());
    }
    // Do not leave a cue queued for the next video if the capture clock stops.
    for _ in 0..25 {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        if !feedback.pending() {
            return Ok(());
        }
    }
    if feedback.cancel_pending() {
        return Err("没有收到音频帧，已取消短音。请恢复播放后重试。".into());
    }
    Ok(())
}

#[tauri::command]
fn get_encoded_streaming_status(state: State<'_, Arc<AppState>>) -> EncodedStreamingStatus {
    let status = state.encoded_streaming.status();
    diagnostic_log::record_encoded_mode(
        encoded_phase_label(status.phase),
        status.codec.map(EncodedAudioCodec::display_name),
    );
    status
}

#[tauri::command]
async fn start_pcm_upmix(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: Option<String>,
    output_device_id: String,
    upmix_config: dsp_core::UpmixConfig,
) -> Result<EqBackendStatus, String> {
    let operation = diagnostic_log::Operation::begin(
        "start_pcm_upmix",
        diagnostic_log::Details {
            selected_device: diagnostic_log::device_alias(Some(&output_device_id)),
            ..Default::default()
        },
    );
    state.auth.require_pro().await?;
    let _operation = acquire_audio_operation(&state)?;
    match state.encoded_streaming.status().phase {
        EncodedStreamingPhase::Idle => {}
        EncodedStreamingPhase::Faulted => {
            return Err("HDMI 源码输出处于故障状态，请先执行“恢复 PCM”".to_string());
        }
        _ => return Err("HDMI 源码上混正在运行或切换，不能同时启动 PCM 上混".to_string()),
    }
    let (profile, correction, user_eq, runtime_name) =
        if let Some(profile_id) = profile_id.as_deref() {
            let saved = state.profiles.load(profile_id)?;
            if !matches!(saved.correction.channel_results.len(), 4 | 6) {
                return Err("叠加校正的上混方案必须包含四声道或六声道".to_string());
            }
            let correction = saved.correction.clone();
            let user_eq = saved.user_eq.clone();
            let runtime_name = saved.name.clone();
            let profile = eq_profile(
                saved.name,
                output_device_id.clone(),
                &correction,
                saved.channel_names,
                Some(upmix_config),
                &user_eq,
            )?;
            (profile, Some(correction), user_eq, runtime_name)
        } else {
            let output = list_output_devices()?
                .into_iter()
                .find(|output| output.id == output_device_id)
                .ok_or_else(|| "找不到所选上混输出设备".to_string())?;
            let channel_count = usize::from(output.channels);
            if !matches!(channel_count, 4 | 6) {
                return Err("纯 PCM 上混需要输出设备当前公开 4 或 6 个声道".to_string());
            }
            (
                neutral_upmix_profile(
                    "纯上混".to_string(),
                    output_device_id.clone(),
                    channel_count,
                    upmix_config,
                ),
                None,
                Vec::new(),
                "纯上混".to_string(),
            )
        };
    state.eq_backend.apply_upmix(&profile).await?;
    *state.correction.lock().await = correction;
    *state.user_eq.lock().await = user_eq;
    *state.runtime_profile_name.lock().await = runtime_name;
    if let Some(profile_id) = profile_id.as_deref() {
        state.profiles.set_active(profile_id)?;
    }
    let _ = refresh_tray(&app).await;
    operation.finish(true);
    Ok(state.eq_backend.status(Some(&output_device_id)).await)
}

// The HDMI destination and the player's PCM endpoint are independent.
// Resolve once before suspending correction, then pin the tap for the session.
#[cfg(target_os = "macos")]
fn mac_capture_source<'a>(
    outputs: &'a [AudioOutputDevice],
    requested: Option<&str>,
) -> Result<&'a AudioOutputDevice, String> {
    let source = outputs
        .iter()
        .find(|output| requested.map_or(output.is_default, |id| id == output.id))
        .ok_or("找不到音频来源，请检查 macOS 声音输出和设备连接")?;
    if source.channels != 2 || source.sample_rate != 48_000 {
        return Err(format!(
            "音频来源「{}」当前为 {} Hz、{} 声道。请在“音频 MIDI 设置”中改为 48 kHz 双声道，或将系统声音输出切换到其他立体声设备。",
            source.name, source.sample_rate, source.channels
        ));
    }
    Ok(source)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn start_encoded_streaming(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: Option<String>,
    output_device_id: String,
    codec: EncodedAudioCodec,
    upmix_config: dsp_core::UpmixConfig,
    safety_confirmed: bool,
    audition_cuts: Option<audition::Cuts>,
    capture_device_id: Option<String>,
    startup_fade: Option<bool>,
) -> Result<EncodedStreamingStatus, String> {
    let operation = diagnostic_log::Operation::begin(
        "start_encoded_streaming",
        diagnostic_log::Details {
            selected_device: diagnostic_log::device_alias(Some(&output_device_id)),
            codec: Some(codec.display_name()),
            ..Default::default()
        },
    );
    state.auth.require_pro().await?;
    let guard = state.hdmi_operation.clone().try_lock_owned().map_err(|_| "HDMI 正忙")?;
    if audition_cuts.is_some() && profile_id.is_some() {
        return Err("临时试听不能与已保存方案叠加".into());
    }
    #[cfg(target_os = "macos")]
    let capture_device_id = {
        let outputs = list_output_devices()?;
        Some(mac_capture_source(&outputs, capture_device_id.as_deref())?.id.clone())
    };
    let (mut profile, correction, user_eq, runtime_name) =
        if let Some(profile_id) = profile_id.as_deref() {
            let saved = state.profiles.load(profile_id)?;
            let correction = saved.correction.clone();
            let five = saved.device_type == "5.0" && saved.output_device_id == output_device_id;
            if !five && correction.channel_results.len() != 6 {
                return Err("请选择当前输出的 5.0 方案或六声道校正方案".into());
            }
            let user_eq = saved.user_eq.clone();
            let runtime_name = saved.name.clone();
            let mut profile = eq_profile(
                format!("{} · 实时 {}", saved.name, codec.display_name()),
                output_device_id,
                &correction,
                saved.channel_names,
                Some(upmix_config),
                &user_eq,
            )?;
            if five {
                map_hdmi_five(&mut profile, &correction)?;
            }
            (profile, Some(correction), user_eq, runtime_name)
        } else {
            (
                neutral_upmix_profile(
                    format!("纯上混 · 实时 {}", codec.display_name()),
                    output_device_id,
                    6,
                    upmix_config,
                ),
                None,
                Vec::new(),
                "纯上混".to_string(),
            )
        };
    let startup_fade = startup_fade.unwrap_or(false) && audition_cuts.is_none();
    if let Some(cuts) = audition_cuts {
        audition::apply(&mut profile, &cuts)?;
    }
    *state.correction.lock().await = correction;
    *state.user_eq.lock().await = user_eq;
    *state.runtime_profile_name.lock().await = runtime_name;
    state.eq_backend.prepare_measurement().await?;
    let controller_state = state.inner().clone();
    let status = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        controller_state
            .encoded_streaming
            .start(profile, codec, safety_confirmed, capture_device_id, startup_fade)
    })
    .await
    .map_err(|error| format!("启动实时码流任务失败: {error}"))??;
    let _ = refresh_tray(&app).await;
    diagnostic_log::record_encoded_mode(
        encoded_phase_label(status.phase),
        status.codec.map(EncodedAudioCodec::display_name),
    );
    operation.finish(true);
    Ok(status)
}

#[tauri::command]
async fn stop_encoded_streaming(
    state: State<'_, Arc<AppState>>,
) -> Result<EncodedStreamingStatus, String> {
    let operation = diagnostic_log::Operation::begin(
        "stop_encoded_streaming",
        Default::default(),
    );
    let state = state.inner().clone();
    let result: Result<EncodedStreamingStatus, String> = tokio::task::spawn_blocking(move || state.encoded_streaming.stop())
        .await
        .map_err(|error| format!("停止实时码流任务失败: {error}"))?;
    if let Ok(status) = &result {
        diagnostic_log::record_encoded_mode(
            encoded_phase_label(status.phase),
            status.codec.map(EncodedAudioCodec::display_name),
        );
    }
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
fn get_input_devices() -> Result<Vec<AudioInputDevice>, String> {
    list_input_devices()
}

#[tauri::command]
fn import_microphone_calibration(
    file_name: String,
    contents: String,
) -> Result<MicrophoneCalibrationProfile, String> {
    parse_calibration_file(file_name, contents)
}

async fn log_test_eq_snapshot(
    operation: &diagnostic_log::Operation,
    state: &AppState,
    device_id: Option<&str>,
) {
    let status = state.eq_backend.status(device_id).await;
    let explicit = device_id.is_some();
    let backend = match status.backend.as_str() {
        "equalizer-apo" => "equalizer-apo",
        "core-audio-process-tap" => "core-audio-process-tap",
        _ => "other",
    };
    let (encoded_phase, encoded_codec) = state.encoded_streaming.diagnostic_mode();
    operation.eq_snapshot(diagnostic_log::Details {
        encoded_phase: Some(encoded_phase_label(encoded_phase)),
        encoded_codec: encoded_codec.map(EncodedAudioCodec::display_name),
        selected_device: diagnostic_log::device_alias(device_id),
        eq_backend: Some(backend),
        eq_status_scope: Some(if explicit { "app_managed_selected" } else { "app_managed_default_unknown" }),
        eq_installed: Some(status.installed),
        eq_configured: explicit.then_some(status.configured),
        eq_enabled: explicit.then_some(status.enabled),
        upmix_enabled: explicit.then_some(status.upmix_enabled),
        apo_enabled: status.device_apo_enabled,
        eq_root_include_registered: Some(status.root_include_registered),
        ..Default::default()
    });
}

#[tauri::command]
async fn play_level_calibration_signal(
    state: State<'_, Arc<AppState>>,
    device_id: Option<String>,
) -> Result<(), String> {
    let mut operation = diagnostic_log::Operation::begin(
        "play_level_calibration_signal",
        diagnostic_log::Details {
            selected_device: diagnostic_log::device_alias(device_id.as_deref()),
            ..Default::default()
        },
    );
    state.auth.require_authenticated().await?;
    let (audio_guard, device_id) = begin_pcm_test(&state, device_id, TestMode::Raw, &mut operation).await?;
    operation.stage("playback_task");
    let result: Result<(), String> = tokio::task::spawn_blocking(move || {
        let _guard = audio_guard;
        play_calibration_noise(Some(&device_id))
    })
        .await
        .map_err(|error| format!("音量校准播放任务失败: {error}"))?;
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn play_channel_verification_signal(
    state: State<'_, Arc<AppState>>,
    channel: usize,
    device_id: Option<String>,
    expected_channels: usize,
) -> Result<(), String> {
    let mut operation = diagnostic_log::Operation::begin(
        "play_channel_verification_signal",
        diagnostic_log::Details {
            selected_device: diagnostic_log::device_alias(device_id.as_deref()),
            channel: Some(channel),
            expected_channels: Some(expected_channels),
            ..Default::default()
        },
    );
    let (audio_guard, device_id) = begin_pcm_test(&state, device_id, TestMode::Raw, &mut operation).await?;
    operation.stage("playback_task");
    let result: Result<(), String> = tokio::task::spawn_blocking(move || {
        let _guard = audio_guard;
        play_channel_verification_tone(channel, expected_channels, Some(&device_id))
    })
    .await
    .map_err(|error| format!("声道核对播放任务失败: {error}"))?;
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn play_subwoofer_test_signal(
    state: State<'_, Arc<AppState>>,
    device_id: Option<String>,
) -> Result<(), String> {
    let mut operation = diagnostic_log::Operation::begin(
        "play_subwoofer_test_signal",
        diagnostic_log::Details {
            selected_device: diagnostic_log::device_alias(device_id.as_deref()),
            ..Default::default()
        },
    );
    state.auth.require_authenticated().await?;
    let (audio_guard, device_id) = begin_pcm_test(&state, device_id, TestMode::Raw, &mut operation).await?;
    let guard = state.calibration.lock().await;
    let session = guard
        .as_ref()
        .ok_or_else(|| "请先创建测量会话".to_string())?;
    let sweep = dsp_core::generate_log_sweep(session.sweep).map_err(|error| error.to_string())?;
    let sample_rate = session.sweep.sample_rate;
    drop(guard);
    operation.stage("playback_task");
    let result: Result<(), String> = tokio::task::spawn_blocking(move || {
        let _guard = audio_guard;
        play_stereo_sweep(sweep, sample_rate, Some(&device_id))
    })
        .await
        .map_err(|error| format!("低音炮测试播放任务失败: {error}"))?;
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn submit_auxiliary_measurement_recording(
    state: State<'_, Arc<AppState>>,
    sample_rate: u32,
    samples: Vec<f32>,
) -> Result<dsp_core::MeasurementResult, String> {
    let operation = diagnostic_log::Operation::begin(
        "submit_auxiliary_measurement_recording",
        diagnostic_log::Details {
            source_sample_rate: Some(sample_rate),
            sample_count: Some(samples.len()),
            ..Default::default()
        },
    );
    state.auth.require_authenticated().await?;
    let guard = state.calibration.lock().await;
    let session = guard.as_ref().ok_or_else(|| "测量会话不存在".to_string())?;
    let raw = state.measurement_store.save_raw_recording(
        &session.id,
        RawRecordingKind::Auxiliary,
        None,
        sample_rate,
        &samples,
    )?;
    let result: Result<dsp_core::MeasurementResult, String> = match session.analyze_auxiliary_recording(sample_rate, samples) {
        Ok(result) => {
            state
                .measurement_store
                .record_success(session, &raw.id, None)?;
            Ok(result)
        }
        Err(error) => {
            state.measurement_store.record_failure(
                session,
                Some(&raw.id),
                RawRecordingKind::Auxiliary,
                None,
                &error,
            )?;
            Err(error)
        }
    };
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn estimate_subwoofer_crossover_hz(
    state: State<'_, Arc<AppState>>,
    baseline: dsp_core::MeasurementResult,
) -> Result<f32, String> {
    state.auth.require_authenticated().await?;
    estimate_subwoofer_crossover(&baseline)
}

#[tauri::command]
async fn analyze_subwoofer_integration(
    state: State<'_, Arc<AppState>>,
    baseline: dsp_core::MeasurementResult,
    phase_zero: dsp_core::MeasurementResult,
    phase_inverted: dsp_core::MeasurementResult,
) -> Result<SubwooferIntegrationResult, String> {
    state.auth.require_authenticated().await?;
    analyze_subwoofer_response(&baseline, &phase_zero, &phase_inverted)
}

#[tauri::command]
async fn get_auth_status(state: State<'_, Arc<AppState>>) -> Result<AuthStatus, String> {
    Ok(state.auth.status().await)
}

#[tauri::command]
fn get_auth_client_config(state: State<'_, Arc<AppState>>) -> AuthClientConfig {
    state.auth.client_config()
}

#[tauri::command]
async fn get_auth_capabilities(
    state: State<'_, Arc<AppState>>,
) -> Result<AuthCapabilities, String> {
    state.auth.capabilities().await
}

#[tauri::command]
async fn login(
    state: State<'_, Arc<AppState>>,
    email: String,
    password: String,
) -> Result<AuthStatus, String> {
    state.auth.login(&email, &password).await
}

#[tauri::command]
async fn register(
    state: State<'_, Arc<AppState>>,
    email: String,
    password: String,
) -> Result<AuthStatus, String> {
    state.auth.register(&email, &password).await
}

#[tauri::command]
async fn start_guest_session(state: State<'_, Arc<AppState>>) -> Result<AuthStatus, String> {
    Ok(state.auth.start_guest_session().await)
}

#[tauri::command]
async fn accept_paired_auth(
    state: State<'_, Arc<AppState>>,
    access_token: String,
    license_token: String,
) -> Result<AuthStatus, String> {
    state
        .auth
        .accept_paired_auth(access_token, license_token)
        .await
}

#[tauri::command]
async fn start_social_login(
    state: State<'_, Arc<AppState>>,
    provider: SocialProvider,
) -> Result<SocialLoginStart, String> {
    state.auth.start_social_login(provider).await
}

#[tauri::command]
async fn check_social_login(
    state: State<'_, Arc<AppState>>,
    login_id: String,
    poll_secret: String,
) -> Result<SocialLoginCheck, String> {
    state.auth.check_social_login(&login_id, &poll_secret).await
}

#[tauri::command]
fn open_social_login_url(url: String) -> Result<(), String> {
    let parsed = reqwest::Url::parse(&url).map_err(|_| "第三方登录 URL 无效".to_string())?;
    if parsed.scheme() != "https"
        || !matches!(
            parsed.host_str(),
            Some("open.weixin.qq.com" | "openauth.alipay.com" | "graph.qq.com")
        )
    {
        return Err("第三方登录 URL 不在允许的开放平台域名中".to_string());
    }
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("/usr/bin/open");
    #[cfg(target_os = "macos")]
    command.arg(&url);
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = std::process::Command::new("rundll32");
        command.args(["url.dll,FileProtocolHandler", &url]);
        command
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    return Err("当前平台不支持打开第三方登录页面".to_string());
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("无法打开第三方登录页面: {error}"))
}

#[tauri::command]
async fn logout(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let _operation = acquire_audio_operation(&state)?;
    let _ = state.eq_backend.set_enabled(false).await;
    let _ = state.encoded_streaming.stop();
    state.auth.logout().await?;
    *state.calibration.lock().await = None;
    *state.correction.lock().await = None;
    state.user_eq.lock().await.clear();
    state.runtime_profile_name.lock().await.clear();
    let _ = refresh_tray(&app).await;
    Ok(())
}

#[tauri::command]
async fn create_payment_order(
    state: State<'_, Arc<AppState>>,
    provider: PaymentProvider,
) -> Result<PaymentOrder, String> {
    state.auth.create_payment_order(provider).await
}

#[tauri::command]
async fn check_payment_order(
    state: State<'_, Arc<AppState>>,
    order_id: String,
) -> Result<PaymentOrder, String> {
    state.auth.check_payment_order(&order_id).await
}

#[tauri::command]
async fn create_measurement_session(
    state: State<'_, Arc<AppState>>,
    channel_layout: ChannelLayout,
    listening_mode: ListeningMode,
    microphone_calibration: Option<MicrophoneCalibrationProfile>,
    context: MeasurementSessionContext,
) -> Result<MeasurementSessionInfo, String> {
    let operation = diagnostic_log::Operation::begin(
        "create_measurement_session",
        Default::default(),
    );
    let claims = state.auth.require_authenticated().await?;
    let _operation = acquire_audio_operation(&state)?;
    if state.encoded_streaming.status().phase != EncodedStreamingPhase::Idle {
        return Err(speaker_test_policy::ENCODED_BUSY.to_string());
    }
    state.eq_backend.prepare_measurement().await?;
    let (mut session, _) = CalibrationSession::new(channel_layout, listening_mode)?;
    session.set_microphone_calibration(microphone_calibration);
    state
        .measurement_store
        .start(&claims.user_id, context, &session)?;
    let info = measurement_session_info(&session, &state.measurement_store)?;
    *state.calibration.lock().await = Some(session);
    *state.correction.lock().await = None;
    operation.finish(true);
    Ok(info)
}

#[tauri::command]
async fn get_measurement_recovery(
    state: State<'_, Arc<AppState>>,
) -> Result<Option<MeasurementRecoveryInfo>, String> {
    let claims = state.auth.require_authenticated().await?;
    let Some(loaded) = state.measurement_store.load_latest(&claims.user_id)? else {
        return Ok(None);
    };
    let session_info = measurement_session_info(&loaded.session, &state.measurement_store)?;
    let measurements = loaded.session.measurements.clone();
    let noise_profile = loaded.session.noise_profile();
    let distance_compensation = loaded.session.distance_compensation();
    let raw_directory = state
        .measurement_store
        .session_directory_path(&loaded.session.id)?;
    *state.calibration.lock().await = Some(loaded.session);
    *state.correction.lock().await = None;
    Ok(Some(MeasurementRecoveryInfo {
        session: session_info,
        context: loaded.context,
        updated_at: loaded.updated_at,
        measurements,
        failed_measurements: loaded.failed_measurements,
        raw_recordings: loaded.raw_recordings,
        raw_directory,
        noise_profile,
        distance_compensation,
    }))
}

#[tauri::command]
async fn mark_measurement_failed(
    state: State<'_, Arc<AppState>>,
    measurement_key: u32,
    room_scan: bool,
    error: String,
) -> Result<(), String> {
    let operation = diagnostic_log::Operation::begin(
        "mark_measurement_failed",
        diagnostic_log::Details {
            channel: Some(measurement_key as usize),
            ..Default::default()
        },
    );
    state.auth.require_authenticated().await?;
    let mut guard = state.calibration.lock().await;
    let session = guard.as_mut().ok_or_else(|| "测量会话不存在".to_string())?;
    session.remove_measurement(measurement_key);
    let result: Result<(), String> = state.measurement_store.record_failure(
        session,
        None,
        if room_scan {
            RawRecordingKind::RoomScan
        } else {
            RawRecordingKind::Measurement
        },
        Some(measurement_key),
        &error,
    );
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn clear_formal_measurements(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let operation = diagnostic_log::Operation::begin(
        "clear_formal_measurements",
        Default::default(),
    );
    state.auth.require_authenticated().await?;
    let _operation = acquire_audio_operation(&state)?;
    if state.encoded_streaming.status().phase != EncodedStreamingPhase::Idle {
        return Err(speaker_test_policy::ENCODED_BUSY.to_string());
    }
    state.eq_backend.prepare_measurement().await?;
    let mut guard = state.calibration.lock().await;
    let session = guard.as_mut().ok_or_else(|| "测量会话不存在".to_string())?;
    state.measurement_store.clear_measurements(session)?;
    session.clear_measurements();
    drop(guard);
    *state.correction.lock().await = None;
    operation.finish(true);
    Ok(())
}

#[tauri::command]
async fn play_room_scan_signal(
    state: State<'_, Arc<AppState>>,
    channel: usize,
    duration_seconds: f32,
    device_id: Option<String>,
) -> Result<(), String> {
    let mut operation = diagnostic_log::Operation::begin(
        "play_room_scan_signal",
        diagnostic_log::Details {
            selected_device: diagnostic_log::device_alias(device_id.as_deref()),
            channel: Some(channel),
            ..Default::default()
        },
    );
    state.auth.require_authenticated().await?;
    let (audio_guard, device_id) = begin_pcm_test(&state, device_id, TestMode::Raw, &mut operation).await?;
    let expected_channels = state.calibration.lock().await
        .as_ref().ok_or_else(|| "测量会话不存在".to_string())?.channels.len();
    operation.stage("playback_task");
    let result: Result<(), String> = tokio::task::spawn_blocking(move || {
        let _guard = audio_guard;
        play_room_scan_noise(duration_seconds, channel, expected_channels, Some(&device_id))
    })
    .await
    .map_err(|error| format!("全屋扫描播放任务失败: {error}"))?;
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn submit_room_scan_recording(
    state: State<'_, Arc<AppState>>,
    channel_index: usize,
    sample_rate: u32,
    samples: Vec<f32>,
) -> Result<dsp_core::MeasurementResult, String> {
    let operation = diagnostic_log::Operation::begin(
        "submit_room_scan_recording",
        diagnostic_log::Details {
            source_sample_rate: Some(sample_rate),
            sample_count: Some(samples.len()),
            channel: Some(channel_index),
            ..Default::default()
        },
    );
    state.auth.require_authenticated().await?;
    let mut guard = state.calibration.lock().await;
    let session = guard.as_mut().ok_or_else(|| "测量会话不存在".to_string())?;
    let key = channel_index as u32 + 1;
    let raw = state.measurement_store.save_raw_recording(
        &session.id,
        RawRecordingKind::RoomScan,
        Some(key),
        sample_rate,
        &samples,
    )?;
    let result: Result<dsp_core::MeasurementResult, String> = match session.add_room_scan_recording(channel_index, sample_rate, samples) {
        Ok(result) => {
            state
                .measurement_store
                .record_success(session, &raw.id, Some(key))?;
            Ok(result)
        }
        Err(error) => {
            session.remove_measurement(key);
            state.measurement_store.record_failure(
                session,
                Some(&raw.id),
                RawRecordingKind::RoomScan,
                Some(key),
                &error,
            )?;
            Err(error)
        }
    };
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn submit_ambient_recording(
    state: State<'_, Arc<AppState>>,
    sample_rate: u32,
    samples: Vec<f32>,
) -> Result<NoiseProfileSummary, String> {
    let operation = diagnostic_log::Operation::begin(
        "submit_ambient_recording",
        diagnostic_log::Details {
            source_sample_rate: Some(sample_rate),
            sample_count: Some(samples.len()),
            ..Default::default()
        },
    );
    state.auth.require_authenticated().await?;
    let mut guard = state.calibration.lock().await;
    let session = guard
        .as_mut()
        .ok_or_else(|| "请先创建测量会话".to_string())?;
    let raw = state.measurement_store.save_raw_recording(
        &session.id,
        RawRecordingKind::Ambient,
        None,
        sample_rate,
        &samples,
    )?;
    let result: Result<NoiseProfileSummary, String> = match session.set_ambient_recording(sample_rate, samples) {
        Ok(result) => {
            state
                .measurement_store
                .record_success(session, &raw.id, None)?;
            Ok(result)
        }
        Err(error) => {
            state.measurement_store.record_failure(
                session,
                Some(&raw.id),
                RawRecordingKind::Ambient,
                None,
                &error,
            )?;
            Err(error)
        }
    };
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn prepare_distance_test(
    state: State<'_, Arc<AppState>>,
) -> Result<DistanceTestInfo, String> {
    let operation = diagnostic_log::Operation::begin(
        "prepare_distance_test",
        Default::default(),
    );
    state.auth.require_authenticated().await?;
    let mut guard = state.calibration.lock().await;
    let session = guard
        .as_mut()
        .ok_or_else(|| "请先创建测量会话".to_string())?;
    let plan = session.prepare_distance_test()?;
    state.measurement_store.persist_state(session)?;
    operation.finish(true);
    Ok(DistanceTestInfo {
        duration_seconds: plan.duration_seconds(),
        channel_count: plan.measured_channels.len(),
        repeats: plan.repeats,
    })
}

#[tauri::command]
async fn play_distance_test_signal(
    state: State<'_, Arc<AppState>>,
    device_id: Option<String>,
) -> Result<(), String> {
    let mut operation = diagnostic_log::Operation::begin(
        "play_distance_test_signal",
        diagnostic_log::Details {
            selected_device: diagnostic_log::device_alias(device_id.as_deref()),
            ..Default::default()
        },
    );
    state.auth.require_authenticated().await?;
    let (audio_guard, device_id) = begin_pcm_test(&state, device_id, TestMode::Raw, &mut operation).await?;
    let plan = state
        .calibration
        .lock()
        .await
        .as_ref()
        .ok_or_else(|| "测量会话不存在".to_string())?
        .distance_test_plan()?;
    operation.stage("playback_task");
    let result: Result<(), String> = tokio::task::spawn_blocking(move || {
        let _guard = audio_guard;
        play_distance_probe(&plan, Some(&device_id))
    })
        .await
        .map_err(|error| format!("距离测试播放任务失败: {error}"))?;
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn submit_distance_recording(
    state: State<'_, Arc<AppState>>,
    sample_rate: u32,
    samples: Vec<f32>,
) -> Result<DistanceCompensationResult, String> {
    let operation = diagnostic_log::Operation::begin(
        "submit_distance_recording",
        diagnostic_log::Details {
            source_sample_rate: Some(sample_rate),
            sample_count: Some(samples.len()),
            ..Default::default()
        },
    );
    state.auth.require_authenticated().await?;
    let mut guard = state.calibration.lock().await;
    let session = guard.as_mut().ok_or_else(|| "测量会话不存在".to_string())?;
    let raw = state.measurement_store.save_raw_recording(
        &session.id,
        RawRecordingKind::Distance,
        None,
        sample_rate,
        &samples,
    )?;
    let result: Result<DistanceCompensationResult, String> = match session.add_distance_recording(sample_rate, samples) {
        Ok(result) => {
            state
                .measurement_store
                .record_success(session, &raw.id, None)?;
            Ok(result)
        }
        Err(error) => {
            state.measurement_store.record_failure(
                session,
                Some(&raw.id),
                RawRecordingKind::Distance,
                None,
                &error,
            )?;
            Err(error)
        }
    };
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn play_measurement_sweep(
    state: State<'_, Arc<AppState>>,
    channel: usize,
    device_id: Option<String>,
) -> Result<(), String> {
    let mut operation = diagnostic_log::Operation::begin(
        "play_measurement_sweep",
        diagnostic_log::Details {
            selected_device: diagnostic_log::device_alias(device_id.as_deref()),
            channel: Some(channel),
            ..Default::default()
        },
    );
    state.auth.require_authenticated().await?;
    let (audio_guard, device_id) = begin_pcm_test(&state, device_id, TestMode::Raw, &mut operation).await?;
    let guard = state.calibration.lock().await;
    let session = guard
        .as_ref()
        .ok_or_else(|| "请先创建测量会话".to_string())?;
    let sweep = dsp_core::generate_log_sweep(session.sweep).map_err(|error| error.to_string())?;
    let sample_rate = session.sweep.sample_rate;
    let expected_channels = session.channels.len();
    drop(guard);
    operation.stage("playback_task");
    let result: Result<(), String> = tokio::task::spawn_blocking(move || {
        let _guard = audio_guard;
        play_mono_sweep(sweep, sample_rate, channel, expected_channels, Some(&device_id))
    })
    .await
    .map_err(|error| format!("扫频播放任务失败: {error}"))?;
    operation.finish(result.is_ok());
    result
}

fn render_verification_signal(
    correction: &CalibrationResult,
    channel: usize,
    samples: Vec<f32>,
    sample_rate: u32,
) -> Result<Vec<f32>, String> {
    #[cfg(target_os = "macos")]
    {
        macos_process_tap::render_verification_channel(correction, channel, &samples, sample_rate)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (correction, channel, sample_rate);
        Ok(samples)
    }
}

fn graphic_eq_filters(bands: &[GraphicEqBand]) -> Result<Vec<dsp_core::BiquadFilter>, String> {
    if bands.len() > 32 {
        return Err("用户图示 EQ 最多支持 32 段".to_string());
    }
    let mut filters = Vec::new();
    for band in bands {
        if !band.frequency_hz.is_finite()
            || !(20.0..=20_000.0).contains(&band.frequency_hz)
            || !band.gain_db.is_finite()
            || !(-6.0..=6.0).contains(&band.gain_db)
        {
            return Err("用户图示 EQ 包含无效频率或增益".to_string());
        }
        if band.gain_db.abs() < 0.05 {
            continue;
        }
        filters.push(dsp_core::BiquadFilter {
            filter_type: dsp_core::FilterType::Peak,
            frequency_hz: band.frequency_hz,
            gain_db: (band.gain_db * 10.0).round() / 10.0,
            q: 4.32,
        });
    }
    filters.sort_by(|left, right| left.frequency_hz.total_cmp(&right.frequency_hz));
    Ok(filters)
}

fn effective_peq_and_preamp(
    correction: &CalibrationResult,
    user_eq: &[GraphicEqBand],
) -> Result<(Vec<Vec<dsp_core::BiquadFilter>>, f32), String> {
    let user_filters = graphic_eq_filters(user_eq)?;
    if user_filters.is_empty() {
        return Ok((correction.peq_channels.clone(), correction.preamp_db));
    }
    let mut channels = correction.peq_channels.clone();
    channels.resize_with(correction.channel_results.len(), Vec::new);
    for (index, channel) in correction.channel_results.iter().enumerate() {
        if !channel.is_lfe {
            channels[index].extend(user_filters.iter().cloned());
        }
    }
    let preamp_db = if correction.fir_channels.is_empty() {
        channels
            .iter()
            .enumerate()
            .filter(|(index, _)| {
                correction
                    .channel_results
                    .get(*index)
                    .is_some_and(|channel| !channel.is_lfe)
            })
            .map(|(_, filters)| dsp_core::calculate_preamp(filters, 48_000))
            .fold(correction.preamp_db, f32::min)
    } else {
        let user_headroom = (dsp_core::calculate_preamp(&user_filters, 48_000) + 1.0).min(0.0);
        correction.preamp_db + user_headroom
    };
    Ok((channels, preamp_db.max(-24.0)))
}

fn correction_with_user_target(
    mut correction: CalibrationResult,
    user_eq: &[GraphicEqBand],
) -> Result<CalibrationResult, String> {
    let filters = graphic_eq_filters(user_eq)?;
    if filters.is_empty() {
        return Ok(correction);
    }
    let response =
        dsp_core::peq_magnitude_response_db(&filters, &correction.frequencies_hz, 48_000);
    let reference_values = correction
        .frequencies_hz
        .iter()
        .zip(&response)
        .filter(|(frequency, _)| **frequency >= 200.0 && **frequency <= 1_000.0)
        .map(|(_, value)| *value)
        .collect::<Vec<_>>();
    let reference = if reference_values.is_empty() {
        0.0
    } else {
        reference_values.iter().sum::<f32>() / reference_values.len() as f32
    };
    let normalized = response
        .iter()
        .map(|value| value - reference)
        .collect::<Vec<_>>();
    for channel in &mut correction.channel_results {
        if channel.is_lfe {
            continue;
        }
        for (target, user_gain) in channel.target_magnitude_db.iter_mut().zip(&normalized) {
            *target += user_gain;
        }
    }
    for (target, user_gain) in correction.target_magnitude_db.iter_mut().zip(normalized) {
        *target += user_gain;
    }
    Ok(correction)
}

// Keep stored measurements in physical speaker order. The encoder needs an
// empty LFE slot between the center and surround channels.
fn map_hdmi_five(profile: &mut EqProfile, correction: &CalibrationResult) -> Result<(), String> {
    let ids = ["front-left", "front-right", "center", "surround-left", "surround-right"];
    if correction.channel_results.len() != 5
        || correction.channel_results.iter().enumerate().any(|(i, ch)| {
            ch.id != ids[i] || ch.output_channel != i || ch.is_lfe
        })
        || profile.peq_channels.len() != 5
        || profile.channel_names.len() != 5
        || profile.level_trim_channels_db.len() != 5
        || profile.delay_channels_ms.len() != 5
        || !profile.fir_channels.is_empty()
    {
        return Err("5.0 方案需要按左前、右前、中置、左环绕、右环绕排列的五路参数均衡".into());
    }
    profile.upmix_config.as_mut().ok_or("缺少上混配置")?.lfe_enabled = false;
    profile.peq_channels.insert(3, Vec::new());
    profile.channel_names.insert(3, "LFE".into());
    profile.level_trim_channels_db.insert(3, 0.0);
    profile.delay_channels_ms.insert(3, 0.0);
    Ok(())
}

fn eq_profile(
    name: String,
    output_device_id: String,
    correction: &CalibrationResult,
    channel_names: Vec<String>,
    upmix_config: Option<dsp_core::UpmixConfig>,
    user_eq: &[GraphicEqBand],
) -> Result<EqProfile, String> {
    let (peq_channels, preamp_db) = effective_peq_and_preamp(correction, user_eq)?;
    Ok(EqProfile {
        name,
        output_device_id: Some(output_device_id),
        preamp_db,
        peq_channels,
        fir_channels: correction.fir_channels.clone(),
        channel_names,
        level_trim_channels_db: correction.level_trim_channels_db.clone(),
        delay_channels_ms: correction.delay_channels_ms.clone(),
        upmix_config,
    })
}

fn neutral_upmix_profile(
    name: String,
    output_device_id: String,
    channel_count: usize,
    upmix_config: dsp_core::UpmixConfig,
) -> EqProfile {
    EqProfile {
        name,
        output_device_id: Some(output_device_id),
        preamp_db: 0.0,
        peq_channels: vec![Vec::new(); channel_count],
        fir_channels: Vec::new(),
        channel_names: default_channel_names(channel_count),
        level_trim_channels_db: vec![0.0; channel_count],
        delay_channels_ms: vec![0.0; channel_count],
        upmix_config: Some(upmix_config),
    }
}

#[tauri::command]
async fn play_verification_sweep(
    state: State<'_, Arc<AppState>>,
    channel: usize,
    device_id: Option<String>,
) -> Result<(), String> {
    let mut operation = diagnostic_log::Operation::begin(
        "play_verification_sweep",
        diagnostic_log::Details {
            selected_device: diagnostic_log::device_alias(device_id.as_deref()),
            channel: Some(channel),
            ..Default::default()
        },
    );
    state.auth.require_pro().await?;
    let (audio_guard, device_id) = begin_pcm_test(&state, device_id, TestMode::Corrected, &mut operation).await?;
    let mut correction = state
        .correction
        .lock()
        .await
        .clone()
        .ok_or_else(|| "请先生成并应用校正".to_string())?;
    let user_eq = state.user_eq.lock().await.clone();
    (correction.peq_channels, correction.preamp_db) =
        effective_peq_and_preamp(&correction, &user_eq)?;
    let guard = state.calibration.lock().await;
    let session = guard.as_ref().ok_or_else(|| "测量会话不存在".to_string())?;
    let sample_rate = session.sweep.sample_rate;
    let expected_channels = session.channels.len();
    let sweep = dsp_core::generate_log_sweep(session.sweep).map_err(|error| error.to_string())?;
    drop(guard);
    let signal = render_verification_signal(&correction, channel, sweep, sample_rate)?;
    operation.stage("playback_task");
    let result: Result<(), String> = tokio::task::spawn_blocking(move || {
        let _guard = audio_guard;
        play_mono_sweep(signal, sample_rate, channel, expected_channels, Some(&device_id))
    })
    .await
    .map_err(|error| format!("校正后扫频播放任务失败: {error}"))?;
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn play_verification_room_scan_signal(
    state: State<'_, Arc<AppState>>,
    channel: usize,
    duration_seconds: f32,
    device_id: Option<String>,
) -> Result<(), String> {
    let mut operation = diagnostic_log::Operation::begin(
        "play_verification_room_scan_signal",
        diagnostic_log::Details {
            selected_device: diagnostic_log::device_alias(device_id.as_deref()),
            channel: Some(channel),
            ..Default::default()
        },
    );
    state.auth.require_pro().await?;
    let (audio_guard, device_id) = begin_pcm_test(&state, device_id, TestMode::Corrected, &mut operation).await?;
    if !(8.0..=30.0).contains(&duration_seconds) {
        return Err("全屋扫描噪声时长必须在 8 至 30 秒之间".to_string());
    }
    let mut correction = state
        .correction
        .lock()
        .await
        .clone()
        .ok_or_else(|| "请先生成并应用校正".to_string())?;
    let user_eq = state.user_eq.lock().await.clone();
    (correction.peq_channels, correction.preamp_db) =
        effective_peq_and_preamp(&correction, &user_eq)?;
    const SAMPLE_RATE: u32 = 48_000;
    let noise = dsp_core::generate_pink_noise(SAMPLE_RATE, duration_seconds)
        .map_err(|error| error.to_string())?;
    let signal = render_verification_signal(&correction, channel, noise, SAMPLE_RATE)?;
    let expected_channels = correction.channel_results.len();
    operation.stage("playback_task");
    let result: Result<(), String> = tokio::task::spawn_blocking(move || {
        let _guard = audio_guard;
        play_mono_sweep(signal, SAMPLE_RATE, channel, expected_channels, Some(&device_id))
    })
    .await
    .map_err(|error| format!("校正后全屋扫描播放任务失败: {error}"))?;
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn submit_measurement_recording(
    state: State<'_, Arc<AppState>>,
    point: u32,
    sample_rate: u32,
    samples: Vec<f32>,
) -> Result<dsp_core::MeasurementResult, String> {
    let operation = diagnostic_log::Operation::begin(
        "submit_measurement_recording",
        diagnostic_log::Details {
            source_sample_rate: Some(sample_rate),
            sample_count: Some(samples.len()),
            channel: Some(point as usize),
            ..Default::default()
        },
    );
    state.auth.require_authenticated().await?;
    let mut guard = state.calibration.lock().await;
    let session = guard.as_mut().ok_or_else(|| "测量会话不存在".to_string())?;
    let raw = state.measurement_store.save_raw_recording(
        &session.id,
        RawRecordingKind::Measurement,
        Some(point),
        sample_rate,
        &samples,
    )?;
    let result: Result<dsp_core::MeasurementResult, String> = match session.add_recording(point, sample_rate, samples) {
        Ok(result) => {
            state
                .measurement_store
                .record_success(session, &raw.id, Some(point))?;
            Ok(result)
        }
        Err(error) => {
            session.remove_measurement(point);
            state.measurement_store.record_failure(
                session,
                Some(&raw.id),
                RawRecordingKind::Measurement,
                Some(point),
                &error,
            )?;
            Err(error)
        }
    };
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn submit_verification_recording(
    state: State<'_, Arc<AppState>>,
    channel_index: usize,
    sample_rate: u32,
    samples: Vec<f32>,
) -> Result<VerificationChannelResult, String> {
    let operation = diagnostic_log::Operation::begin(
        "submit_verification_recording",
        diagnostic_log::Details {
            source_sample_rate: Some(sample_rate),
            sample_count: Some(samples.len()),
            channel: Some(channel_index),
            ..Default::default()
        },
    );
    state.auth.require_pro().await?;
    let correction = state
        .correction
        .lock()
        .await
        .clone()
        .ok_or_else(|| "请先生成并应用校正".to_string())?;
    let user_eq = state.user_eq.lock().await.clone();
    let correction = correction_with_user_target(correction, &user_eq)?;
    let guard = state.calibration.lock().await;
    let session = guard.as_ref().ok_or_else(|| "测量会话不存在".to_string())?;
    let raw = state.measurement_store.save_raw_recording(
        &session.id,
        RawRecordingKind::Verification,
        Some(channel_index as u32 + 1),
        sample_rate,
        &samples,
    )?;
    let result: Result<VerificationChannelResult, String> = match session.analyze_verification_recording(&correction, channel_index, sample_rate, samples) {
        Ok(result) => {
            state
                .measurement_store
                .record_success(session, &raw.id, None)?;
            Ok(result)
        }
        Err(error) => {
            state.measurement_store.record_failure(
                session,
                Some(&raw.id),
                RawRecordingKind::Verification,
                Some(channel_index as u32 + 1),
                &error,
            )?;
            Err(error)
        }
    };
    operation.finish(result.is_ok());
    result
}

#[tauri::command]
async fn generate_correction(
    state: State<'_, Arc<AppState>>,
    request: CalibrationRequest,
) -> Result<CalibrationResult, String> {
    let operation = diagnostic_log::Operation::begin(
        "generate_correction",
        Default::default(),
    );
    let claims = state.auth.require_authenticated().await?;
    if request.use_mixed_phase && claims.plan != AccountPlan::Pro {
        return Err("混合相位 FIR 需要桌面专业版".to_string());
    }
    let guard = state.calibration.lock().await;
    let mut result = guard
        .as_ref()
        .ok_or_else(|| "测量会话不存在".to_string())?
        .generate_correction(request)?;
    drop(guard);
    if claims.plan == AccountPlan::Pro {
        *state.correction.lock().await = Some(result.clone());
        state.user_eq.lock().await.clear();
    } else {
        result.peq_channels.iter_mut().for_each(Vec::clear);
        result.fir_channels.clear();
        *state.correction.lock().await = None;
        state.user_eq.lock().await.clear();
    }
    operation.finish(true);
    Ok(result)
}

#[tauri::command]
async fn get_eq_status(
    state: State<'_, Arc<AppState>>,
    output_device_id: Option<String>,
) -> Result<EqBackendStatus, String> {
    Ok(state.eq_backend.status(output_device_id.as_deref()).await)
}

#[tauri::command]
async fn apply_correction(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_name: String,
    output_device_id: Option<String>,
    upmix_config: Option<dsp_core::UpmixConfig>,
    user_eq: Vec<GraphicEqBand>,
) -> Result<(), String> {
    let operation = diagnostic_log::Operation::begin(
        "apply_correction",
        diagnostic_log::Details {
            selected_device: diagnostic_log::device_alias(output_device_id.as_deref()),
            ..Default::default()
        },
    );
    state.auth.require_pro().await?;
    let _operation = acquire_audio_operation(&state)?;
    let output_device_id =
        output_device_id.ok_or_else(|| "请先选择要应用校正的输出设备".to_string())?;
    let correction = state
        .correction
        .lock()
        .await
        .clone()
        .ok_or_else(|| "请先生成校正滤波器".to_string())?;
    let channel_names = state
        .calibration
        .lock()
        .await
        .as_ref()
        .map(|session| {
            session
                .channels
                .iter()
                .map(|channel| channel.apo_channel.clone())
                .collect()
        })
        .unwrap_or_default();
    let runtime_name = profile_name.clone();
    let profile = eq_profile(
        profile_name,
        output_device_id,
        &correction,
        channel_names,
        upmix_config,
        &user_eq,
    )?;
    state.eq_backend.apply(&profile).await?;
    *state.user_eq.lock().await = user_eq;
    *state.runtime_profile_name.lock().await = runtime_name;
    let _ = refresh_tray(&app).await;
    operation.finish(true);
    Ok(())
}

#[tauri::command]
async fn list_saved_profiles(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<SavedProfileSummary>, String> {
    state.auth.require_authenticated().await?;
    state.profiles.list()
}

fn resolve_profile_save_data(
    request: &SaveProfileRequest,
    current_correction: Option<CalibrationResult>,
    session_channel_names: Option<Vec<String>>,
    existing_profile: Option<&SavedProfile>,
) -> Result<(CalibrationResult, Vec<String>), String> {
    let correction = request
        .correction
        .clone()
        .or(current_correction)
        .ok_or_else(|| "请先生成校正结果".to_string())?;
    let channel_count = correction.channel_results.len();
    let valid_channel_names =
        |names: &[String]| !names.is_empty() && names.len() == channel_count;
    let channel_names = request
        .channel_names
        .clone()
        .filter(|names| valid_channel_names(names))
        .or_else(|| {
            existing_profile
                .map(|profile| profile.channel_names.clone())
                .filter(|names| valid_channel_names(names))
        })
        .or_else(|| session_channel_names.filter(|names| valid_channel_names(names)))
        .unwrap_or_else(|| default_channel_names(channel_count));
    Ok((correction, channel_names))
}

#[tauri::command]
async fn save_current_profile(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    request: SaveProfileRequest,
) -> Result<SavedProfile, String> {
    state.auth.require_pro().await?;
    let existing_profile = request
        .profile_id
        .as_deref()
        .and_then(|profile_id| state.profiles.load(profile_id).ok());
    let current_correction = state.correction.lock().await.clone();
    let session_channel_names = state
        .calibration
        .lock()
        .await
        .as_ref()
        .map(|session| {
            session
                .channels
                .iter()
                .map(|channel| channel.apo_channel.clone())
                .collect()
        });
    let (correction, channel_names) = resolve_profile_save_data(
        &request,
        current_correction,
        session_channel_names,
        existing_profile.as_ref(),
    )?;
    let mark_active = request.mark_active;
    let user_eq = request.user_eq.clone();
    let profile = state
        .profiles
        .save(request, correction.clone(), channel_names)?;
    *state.correction.lock().await = Some(correction);
    *state.user_eq.lock().await = user_eq;
    if mark_active {
        state.profiles.set_active(&profile.id)?;
    }
    let _ = refresh_tray(&app).await;
    Ok(profile)
}

#[tauri::command]
async fn load_saved_profile(
    state: State<'_, Arc<AppState>>,
    profile_id: String,
) -> Result<SavedProfile, String> {
    state.auth.require_pro().await?;
    let profile = state.profiles.load(&profile_id)?;
    *state.correction.lock().await = Some(profile.correction.clone());
    *state.user_eq.lock().await = profile.user_eq.clone();
    Ok(profile)
}

async fn apply_saved_profile_internal(state: &AppState, profile_id: &str) -> Result<(), String> {
    let _operation = acquire_audio_operation(state)?;
    let profile = state.profiles.load(profile_id)?;
    let runtime_name = profile.name.clone();
    let eq_profile = eq_profile(
        profile.name.clone(),
        profile.output_device_id.clone(),
        &profile.correction,
        profile.channel_names.clone(),
        profile.upmix_config,
        &profile.user_eq,
    )?;
    state.eq_backend.apply(&eq_profile).await?;
    *state.correction.lock().await = Some(profile.correction);
    *state.user_eq.lock().await = profile.user_eq;
    *state.runtime_profile_name.lock().await = runtime_name;
    state.profiles.set_active(profile_id)
}

#[tauri::command]
async fn apply_saved_profile(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: String,
) -> Result<(), String> {
    state.auth.require_pro().await?;
    apply_saved_profile_internal(&state, &profile_id).await?;
    let _ = refresh_tray(&app).await;
    Ok(())
}

#[tauri::command]
async fn delete_saved_profile(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    profile_id: String,
) -> Result<(), String> {
    state.auth.require_authenticated().await?;
    state.profiles.delete(&profile_id)?;
    let _ = refresh_tray(&app).await;
    Ok(())
}

#[tauri::command]
async fn preview_upmix(
    state: State<'_, Arc<AppState>>,
    mut config: dsp_core::UpmixConfig,
    stereo_samples: Vec<f32>,
) -> Result<UpmixPreview, String> {
    state.auth.require_authenticated().await?;
    if stereo_samples.len() > config.sample_rate as usize * 2 * 10 {
        return Err("上混预览最多处理 10 秒立体声".to_string());
    }
    let mut restored: Option<Vec<f32>> = None;
    if config.effective_hf_restore_enabled() {
        if let Some(model_path) = dsp_core::default_model_path() {
            if let Ok(mut restore) = dsp_core::NeuralHfRestore::new(config.sample_rate, &model_path, 2) {
                let mut enhanced = vec![0.0f32; stereo_samples.len()];
                if restore
                    .process_offline(&stereo_samples, &mut enhanced)
                    .is_ok()
                {
                    restored = Some(enhanced);
                    // The neural model replaces the built-in harmonic exciter.
                    config.hf_restore_enabled = false;
                }
            }
        }
    }
    let upmix_input = restored.as_deref().unwrap_or(&stereo_samples);
    let output =
        dsp_core::upmix_stereo(upmix_input, config).map_err(|error| error.to_string())?;
    let output_frames = output.len() / 6;
    let mut channel_rms_db = Vec::with_capacity(6);
    for channel in 0..6 {
        let power = output
            .chunks_exact(6)
            .map(|frame| frame[channel] * frame[channel])
            .sum::<f32>()
            / output_frames.max(1) as f32;
        channel_rms_db.push(amplitude_to_db(power.sqrt()));
    }
    let gain = 10.0_f32.powf(config.output_gain_db / 20.0);
    let mut error_power = 0.0_f64;
    let mut reference_power = 0.0_f64;
    for (index, frame) in output.chunks_exact(6).enumerate().skip(config.fft_size) {
        let Some(input) = stereo_samples.get(index * 2..index * 2 + 2) else {
            break;
        };
        let reconstructed = [
            frame[0] + (frame[2] + frame[4]) * std::f32::consts::FRAC_1_SQRT_2,
            frame[1] + (frame[2] + frame[5]) * std::f32::consts::FRAC_1_SQRT_2,
        ];
        for channel in 0..2 {
            let reference = input[channel] * gain;
            error_power += (reconstructed[channel] - reference).powi(2) as f64;
            reference_power += reference.powi(2) as f64;
        }
    }
    let relative_error = (error_power / reference_power.max(1e-18)).sqrt();
    Ok(UpmixPreview {
        output_frames,
        latency_samples: config.fft_size / 2,
        channel_rms_db,
        downmix_error_db: 20.0 * (relative_error.max(1e-12) as f32).log10(),
    })
}

#[tauri::command]
async fn set_correction_enabled(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    enabled: bool,
) -> Result<(), String> {
    let operation = diagnostic_log::Operation::begin(
        "set_correction_enabled",
        diagnostic_log::Details {
            enabled: Some(enabled),
            ..Default::default()
        },
    );
    state.auth.require_pro().await?;
    let _operation = acquire_audio_operation(&state)?;
    state.eq_backend.set_enabled(enabled).await?;
    let _ = refresh_tray(&app).await;
    operation.finish(true);
    Ok(())
}

#[tauri::command]
async fn open_apo_device_selector(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.auth.require_authenticated().await?;
    open_equalizer_apo_device_selector()
}

const TRAY_ID: &str = "soundmixer-status";

fn tray_icon(active: bool) -> Image<'static> {
    const SIZE: usize = 18;
    let mut rgba = vec![0_u8; SIZE * SIZE * 4];
    let color = if active {
        [22, 163, 74, 255]
    } else {
        [100, 116, 139, 255]
    };
    let mut draw = |x: usize, y: usize, width: usize, height: usize| {
        for row in y..(y + height).min(SIZE) {
            for column in x..(x + width).min(SIZE) {
                let offset = (row * SIZE + column) * 4;
                rgba[offset..offset + 4].copy_from_slice(&color);
            }
        }
    };
    if active {
        draw(2, 7, 3, 5);
        draw(6, 3, 3, 12);
        draw(10, 5, 3, 8);
        draw(14, 1, 2, 16);
    } else {
        draw(2, 8, 14, 3);
        draw(3, 4, 2, 3);
        draw(13, 11, 2, 3);
    }
    Image::new_owned(rgba, SIZE as u32, SIZE as u32)
}

fn tray_menu(
    app: &AppHandle,
    profiles: &[SavedProfileSummary],
    configured: bool,
    enabled: bool,
    runtime_name: &str,
) -> tauri::Result<Menu<tauri::Wry>> {
    let status_text = if enabled {
        format!(
            "状态：校正工作中 · {}",
            if runtime_name.is_empty() {
                "当前临时方案"
            } else {
                runtime_name
            }
        )
    } else if configured {
        "状态：已旁路，输出原始声音".to_string()
    } else {
        "状态：尚未应用调音方案".to_string()
    };
    let status = MenuItem::with_id(app, "status", status_text, false, None::<&str>)?;
    let toggle = CheckMenuItem::with_id(
        app,
        "toggle-correction",
        "启用系统校正",
        configured,
        enabled,
        None::<&str>,
    )?;
    let profiles_menu = Submenu::with_id(app, "profiles", "快速切换方案", !profiles.is_empty())?;
    if profiles.is_empty() {
        profiles_menu.append(&MenuItem::with_id(
            app,
            "no-profiles",
            "暂无已保存方案",
            false,
            None::<&str>,
        )?)?;
    } else {
        for profile in profiles {
            let label = format!("{} · {}", profile.name, profile.output_device_name);
            profiles_menu.append(&CheckMenuItem::with_id(
                app,
                format!("profile:{}", profile.id),
                label,
                true,
                profile.active,
                None::<&str>,
            )?)?;
        }
    }
    let show = MenuItem::with_id(app, "show", "打开调音控制台", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出调音专家", true, None::<&str>)?;
    let menu = Menu::new(app)?;
    menu.append(&status)?;
    menu.append(&toggle)?;
    menu.append(&profiles_menu)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&show)?;
    menu.append(&quit)?;
    Ok(menu)
}

async fn refresh_tray(app: &AppHandle) -> tauri::Result<()> {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return Ok(());
    };
    let state = app.state::<Arc<AppState>>();
    let profiles = state.profiles.list().unwrap_or_default();
    let active_output = profiles
        .iter()
        .find(|profile| profile.active)
        .map(|profile| profile.output_device_id.as_str());
    let active_status = state.eq_backend.status(active_output).await;
    let status = if active_output.is_some() && !active_status.configured {
        state.eq_backend.status(None).await
    } else {
        active_status
    };
    let runtime_name = state.runtime_profile_name.lock().await.clone();
    tray.set_menu(Some(tray_menu(
        app,
        &profiles,
        status.configured,
        status.enabled,
        &runtime_name,
    )?))?;
    tray.set_icon_with_as_template(Some(tray_icon(status.enabled)), cfg!(target_os = "macos"))?;
    let tooltip = if status.enabled {
        let profile = if runtime_name.is_empty() {
            "当前临时方案"
        } else {
            runtime_name.as_str()
        };
        format!("调音专家 · 正在工作 · {profile}")
    } else if status.configured {
        "调音专家 · 已旁路".to_string()
    } else {
        "调音专家 · 未配置".to_string()
    };
    tray.set_tooltip(Some(tooltip))?;
    Ok(())
}

fn create_tray(app: &tauri::App) -> tauri::Result<()> {
    let profiles = app
        .state::<Arc<AppState>>()
        .profiles
        .list()
        .unwrap_or_default();
    let menu = tray_menu(app.handle(), &profiles, false, false, "")?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(tray_icon(false))
        .icon_as_template(cfg!(target_os = "macos"))
        .tooltip("调音专家 · 未配置")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let event_id = event.id().as_ref().to_string();
            match event_id.as_str() {
                "show" => show_main_window(app),
                "toggle-correction" => {
                    let app = app.clone();
                    let state = app.state::<Arc<AppState>>().inner().clone();
                    tauri::async_runtime::spawn(async move {
                        if state.auth.require_pro().await.is_ok() {
                            let Ok(_operation) = acquire_audio_operation(&state) else { return; };
                            let profiles = state.profiles.list().unwrap_or_default();
                            let active_output = profiles
                                .iter()
                                .find(|profile| profile.active)
                                .map(|profile| profile.output_device_id.as_str());
                            let status = state.eq_backend.status(active_output).await;
                            if status.configured {
                                let _ = state.eq_backend.set_enabled(!status.enabled).await;
                            }
                            let _ = refresh_tray(&app).await;
                        }
                    });
                }
                "quit" => app.exit(0),
                _ if event_id.starts_with("profile:") => {
                    let profile_id = event_id.trim_start_matches("profile:").to_string();
                    let app = app.clone();
                    let state = app.state::<Arc<AppState>>().inner().clone();
                    tauri::async_runtime::spawn(async move {
                        if state.auth.require_pro().await.is_ok() {
                            if apply_saved_profile_internal(&state, &profile_id)
                                .await
                                .is_err()
                            {
                                show_main_window(&app);
                            }
                            let _ = refresh_tray(&app).await;
                        }
                    });
                }
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        })
        .build(app)?;
    let app_handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        let _ = refresh_tray(&app_handle).await;
    });
    Ok(())
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn app_data_dir(app: &tauri::App) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
}

fn default_channel_names(channel_count: usize) -> Vec<String> {
    if channel_count == 2 {
        vec!["L".to_string(), "R".to_string()]
    } else {
        (1..=channel_count).map(|index| index.to_string()).collect()
    }
}

fn amplitude_to_db(value: f32) -> f32 {
    20.0 * value.max(1e-8).log10()
}

#[cfg(all(debug_assertions, target_os = "macos"))]
fn run_macos_process_tap_smoke(state: Arc<AppState>, report_path: PathBuf) {
    if std::env::var("SOUNDMIXER_RUN_PROCESS_TAP_APP_SMOKE").as_deref() != Ok("1") {
        return;
    }
    let _ = std::fs::remove_file(&report_path);
    tauri::async_runtime::spawn(async move {
        let result = async {
            let devices = list_output_devices()?;
            let device = devices
                .iter()
                .find(|device| device.is_default)
                .or_else(|| devices.first())
                .ok_or_else(|| "没有可用于 Process Tap 冒烟的输出设备".to_string())?;
            let channels = device.channels as usize;
            let playback = tauri::async_runtime::spawn(async {
                loop {
                    let _ = tokio::process::Command::new("/usr/bin/afplay")
                        .args(["-v", "0.03"])
                        .arg("/System/Library/Sounds/Glass.aiff")
                        .status()
                        .await;
                }
            });
            state
                .eq_backend
                .apply(&EqProfile {
                    name: "Process Tap app smoke".to_string(),
                    output_device_id: Some(device.id.clone()),
                    preamp_db: -12.0,
                    peq_channels: vec![Vec::new(); channels],
                    fir_channels: Vec::new(),
                    channel_names: (1..=channels).map(|index| index.to_string()).collect(),
                    level_trim_channels_db: vec![0.0; channels],
                    delay_channels_ms: vec![0.0; channels],
                    upmix_config: None,
                })
                .await?;
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            playback.abort();
            Ok::<_, String>(state.eq_backend.status(Some(&device.id)).await)
        }
        .await;
        let report = match result {
            Ok(status) => serde_json::json!({ "ok": true, "status": status }),
            Err(error) => serde_json::json!({ "ok": false, "error": error }),
        };
        if let Ok(contents) = serde_json::to_vec_pretty(&report) {
            let _ = std::fs::write(report_path, contents);
        }
    });
}

#[cfg(all(debug_assertions, target_os = "macos"))]
fn run_macos_tap_hog_coexistence_smoke(app: AppHandle, state: Arc<AppState>, report_path: PathBuf) {
    if std::env::var("SOUNDMIXER_RUN_TAP_HOG_APP_SMOKE").as_deref() != Ok("1") {
        return;
    }
    let _ = std::fs::remove_file(&report_path);
    tauri::async_runtime::spawn(async move {
        let tone_path = report_path.with_extension("wav");
        let result = async {
            let device_id = std::env::var("SOUNDMIXER_TEST_OUTPUT_DEVICE")
                .map_err(|_| "SOUNDMIXER_TEST_OUTPUT_DEVICE is required".to_string())?;
            let device = list_output_devices()?
                .into_iter()
                .find(|candidate| candidate.id == device_id)
                .ok_or_else(|| format!("找不到共存测试输出设备: {device_id}"))?;
            if !device.is_default {
                return Err("共存测试要求目标 HDMI 是当前默认输出设备".to_string());
            }
            write_process_tap_smoke_tone(&tone_path, 20)?;
            state
                .eq_backend
                .apply(&EqProfile {
                    name: "Tap hog app coexistence".to_string(),
                    output_device_id: Some(device.id.clone()),
                    preamp_db: -24.0,
                    peq_channels: vec![Vec::new(); 2],
                    fir_channels: Vec::new(),
                    channel_names: vec!["L".to_string(), "R".to_string()],
                    level_trim_channels_db: vec![0.0; 2],
                    delay_channels_ms: vec![0.0; 2],
                    upmix_config: None,
                })
                .await?;
            let mut source = tokio::process::Command::new("/usr/bin/afplay")
                .args(["-v", "0.15"])
                .arg(&tone_path)
                .spawn()
                .map_err(|error| format!("无法启动 afplay: {error}"))?;
            let test = async {
                let ready_seconds = std::env::var("SOUNDMIXER_TAP_READY_SECONDS")
                    .ok()
                    .and_then(|value| value.parse::<u64>().ok())
                    .filter(|value| (8..=120).contains(value))
                    .unwrap_or(8);
                let deadline = tokio::time::Instant::now() + Duration::from_secs(ready_seconds);
                let baseline = loop {
                    let snapshot = state.eq_backend.realtime_diagnostics(Some(&device.id));
                    if snapshot.is_some_and(|value| {
                        value.non_silent_callback_count >= 5 && value.input_peak > 1e-6
                    }) {
                        break snapshot.unwrap();
                    }
                    if tokio::time::Instant::now() >= deadline {
                        let status = state.eq_backend.status(Some(&device.id)).await;
                        return Err(format!(
                            "应用身份下 Process Tap 未收到非静音 PCM；\
                             diagnostics={snapshot:?}；backend={}",
                            status.message
                        ));
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                };
                std::env::set_var("SOUNDMIXER_TEST_SILENCE_MS", "3000");
                let arm = state
                    .encoded_receiver_test
                    .arm(device.id.clone(), EncodedAudioCodec::Ac3)?;
                let playback_state = state.clone();
                let playback_task = tokio::task::spawn_blocking(move || {
                    playback_state.encoded_receiver_test.play(arm.token, true)
                });
                let monitor_started = tokio::time::Instant::now();
                let mut snapshots = Vec::<(u128, EqRealtimeDiagnostics)>::new();
                while !playback_task.is_finished() {
                    if let Some(diagnostics) =
                        state.eq_backend.realtime_diagnostics(Some(&device.id))
                    {
                        snapshots.push((monitor_started.elapsed().as_millis(), diagnostics));
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                let playback = playback_task
                    .await
                    .map_err(|error| format!("encoded playback task failed: {error}"))??;
                std::env::remove_var("SOUNDMIXER_TEST_SILENCE_MS");
                tokio::time::sleep(Duration::from_millis(400)).await;
                let resumed = state
                    .eq_backend
                    .realtime_diagnostics(Some(&device.id))
                    .ok_or_else(|| "Process Tap 在独占测试后不再运行".to_string())?;
                if snapshots.len() < 10 {
                    return Err("共存测试诊断采样不足".to_string());
                }
                let first = snapshots.first().unwrap().1;
                let last = snapshots.last().unwrap().1;
                let max_stall_ms = maximum_app_callback_stall_ms(&snapshots);
                let callback_delta = last.callback_count.saturating_sub(first.callback_count);
                let non_silent_delta = last
                    .non_silent_callback_count
                    .saturating_sub(first.non_silent_callback_count);
                if callback_delta == 0 {
                    return Err("HDMI 独占期间 Process Tap callback 完全停止".to_string());
                }
                if non_silent_delta == 0 {
                    return Err("HDMI 独占期间 Process Tap 未继续收到非静音 PCM".to_string());
                }
                if max_stall_ms > 500 {
                    return Err(format!(
                        "HDMI 独占期间 Process Tap callback 最长停顿 \
                         {max_stall_ms} ms"
                    ));
                }
                if resumed.callback_count <= last.callback_count {
                    return Err("退出 HDMI 独占后 Process Tap 未恢复 callback".to_string());
                }
                Ok(serde_json::json!({
                    "device": device.id,
                    "baseline": baseline,
                    "playback": playback,
                    "callback_delta": callback_delta,
                    "non_silent_callback_delta": non_silent_delta,
                    "maximum_callback_stall_ms": max_stall_ms,
                    "resumed": resumed,
                }))
            }
            .await;
            let _ = source.kill().await;
            let _ = source.wait().await;
            let _ = state.eq_backend.prepare_measurement().await;
            test
        }
        .await;
        std::env::remove_var("SOUNDMIXER_TEST_SILENCE_MS");
        let _ = std::fs::remove_file(&tone_path);
        let report = match result {
            Ok(details) => {
                serde_json::json!({ "ok": true, "details": details })
            }
            Err(error) => {
                serde_json::json!({ "ok": false, "error": error })
            }
        };
        if let Ok(contents) = serde_json::to_vec_pretty(&report) {
            let _ = std::fs::write(&report_path, contents);
        }
        app.exit(0);
    });
}

#[cfg(all(debug_assertions, target_os = "macos"))]
fn write_process_tap_smoke_tone(
    path: &std::path::Path,
    duration_seconds: u32,
) -> Result<(), String> {
    let specification = hound::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, specification)
        .map_err(|error| format!("无法创建共存测试 WAV: {error}"))?;
    let frames = specification.sample_rate * duration_seconds;
    for frame in 0..frames {
        let phase = std::f32::consts::TAU * 440.0 * frame as f32 / specification.sample_rate as f32;
        let sample = (phase.sin() * i16::MAX as f32 * 0.08) as i16;
        writer
            .write_sample(sample)
            .and_then(|_| writer.write_sample(sample))
            .map_err(|error| format!("无法写入共存测试 WAV: {error}"))?;
    }
    writer
        .finalize()
        .map_err(|error| format!("无法完成共存测试 WAV: {error}"))
}

#[cfg(all(debug_assertions, target_os = "macos"))]
fn maximum_app_callback_stall_ms(samples: &[(u128, EqRealtimeDiagnostics)]) -> u128 {
    let mut last_count = samples[0].1.callback_count;
    let mut last_change_ms = samples[0].0;
    let mut maximum = 0;
    for (elapsed_ms, diagnostics) in samples.iter().skip(1) {
        if diagnostics.callback_count != last_count {
            maximum = maximum.max(elapsed_ms.saturating_sub(last_change_ms));
            last_change_ms = *elapsed_ms;
            last_count = diagnostics.callback_count;
        }
    }
    maximum.max(samples.last().unwrap().0.saturating_sub(last_change_ms))
}

// Optional launch shortcut. Opens only the QR page, never starts playback.
#[tauri::command]
fn hdmi_pairing_output() -> Option<String> {
    std::env::args_os()
        .find_map(|value| {
            value
                .to_str()?
                .strip_prefix("--hdmi-phone=")
                .map(str::to_owned)
        })
        .filter(|name| !name.is_empty())
}

fn resolve_hf_model_path(resource_dir: Option<&std::path::Path>) -> Option<PathBuf> {
    const MODEL_FILE: &str = "north-star-hf-44k.onnx";
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = resource_dir {
        candidates.push(dir.join("models").join(MODEL_FILE));
        candidates.push(dir.join(MODEL_FILE));
        candidates.push(dir.join("resources").join("models").join(MODEL_FILE));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("models").join(MODEL_FILE));
            candidates.push(dir.join(MODEL_FILE));
            candidates.push(dir.join("resources").join("models").join(MODEL_FILE));
            // Development builds: <repo>/src-tauri/target/debug/<exe>
            candidates.push(
                dir.join("..")
                    .join("..")
                    .join("..")
                    .join("models")
                    .join(MODEL_FILE),
            );
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("models").join(MODEL_FILE));
        candidates.push(cwd.join("..").join("models").join(MODEL_FILE));
    }
    candidates.into_iter().find(|path| path.is_file())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let app_data = app_data_dir(app);
            let resource_dir = app.path().resource_dir().ok();
            // Register the neural high-frequency model for built-in upmix paths
            // (preview, Windows encoded output, macOS process tap).
            dsp_core::set_default_model_path(resolve_hf_model_path(resource_dir.as_deref()));
            std::fs::create_dir_all(&app_data)?;
            if let Ok(path) = app.path().app_data_dir() {
                diagnostic_log::init(path.join("diagnostic-logs"));
            }
            let profiles = ProfileStore::new(&app_data);
            let encoded_receiver_test = EncodedReceiverTestController::new(&app_data);
            let encoded_streaming = EncodedStreamingController::new(&app_data);
            if let Err(error) = encoded_receiver_test.recover_stale_output() {
                diagnostic_log::record("encoded_output_recovery", "failed", Default::default());
                eprintln!("encoded output startup recovery failed: {error}");
            }
            let local_pairing =
                tauri::async_runtime::block_on(LocalPairingServer::start(app_data.clone()));
            diagnostic_log::record(
                "mobile_pairing_start",
                if local_pairing.is_ok() { "completed" } else { "failed" },
                Default::default(),
            );
            let state = Arc::new(AppState {
                auth: AuthService::new(app_data.join("auth")),
                calibration: Mutex::new(None),
                correction: Mutex::new(None),
                user_eq: Mutex::new(Vec::new()),
                runtime_profile_name: Mutex::new(String::new()),
                eq_backend: create_system_eq_backend(app_data.clone(), resource_dir),
                measurement_store: MeasurementStore::new(&app_data),
                profiles,
                local_pairing,
                hdmi_operation: Arc::new(Mutex::new(())),
                #[cfg(target_os = "macos")]
                tone_status: std::sync::Mutex::new(serde_json::json!({"phase":"idle"})),
                encoded_receiver_test,
                encoded_streaming,
            });
            app.manage(state.clone());
            #[cfg(target_os = "macos")]
            if let Err(err) = local_ipc::start(&app_data, app.handle().clone()) {
                diagnostic_log::record("local_control_start", "failed", Default::default());
                eprintln!("SoundMixer local control unavailable: {err}");
            }
            #[cfg(all(debug_assertions, target_os = "macos"))]
            run_macos_process_tap_smoke(state.clone(), app_data.join("process-tap-smoke.json"));
            #[cfg(all(debug_assertions, target_os = "macos"))]
            run_macos_tap_hog_coexistence_smoke(
                app.handle().clone(),
                state.clone(),
                app_data.join("tap-hog-coexistence.json"),
            );
            let coexistence_smoke =
                std::env::var("SOUNDMIXER_RUN_TAP_HOG_APP_SMOKE").as_deref() == Ok("1");
            if !coexistence_smoke {
                tauri::async_runtime::spawn(async move {
                    if state.auth.require_pro().await.is_err() {
                        let _operation = state.hdmi_operation.clone().lock_owned().await;
                        let _ = state.eq_backend.set_enabled(false).await;
                    }
                });
            }
            create_tray(app)?;
            show_main_window(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_server_info,
            hdmi_pairing_output,
            hdmi_capture::save_hdmi_capture,
            get_platform_capabilities,
            get_output_devices,
            get_encoded_audio_capabilities,
            probe_encoded_audio_encoders,
            run_encoded_audio_self_test,
            arm_encoded_receiver_test,
            run_encoded_receiver_test,
            run_encoded_receiver_tone_test,
            record_encoded_receiver_observation,
            get_encoded_streaming_status,
            read_upmix_levels,
            audition_upmix_channel,
            start_pcm_upmix,
            start_encoded_streaming,
            stop_encoded_streaming,
            get_input_devices,
            import_microphone_calibration,
            play_level_calibration_signal,
            play_channel_verification_signal,
            play_subwoofer_test_signal,
            submit_auxiliary_measurement_recording,
            estimate_subwoofer_crossover_hz,
            analyze_subwoofer_integration,
            get_auth_status,
            get_auth_client_config,
            get_auth_capabilities,
            login,
            register,
            start_guest_session,
            accept_paired_auth,
            start_social_login,
            check_social_login,
            open_social_login_url,
            logout,
            create_payment_order,
            check_payment_order,
            create_measurement_session,
            get_measurement_recovery,
            mark_measurement_failed,
            clear_formal_measurements,
            play_room_scan_signal,
            submit_room_scan_recording,
            submit_ambient_recording,
            prepare_distance_test,
            play_distance_test_signal,
            submit_distance_recording,
            play_measurement_sweep,
            play_verification_sweep,
            play_verification_room_scan_signal,
            submit_measurement_recording,
            submit_verification_recording,
            generate_correction,
            get_eq_status,
            apply_correction,
            list_saved_profiles,
            save_current_profile,
            load_saved_profile,
            apply_saved_profile,
            delete_saved_profile,
            preview_upmix,
            set_correction_enabled,
            open_apo_device_selector,
        ])
        .run(tauri::generate_context!())
        .expect("无法启动调音专家");
}

#[cfg(test)]
mod application_tests {
    use super::*;
    use calibration::ChannelCalibrationResult;

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_capture_follows_default_or_explicit_source_without_fallback() {
        let output = |id: &str, is_default| AudioOutputDevice {
            id: id.into(),
            name: id.into(),
            is_default,
            sample_rate: 48_000,
            channels: 2,
            endpoint_id: None,
            apo_enabled: None,
            is_hdmi: id == "TV",
            is_usb: false,
            speaker_mask: None,
            speaker_positions: vec![],
        };
        let mut outputs = [output("TV", false), output("Mac", true)];
        assert_eq!(mac_capture_source(&outputs, None).unwrap().id, "Mac");
        assert_eq!(mac_capture_source(&outputs, Some("TV")).unwrap().id, "TV");
        assert!(mac_capture_source(&outputs, Some("missing")).is_err());
        outputs[1].sample_rate = 44_100;
        assert!(mac_capture_source(&outputs, None).is_err());
        outputs[1].is_default = false;
        assert!(mac_capture_source(&outputs, None).is_err());
        outputs[0].is_default = true;
        assert_eq!(mac_capture_source(&outputs, None).unwrap().id, "TV");
        outputs[0].channels = 6;
        assert!(mac_capture_source(&outputs, None).is_err());
    }

    #[test]
    fn hdmi_five_mapping() {
        let mut c = test_correction();
        let mut row = c.channel_results[0].clone();
        let ids = ["front-left", "front-right", "center", "surround-left", "surround-right"];
        c.channel_results = ids.iter().enumerate().map(|(i, id)| {
            row.id = id.to_string();
            row.output_channel = i;
            row.clone()
        }).collect();
        c.peq_channels = vec![vec![]; 5];
        c.delay_channels_ms = vec![0., 1., 2., 3., 4.];
        c.level_trim_channels_db = vec![0., -1., -2., -3., -4.];
        let config = dsp_core::UpmixConfig { lfe_enabled: true, ..Default::default() };
        let mut p = eq_profile("test".into(), "tv".into(), &c, ids.map(String::from).to_vec(), Some(config), &[]).unwrap();
        c.channel_results.swap(3, 4);
        assert!(map_hdmi_five(&mut p, &c).is_err());
        c.channel_results.swap(3, 4);
        map_hdmi_five(&mut p, &c).unwrap();
        assert_eq!(p.delay_channels_ms, [0., 1., 2., 0., 3., 4.]);
        assert_eq!(p.level_trim_channels_db, [0., -1., -2., 0., -3., -4.]);
        assert!(!p.upmix_config.unwrap().lfe_enabled);
        assert_eq!(p.channel_names[3], "LFE");
    }

    fn test_correction() -> CalibrationResult {
        let channel = |id: &str, output_channel: usize, is_lfe: bool| ChannelCalibrationResult {
            id: id.to_string(),
            label: id.to_string(),
            output_channel,
            is_lfe,
            measured_magnitude_db: vec![0.0; 3],
            target_magnitude_db: vec![0.0; 3],
            predicted_magnitude_db: vec![0.0; 3],
            residual_db: None,
        };
        CalibrationResult {
            session_id: "test".to_string(),
            listening_mode: ListeningMode::FixedPosition,
            frequencies_hz: vec![100.0, 1_000.0, 10_000.0],
            measured_magnitude_db: vec![0.0; 3],
            target_magnitude_db: vec![0.0; 3],
            predicted_magnitude_db: vec![0.0; 3],
            channel_results: vec![channel("left", 0, false), channel("lfe", 1, true)],
            peq_channels: vec![Vec::new(), Vec::new()],
            preamp_db: -3.0,
            fir_channels: Vec::new(),
            noise_profile: None,
            level_trim_channels_db: vec![0.0, 0.0],
            delay_channels_ms: vec![0.0, 0.0],
            distance_compensation: None,
        }
    }

    #[test]
    fn graphic_eq_applies_to_non_lfe_and_adds_headroom_bits_ut() {
        let correction = test_correction();
        let (channels, preamp) = effective_peq_and_preamp(
            &correction,
            &[GraphicEqBand {
                frequency_hz: 1_000.0,
                gain_db: 6.0,
            }],
        )
        .unwrap();

        assert_eq!(channels[0].len(), 1);
        assert!(channels[1].is_empty());
        assert!(preamp <= -6.9, "{preamp} dB");
    }

    #[test]
    fn verification_target_includes_non_lfe_user_tone_bits_ut() {
        let correction = correction_with_user_target(
            test_correction(),
            &[GraphicEqBand {
                frequency_hz: 10_000.0,
                gain_db: 3.0,
            }],
        )
        .unwrap();

        assert!(correction.channel_results[0].target_magnitude_db[2] > 2.5);
        assert_eq!(
            correction.channel_results[1].target_magnitude_db,
            vec![0.0; 3]
        );
    }

    #[test]
    fn graphic_eq_rejects_out_of_range_gain_bits_ut() {
        let error = effective_peq_and_preamp(
            &test_correction(),
            &[GraphicEqBand {
                frequency_hz: 1_000.0,
                gain_db: 6.5,
            }],
        )
        .unwrap_err();

        assert!(error.contains("无效频率或增益"));
    }

    #[test]
    fn neutral_upmix_profile_does_not_require_room_correction_bits_ut() {
        let profile = neutral_upmix_profile(
            "纯上混".to_string(),
            "hdmi".to_string(),
            6,
            dsp_core::UpmixConfig::default(),
        );

        assert_eq!(profile.peq_channels.len(), 6);
        assert!(profile.peq_channels.iter().all(Vec::is_empty));
        assert!(profile.fir_channels.is_empty());
        assert_eq!(profile.delay_channels_ms, vec![0.0; 6]);
        assert_eq!(profile.preamp_db, 0.0);
        assert!(profile.upmix_config.is_some());
    }

    fn profile_save_request(name: &str) -> SaveProfileRequest {
        SaveProfileRequest {
            name: name.to_string(),
            output_device_id: "{endpoint}".to_string(),
            output_device_name: "客厅 HDMI".to_string(),
            device_type: "5.1".to_string(),
            upmix_config: None,
            user_eq: Vec::new(),
            mark_active: false,
            profile_id: None,
            create_only: false,
            correction: None,
            channel_names: None,
        }
    }

    fn saved_profile_for_resolution(channel_names: Vec<String>) -> SavedProfile {
        SavedProfile {
            schema_version: 1,
            id: "saved-profile".to_string(),
            name: "晚间影院".to_string(),
            created_at: 1,
            updated_at: 1,
            output_device_id: "{endpoint}".to_string(),
            output_device_name: "客厅 HDMI".to_string(),
            device_type: "5.1".to_string(),
            listening_mode: ListeningMode::FixedPosition,
            upmix_config: None,
            user_eq: Vec::new(),
            channel_names,
            correction: test_correction(),
        }
    }

    #[test]
    fn profile_save_uses_request_correction_over_global_cache_ut() {
        let mut explicit = test_correction();
        explicit.session_id = "edited-object".to_string();
        explicit.preamp_db = -7.5;
        let mut stale_global = test_correction();
        stale_global.session_id = "stale-global".to_string();
        stale_global.preamp_db = -1.0;

        let mut request = profile_save_request("晚间影院·温暖");
        request.correction = Some(explicit);
        request.channel_names = Some(vec!["left".to_string(), "right".to_string()]);
        let existing = saved_profile_for_resolution(vec!["old-left".to_string(), "old-right".to_string()]);

        let (correction, channel_names) = resolve_profile_save_data(
            &request,
            Some(stale_global),
            Some(vec!["session-left".to_string(), "session-right".to_string()]),
            Some(&existing),
        )
        .unwrap();

        assert_eq!(correction.session_id, "edited-object");
        assert_eq!(correction.preamp_db, -7.5);
        assert_eq!(channel_names, vec!["left", "right"]);
    }

    #[test]
    fn profile_update_preserves_existing_channel_names_ut() {
        let mut edited = test_correction();
        edited.session_id = "edited-snapshot".to_string();
        let existing = saved_profile_for_resolution(vec![
            "studio-left".to_string(),
            "studio-right".to_string(),
        ]);
        let mut request = profile_save_request("晚间影院");
        request.profile_id = Some(existing.id.clone());
        request.correction = Some(edited);
        request.channel_names = Some(vec!["wrong-count".to_string()]);

        let (correction, channel_names) = resolve_profile_save_data(
            &request,
            Some(test_correction()),
            Some(vec!["session-left".to_string(), "session-right".to_string()]),
            Some(&existing),
        )
        .unwrap();

        assert_eq!(correction.session_id, "edited-snapshot");
        assert_eq!(channel_names, vec!["studio-left", "studio-right"]);
    }

    #[test]
    fn profile_save_resolves_session_and_default_channel_names_ut() {
        let mut request = profile_save_request("新方案");
        request.create_only = true;
        request.correction = Some(test_correction());

        let (_, session_names) = resolve_profile_save_data(
            &request,
            None,
            Some(vec!["dirac-left".to_string(), "dirac-right".to_string()]),
            None,
        )
        .unwrap();
        assert_eq!(session_names, vec!["dirac-left", "dirac-right"]);

        let (_, default_names) =
            resolve_profile_save_data(&request, None, Some(vec!["only-one".to_string()]), None)
                .unwrap();
        assert_eq!(default_names, vec!["L", "R"]);

        request.correction = None;
        let error = resolve_profile_save_data(&request, None, None, None).unwrap_err();
        assert!(error.contains("请先生成校正结果"));
    }
}
