#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    http::StatusCode,
    response::IntoResponse,
    routing::get,
    Router,
};
use futures_util::{sink::SinkExt, stream::StreamExt};
use serde::{Deserialize, Serialize};
use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tauri::{Manager, State as TauriState, SystemTray, SystemTrayEvent, SystemTrayMenu};
use tokio::sync::broadcast;

// 应用状态
#[derive(Debug, Clone)]
struct AppState {
    phone_connected: Arc<Mutex<bool>>,
    tx: broadcast::Sender<ServerMessage>,
    resource_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
enum ClientMessage {
    PhoneReady { sample_rate: u32 },
    AudioData {
        timestamp: u64,
        sample_rate: u32,
        data: Vec<i16>,
    },
    Pong,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
enum ServerMessage {
    StartMeasurement {
        config: MeasurementConfig,
    },
    StopMeasurement,
    MeasurementPoint {
        point: u32,
        total: u32,
        name: String,
    },
    MeasurementComplete,
    PhoneConnected {
        connected: bool,
    },
    Ping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MeasurementConfig {
    points: u32,
    sweep_duration: f32,
}

// 构建系统托盘
fn build_tray() -> SystemTray {
    let tray_menu = SystemTrayMenu::new()
        .add_item(tauri::CustomMenuItem::new("show", "显示主窗口"))
        .add_item(tauri::CustomMenuItem::new("enable", "启用调音"))
        .add_item(tauri::CustomMenuItem::new("disable", "禁用调音"))
        .add_separator()
        .add_item(tauri::CustomMenuItem::new("quit", "退出"));

    SystemTray::new().with_menu(tray_menu)
}

// 获取本机局域网IP
fn get_local_ip() -> Option<String> {
    use local_ip_address::local_ip;
    local_ip().ok().map(|ip| ip.to_string())
}

// WebSocket处理
async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(|socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: Arc<AppState>) {
    let (mut sender, mut receiver) = socket.split();
    let tx = state.tx.clone();
    let mut rx = tx.subscribe();

    // 标记手机已连接
    *state.phone_connected.lock().unwrap() = true;
    let _ = tx.send(ServerMessage::PhoneConnected { connected: true });

    // 转发服务器消息到WebSocket
    let mut send_task = tokio::spawn(async move {
        while let Ok(msg) = rx.recv().await {
            if let Ok(json) = serde_json::to_string(&msg) {
                if sender.send(Message::Text(json)).await.is_err() {
                    break;
                }
            }
        }
    });

    // 处理来自手机的消息
    let state_clone = state.clone();
    let mut recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            if let Message::Text(text) = msg {
                if let Ok(client_msg) = serde_json::from_str::<ClientMessage>(&text) {
                    match client_msg {
                        ClientMessage::PhoneReady { sample_rate } => {
                            println!("Phone ready, sample rate: {}", sample_rate);
                        }
                        ClientMessage::AudioData { data, .. } => {
                            // 处理音频数据（转发到DSP）
                            println!("Received audio data: {} samples", data.len());
                        }
                        ClientMessage::Pong => {}
                    }
                }
            }
        }
    });

    // 等待任意任务结束
    tokio::select! {
        _ = &mut send_task => recv_task.abort(),
        _ = &mut recv_task => send_task.abort(),
    };

    // 标记手机断开连接
    *state.phone_connected.lock().unwrap() = false;
    let _ = tx.send(ServerMessage::PhoneConnected { connected: false });
}

// 提供手机端Web App
async fn serve_mobile_web(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let index_path = state.resource_dir.join("mobile-web").join("index.html");
    match tokio::fs::read_to_string(&index_path).await {
        Ok(content) => (
            StatusCode::OK,
            [("content-type", "text/html; charset=utf-8")],
            content,
        ),
        Err(_) => (
            StatusCode::NOT_FOUND,
            [("content-type", "text/plain")],
            "Mobile web not found".to_string(),
        ),
    }
}

// Tauri命令：获取服务器信息
#[tauri::command]
fn get_server_info(state: TauriState<'_, Arc<AppState>>) -> (String, u16, String) {
    let ip = get_local_ip().unwrap_or_else(|| "127.0.0.1".to_string());
    let port = 8765;
    let url = format!("http://{}:{}/mobile", ip, port);
    (ip, port, url)
}

// Tauri命令：检查手机连接状态
#[tauri::command]
fn is_phone_connected(state: TauriState<'_, Arc<AppState>>) -> bool {
    *state.phone_connected.lock().unwrap()
}

// Tauri命令：开始测量
#[tauri::command]
async fn start_measurement(
    state: TauriState<'_, Arc<AppState>>,
    points: u32,
) -> Result<(), String> {
    let msg = ServerMessage::StartMeasurement {
        config: MeasurementConfig {
            points,
            sweep_duration: 5.0,
        },
    };
    state
        .tx
        .send(msg)
        .map_err(|e| format!("Send error: {}", e))?;
    Ok(())
}

// Tauri命令：发送测量点位进度
#[tauri::command]
async fn send_measurement_point(
    state: TauriState<'_, Arc<AppState>>,
    point: u32,
    total: u32,
    name: String,
) -> Result<(), String> {
    let msg = ServerMessage::MeasurementPoint { point, total, name };
    state
        .tx
        .send(msg)
        .map_err(|e| format!("Send error: {}", e))?;
    Ok(())
}

// Tauri命令：停止测量
#[tauri::command]
async fn stop_measurement(state: TauriState<'_, Arc<AppState>>) -> Result<(), String> {
    state
        .tx
        .send(ServerMessage::StopMeasurement)
        .map_err(|e| format!("Send error: {}", e))?;
    Ok(())
}

#[tokio::main]
async fn main() {
    // 初始化状态
    let (tx, _rx) = broadcast::channel(100);
    let resource_dir = dirs::resource_dir().unwrap_or_else(|_| PathBuf::from("."));
    
    // 开发模式下使用当前目录
    let resource_dir = if resource_dir.join("mobile-web").exists() {
        resource_dir
    } else {
        std::env::current_dir().unwrap_or_default()
    };

    let state = Arc::new(AppState {
        phone_connected: Arc::new(Mutex::new(false)),
        tx,
        resource_dir: resource_dir.clone(),
    });

    // 启动HTTP/WebSocket服务器
    let server_state = state.clone();
    let app = Router::new()
        .route("/ws", get(ws_handler))
        .route("/mobile", get(serve_mobile_web))
        .with_state(server_state);

    let addr = SocketAddr::from(([0, 0, 0, 0], 8765));
    println!("Mobile web server listening on http://0.0.0.0:8765/mobile");

    tauri::async_runtime::spawn(async move {
        let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
        axum::serve(listener, app).await.unwrap();
    });

    // 启动Tauri应用
    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .system_tray(build_tray())
        .on_system_tray_event(|app, event| match event {
            SystemTrayEvent::LeftClick { .. } => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            SystemTrayEvent::MenuItemClick { id, .. } => match id.as_str() {
                "show" => {
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }
                "enable" => println!("EQ enabled"),
                "disable" => println!("EQ disabled"),
                "quit" => app.exit(0),
                _ => {}
            },
            _ => {}
        })
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            get_server_info,
            is_phone_connected,
            start_measurement,
            send_measurement_point,
            stop_measurement
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
