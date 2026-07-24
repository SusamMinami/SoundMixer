#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio_output;
mod auth;
mod calibration;
mod microphone;
mod system_eq;

use audio_output::{
    list_output_devices, play_calibration_noise, play_mono_sweep, AudioOutputDevice,
};
use auth::{AccountPlan, AuthService, AuthStatus, PaymentOrder, PaymentProvider};
use calibration::{
    CalibrationRequest, CalibrationResult, CalibrationSession, ChannelLayout, MeasurementChannel,
    NoiseProfileSummary,
};
use microphone::{
    list_input_devices, parse_calibration_file, AudioInputDevice, MicrophoneCalibrationProfile,
};
use serde::Serialize;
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
}

#[derive(Debug, Clone, Serialize)]
struct MeasurementSessionInfo {
    id: String,
    sample_rate: u32,
    sweep_duration_seconds: f32,
    sweep_samples: Vec<f32>,
    channels: Vec<MeasurementChannel>,
}

#[derive(Debug, Clone, Serialize)]
struct ServerInfo {
    transport: String,
    secure_mobile_url: String,
    local_api_url: String,
}

#[tauri::command]
fn get_server_info() -> ServerInfo {
    let secure_mobile_url = configured_url(
        "TUNING_EXPERT_MOBILE_URL",
        option_env!("TUNING_EXPERT_MOBILE_URL"),
        "https://tuning-expert-mobile.soundmixer-lab.workers.dev",
    );
    let local_api_url = configured_url(
        "TUNING_EXPERT_SIGNALING_URL",
        option_env!("TUNING_EXPERT_SIGNALING_URL"),
        &secure_mobile_url,
    );
    ServerInfo {
        transport: "webrtc-datachannel".to_string(),
        secure_mobile_url,
        local_api_url,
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
    microphone_calibration: Option<MicrophoneCalibrationProfile>,
) -> Result<MeasurementSessionInfo, String> {
    state.auth.require_authenticated().await?;
    let (mut session, sweep_samples) = CalibrationSession::new(channel_layout)?;
    session.set_microphone_calibration(microphone_calibration);
    let info = MeasurementSessionInfo {
        id: session.id.clone(),
        sample_rate: session.sweep.sample_rate,
        sweep_duration_seconds: session.sweep.duration_seconds,
        sweep_samples,
        channels: session.channels.clone(),
    };
    *state.calibration.lock().await = Some(session);
    *state.correction.lock().await = None;
    Ok(info)
}

#[tauri::command]
async fn submit_ambient_recording(
    state: State<'_, Arc<AppState>>,
    sample_rate: u32,
    samples: Vec<f32>,
) -> Result<NoiseProfileSummary, String> {
    state.auth.require_authenticated().await?;
    let mut guard = state.calibration.lock().await;
    guard
        .as_mut()
        .ok_or_else(|| "请先创建测量会话".to_string())?
        .set_ambient_recording(sample_rate, samples)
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
    guard
        .as_mut()
        .ok_or_else(|| "测量会话不存在".to_string())?
        .add_recording(point, sample_rate, samples)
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
        })
        .await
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

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let app_data = app_data_dir(app);
            std::fs::create_dir_all(&app_data)?;
            let state = Arc::new(AppState {
                auth: AuthService::new(app_data.join("auth")),
                calibration: Mutex::new(None),
                correction: Mutex::new(None),
                eq_backend: create_system_eq_backend(app_data),
            });
            app.manage(state.clone());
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
            get_output_devices,
            get_input_devices,
            import_microphone_calibration,
            play_level_calibration_signal,
            get_auth_status,
            login,
            register,
            logout,
            create_payment_order,
            check_payment_order,
            create_measurement_session,
            submit_ambient_recording,
            play_measurement_sweep,
            submit_measurement_recording,
            generate_correction,
            get_eq_status,
            apply_correction,
            set_correction_enabled,
            open_apo_device_selector,
        ])
        .run(tauri::generate_context!())
        .expect("无法启动调音专家");
}
