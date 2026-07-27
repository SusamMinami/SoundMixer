#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio_output;
mod auth;
mod calibration;
mod local_pairing;
#[cfg(target_os = "macos")]
mod macos_process_tap;
mod measurement_store;
mod microphone;
mod platform;
mod profile_store;
mod system_eq;

use audio_output::{
    list_output_devices, play_calibration_noise, play_channel_verification_tone,
    play_distance_test as play_distance_probe, play_mono_sweep, play_room_scan_noise,
    play_stereo_sweep, AudioOutputDevice,
};
use auth::{
    AccountPlan, AuthService, AuthStatus, PaymentOrder, PaymentProvider, SocialLoginCheck,
    SocialLoginStart,
};
use calibration::{
    analyze_subwoofer_integration as analyze_subwoofer_response, estimate_subwoofer_crossover,
    CalibrationRequest, CalibrationResult, CalibrationSession, ChannelLayout,
    DistanceCompensationResult, ListeningMode, MeasurementChannel, NoiseProfileSummary,
    SubwooferIntegrationResult, VerificationChannelResult,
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
use profile_store::{ProfileStore, SaveProfileRequest, SavedProfile, SavedProfileSummary};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use system_eq::{
    create_system_eq_backend, open_equalizer_apo_device_selector, EqBackendStatus, EqProfile,
    SystemEqBackend,
};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, State};
use tokio::sync::Mutex;

struct AppState {
    auth: AuthService,
    calibration: Mutex<Option<CalibrationSession>>,
    correction: Mutex<Option<CalibrationResult>>,
    eq_backend: Box<dyn SystemEqBackend>,
    measurement_store: MeasurementStore,
    profiles: ProfileStore,
    local_pairing: Result<LocalPairingServer, String>,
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
    list_output_devices()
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

#[tauri::command]
async fn play_level_calibration_signal(
    state: State<'_, Arc<AppState>>,
    device_id: Option<String>,
) -> Result<(), String> {
    state.auth.require_authenticated().await?;
    tokio::task::spawn_blocking(move || play_calibration_noise(device_id.as_deref()))
        .await
        .map_err(|error| format!("音量校准播放任务失败: {error}"))?
}

#[tauri::command]
async fn play_channel_verification_signal(
    state: State<'_, Arc<AppState>>,
    channel: usize,
    device_id: Option<String>,
) -> Result<(), String> {
    state.auth.require_authenticated().await?;
    tokio::task::spawn_blocking(move || {
        play_channel_verification_tone(channel, device_id.as_deref())
    })
    .await
    .map_err(|error| format!("声道核对播放任务失败: {error}"))?
}

#[tauri::command]
async fn play_subwoofer_test_signal(
    state: State<'_, Arc<AppState>>,
    device_id: Option<String>,
) -> Result<(), String> {
    state.auth.require_authenticated().await?;
    let guard = state.calibration.lock().await;
    let session = guard
        .as_ref()
        .ok_or_else(|| "请先创建测量会话".to_string())?;
    let sweep = dsp_core::generate_log_sweep(session.sweep).map_err(|error| error.to_string())?;
    let sample_rate = session.sweep.sample_rate;
    drop(guard);
    tokio::task::spawn_blocking(move || play_stereo_sweep(sweep, sample_rate, device_id.as_deref()))
        .await
        .map_err(|error| format!("低音炮测试播放任务失败: {error}"))?
}

#[tauri::command]
async fn submit_auxiliary_measurement_recording(
    state: State<'_, Arc<AppState>>,
    sample_rate: u32,
    samples: Vec<f32>,
) -> Result<dsp_core::MeasurementResult, String> {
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
    match session.analyze_auxiliary_recording(sample_rate, samples) {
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
    }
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
async fn start_social_login(
    state: State<'_, Arc<AppState>>,
    provider: PaymentProvider,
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
            Some("open.weixin.qq.com" | "openauth.alipay.com")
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
async fn logout(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let _ = state.eq_backend.set_enabled(false).await;
    state.auth.logout().await?;
    *state.calibration.lock().await = None;
    *state.correction.lock().await = None;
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
    let claims = state.auth.require_authenticated().await?;
    state.eq_backend.prepare_measurement().await?;
    let (mut session, _) = CalibrationSession::new(channel_layout, listening_mode)?;
    session.set_microphone_calibration(microphone_calibration);
    state
        .measurement_store
        .start(&claims.user_id, context, &session)?;
    let info = measurement_session_info(&session, &state.measurement_store)?;
    *state.calibration.lock().await = Some(session);
    *state.correction.lock().await = None;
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
    state.auth.require_authenticated().await?;
    let mut guard = state.calibration.lock().await;
    let session = guard.as_mut().ok_or_else(|| "测量会话不存在".to_string())?;
    session.remove_measurement(measurement_key);
    state.measurement_store.record_failure(
        session,
        None,
        if room_scan {
            RawRecordingKind::RoomScan
        } else {
            RawRecordingKind::Measurement
        },
        Some(measurement_key),
        &error,
    )
}

#[tauri::command]
async fn clear_formal_measurements(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.auth.require_authenticated().await?;
    state.eq_backend.prepare_measurement().await?;
    let mut guard = state.calibration.lock().await;
    let session = guard.as_mut().ok_or_else(|| "测量会话不存在".to_string())?;
    state.measurement_store.clear_measurements(session)?;
    session.clear_measurements();
    drop(guard);
    *state.correction.lock().await = None;
    Ok(())
}

#[tauri::command]
async fn play_room_scan_signal(
    state: State<'_, Arc<AppState>>,
    channel: usize,
    duration_seconds: f32,
    device_id: Option<String>,
) -> Result<(), String> {
    state.auth.require_authenticated().await?;
    tokio::task::spawn_blocking(move || {
        play_room_scan_noise(duration_seconds, channel, device_id.as_deref())
    })
    .await
    .map_err(|error| format!("全屋扫描播放任务失败: {error}"))?
}

#[tauri::command]
async fn submit_room_scan_recording(
    state: State<'_, Arc<AppState>>,
    channel_index: usize,
    sample_rate: u32,
    samples: Vec<f32>,
) -> Result<dsp_core::MeasurementResult, String> {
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
    match session.add_room_scan_recording(channel_index, sample_rate, samples) {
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
    }
}

#[tauri::command]
async fn submit_ambient_recording(
    state: State<'_, Arc<AppState>>,
    sample_rate: u32,
    samples: Vec<f32>,
) -> Result<NoiseProfileSummary, String> {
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
    match session.set_ambient_recording(sample_rate, samples) {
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
    }
}

#[tauri::command]
async fn prepare_distance_test(
    state: State<'_, Arc<AppState>>,
) -> Result<DistanceTestInfo, String> {
    state.auth.require_authenticated().await?;
    let mut guard = state.calibration.lock().await;
    let session = guard
        .as_mut()
        .ok_or_else(|| "请先创建测量会话".to_string())?;
    let plan = session.prepare_distance_test()?;
    state.measurement_store.persist_state(session)?;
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
    state.auth.require_authenticated().await?;
    let plan = state
        .calibration
        .lock()
        .await
        .as_ref()
        .ok_or_else(|| "测量会话不存在".to_string())?
        .distance_test_plan()?;
    tokio::task::spawn_blocking(move || play_distance_probe(&plan, device_id.as_deref()))
        .await
        .map_err(|error| format!("距离测试播放任务失败: {error}"))?
}

#[tauri::command]
async fn submit_distance_recording(
    state: State<'_, Arc<AppState>>,
    sample_rate: u32,
    samples: Vec<f32>,
) -> Result<DistanceCompensationResult, String> {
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
    match session.add_distance_recording(sample_rate, samples) {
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
    }
}

#[tauri::command]
async fn play_measurement_sweep(
    state: State<'_, Arc<AppState>>,
    channel: usize,
    device_id: Option<String>,
) -> Result<(), String> {
    state.auth.require_authenticated().await?;
    let guard = state.calibration.lock().await;
    let session = guard
        .as_ref()
        .ok_or_else(|| "请先创建测量会话".to_string())?;
    let sweep = dsp_core::generate_log_sweep(session.sweep).map_err(|error| error.to_string())?;
    let sample_rate = session.sweep.sample_rate;
    drop(guard);
    tokio::task::spawn_blocking(move || {
        play_mono_sweep(sweep, sample_rate, channel, device_id.as_deref())
    })
    .await
    .map_err(|error| format!("扫频播放任务失败: {error}"))?
}

#[tauri::command]
async fn submit_measurement_recording(
    state: State<'_, Arc<AppState>>,
    point: u32,
    sample_rate: u32,
    samples: Vec<f32>,
) -> Result<dsp_core::MeasurementResult, String> {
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
    match session.add_recording(point, sample_rate, samples) {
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
    }
}

#[tauri::command]
async fn submit_verification_recording(
    state: State<'_, Arc<AppState>>,
    channel_index: usize,
    sample_rate: u32,
    samples: Vec<f32>,
) -> Result<VerificationChannelResult, String> {
    state.auth.require_pro().await?;
    let correction = state
        .correction
        .lock()
        .await
        .clone()
        .ok_or_else(|| "请先生成并应用校正".to_string())?;
    let guard = state.calibration.lock().await;
    let session = guard.as_ref().ok_or_else(|| "测量会话不存在".to_string())?;
    let raw = state.measurement_store.save_raw_recording(
        &session.id,
        RawRecordingKind::Verification,
        Some(channel_index as u32 + 1),
        sample_rate,
        &samples,
    )?;
    match session.analyze_verification_recording(&correction, channel_index, sample_rate, samples) {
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
    }
}

#[tauri::command]
async fn generate_correction(
    state: State<'_, Arc<AppState>>,
    request: CalibrationRequest,
) -> Result<CalibrationResult, String> {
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
    } else {
        result.peq_channels.iter_mut().for_each(Vec::clear);
        result.fir_channels.clear();
        *state.correction.lock().await = None;
    }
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
    state: State<'_, Arc<AppState>>,
    profile_name: String,
    output_device_id: Option<String>,
    upmix_config: Option<dsp_core::UpmixConfig>,
) -> Result<(), String> {
    state.auth.require_pro().await?;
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
    state
        .eq_backend
        .apply(&EqProfile {
            name: profile_name,
            output_device_id: Some(output_device_id),
            preamp_db: correction.preamp_db,
            peq_channels: correction.peq_channels.clone(),
            fir_channels: correction.fir_channels.clone(),
            channel_names,
            delay_channels_ms: correction.delay_channels_ms.clone(),
            upmix_config,
        })
        .await
}

#[tauri::command]
async fn list_saved_profiles(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<SavedProfileSummary>, String> {
    state.auth.require_authenticated().await?;
    state.profiles.list()
}

#[tauri::command]
async fn save_current_profile(
    state: State<'_, Arc<AppState>>,
    request: SaveProfileRequest,
) -> Result<SavedProfile, String> {
    state.auth.require_pro().await?;
    let correction = state
        .correction
        .lock()
        .await
        .clone()
        .ok_or_else(|| "请先生成校正结果".to_string())?;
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
        .unwrap_or_else(|| default_channel_names(correction.channel_results.len()));
    let mark_active = request.mark_active;
    let profile = state.profiles.save(request, correction, channel_names)?;
    if mark_active {
        state.profiles.set_active(&profile.id)?;
    }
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
    Ok(profile)
}

#[tauri::command]
async fn apply_saved_profile(
    state: State<'_, Arc<AppState>>,
    profile_id: String,
) -> Result<(), String> {
    state.auth.require_pro().await?;
    let profile = state.profiles.load(&profile_id)?;
    state
        .eq_backend
        .apply(&EqProfile {
            name: profile.name.clone(),
            output_device_id: Some(profile.output_device_id.clone()),
            preamp_db: profile.correction.preamp_db,
            peq_channels: profile.correction.peq_channels.clone(),
            fir_channels: profile.correction.fir_channels.clone(),
            channel_names: profile.channel_names.clone(),
            delay_channels_ms: profile.correction.delay_channels_ms.clone(),
            upmix_config: profile.upmix_config,
        })
        .await?;
    *state.correction.lock().await = Some(profile.correction);
    state.profiles.set_active(&profile_id)
}

#[tauri::command]
async fn delete_saved_profile(
    state: State<'_, Arc<AppState>>,
    profile_id: String,
) -> Result<(), String> {
    state.auth.require_authenticated().await?;
    state.profiles.delete(&profile_id)
}

#[tauri::command]
async fn preview_upmix(
    state: State<'_, Arc<AppState>>,
    config: dsp_core::UpmixConfig,
    stereo_samples: Vec<f32>,
) -> Result<UpmixPreview, String> {
    state.auth.require_authenticated().await?;
    if stereo_samples.len() > config.sample_rate as usize * 2 * 10 {
        return Err("上混预览最多处理 10 秒立体声".to_string());
    }
    let output =
        dsp_core::upmix_stereo(&stereo_samples, config).map_err(|error| error.to_string())?;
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
    state: State<'_, Arc<AppState>>,
    enabled: bool,
) -> Result<(), String> {
    state.auth.require_pro().await?;
    state.eq_backend.set_enabled(enabled).await
}

#[tauri::command]
async fn open_apo_device_selector(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.auth.require_authenticated().await?;
    open_equalizer_apo_device_selector()
}

fn create_tray(app: &tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "显示主窗口", true, None::<&str>)?;
    let enable = MenuItem::with_id(app, "enable", "启用校正", true, None::<&str>)?;
    let bypass = MenuItem::with_id(app, "bypass", "旁路校正", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &enable, &bypass, &quit])?;
    TrayIconBuilder::new()
        .tooltip("调音专家")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_main_window(app),
            "enable" => {
                let state = app.state::<Arc<AppState>>().inner().clone();
                tauri::async_runtime::spawn(async move {
                    if state.auth.require_pro().await.is_ok() {
                        let _ = state.eq_backend.set_enabled(true).await;
                    }
                });
            }
            "bypass" => {
                let state = app.state::<Arc<AppState>>().inner().clone();
                tauri::async_runtime::spawn(async move {
                    if state.auth.require_pro().await.is_ok() {
                        let _ = state.eq_backend.set_enabled(false).await;
                    }
                });
            }
            "quit" => app.exit(0),
            _ => {}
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

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let app_data = app_data_dir(app);
            let resource_dir = app.path().resource_dir().ok();
            std::fs::create_dir_all(&app_data)?;
            let profiles = ProfileStore::new(&app_data);
            let local_pairing =
                tauri::async_runtime::block_on(LocalPairingServer::start(app_data.clone()));
            let state = Arc::new(AppState {
                auth: AuthService::new(app_data.join("auth")),
                calibration: Mutex::new(None),
                correction: Mutex::new(None),
                eq_backend: create_system_eq_backend(app_data.clone(), resource_dir),
                measurement_store: MeasurementStore::new(&app_data),
                profiles,
                local_pairing,
            });
            app.manage(state.clone());
            #[cfg(all(debug_assertions, target_os = "macos"))]
            run_macos_process_tap_smoke(state.clone(), app_data.join("process-tap-smoke.json"));
            tauri::async_runtime::spawn(async move {
                if state.auth.require_pro().await.is_err() {
                    let _ = state.eq_backend.set_enabled(false).await;
                }
            });
            create_tray(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_server_info,
            get_platform_capabilities,
            get_output_devices,
            get_input_devices,
            import_microphone_calibration,
            play_level_calibration_signal,
            play_channel_verification_signal,
            play_subwoofer_test_signal,
            submit_auxiliary_measurement_recording,
            estimate_subwoofer_crossover_hz,
            analyze_subwoofer_integration,
            get_auth_status,
            login,
            register,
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
