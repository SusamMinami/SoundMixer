// Only expose the explicit local control protocol. Never forward arbitrary
// methods to Tauri's invoke handler, which also has account and license APIs.
use super::*;
use serde_json::{json, Value};
use tauri::{Emitter, Listener};

fn latest(dir: &std::path::Path) -> Result<Value, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    let (mtime, path, bytes) = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension()?.to_str()? != "wav" || !entry.file_type().ok()?.is_file() {
                return None;
            }
            let meta = entry.metadata().ok()?;
            Some((meta.modified().ok()?, path, meta.len()))
        })
        .max()
        .ok_or("没有 HDMI 录音")?;
    Ok(
        json!({"path":path,"bytes":bytes,"modified_ms":mtime.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis()}),
    )
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Tone {
    device: String,
    channel: String,
    duration: u32,
    frequency: u32,
    level: i32,
    confirm_low_volume: bool,
}

impl Tone {
    fn parse(v: &Value) -> Result<(Self, usize), String> {
        let t: Self = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        let index = match t.channel.as_str() {
            "FL" => 0,
            "FR" => 1,
            "C" => 2,
            "SL" => 4,
            "SR" => 5,
            _ => return Err("测试支持 FL/FR/C/SL/SR".into()),
        };
        if !t.confirm_low_volume
            || t.device.trim().is_empty()
            || !(1..=10).contains(&t.duration)
            || !(200..=2000).contains(&t.frequency)
            || !(-60..=-30).contains(&t.level)
        {
            return Err("请确认低音量并检查测试音参数".into());
        }
        Ok((t, index))
    }
}

fn start_tone(state: Arc<AppState>, params: &Value) -> Result<Value, String> {
    let (tone, channel) = Tone::parse(params)?;
    let guard = state
        .hdmi_operation
        .clone()
        .try_lock_owned()
        .map_err(|_| "HDMI 正忙")?;
    if !matches!(
        state.encoded_streaming.status().phase,
        EncodedStreamingPhase::Idle
    ) {
        return Err("请先停止上混再单独测试声道".into());
    }
    let caps = probe_encoded_audio_capabilities(Some(&tone.device))?;
    if caps.device_name != tone.device || !caps.supports_ac3_transport {
        return Err("未找到指定的 AC-3 输出".into());
    }
    let arm = state
        .encoded_receiver_test
        .arm(tone.device.clone(), EncodedAudioCodec::Ac3)?;
    let initial = json!({"phase":"running","test_id":uuid::Uuid::new_v4().to_string(),"device":tone.device,
        "channel":tone.channel,"duration":tone.duration,"level":tone.level,"frequency":tone.frequency});
    let mut status = initial.clone();
    *state.tone_status.lock().unwrap_or_else(|e| e.into_inner()) = initial.clone();
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        match state.encoded_receiver_test.play_with_tone(
            arm.token,
            true,
            Some((channel, tone.duration, tone.frequency, tone.level)),
        ) {
            Ok(report) => {
                status["phase"] = json!(if report.bytes_written == report.carrier_bytes as u64 {
                    "completed"
                } else {
                    "failed"
                });
                status["report"] = json!(report);
            }
            Err(e) => {
                status["phase"] = json!("failed");
                status["error"] = json!(e);
            }
        }
        *state.tone_status.lock().unwrap_or_else(|e| e.into_inner()) = status;
    });
    Ok(initial)
}

fn validate(method: &str, params: &Value) -> Result<(), String> {
    if method == "tone.play" {
        return Tone::parse(params).map(|_| ());
    }
    let once = params.get("confirm_low_volume");
    if once.is_some()
        && (!matches!(method, "upmix.start" | "measure.start") || once != Some(&Value::Bool(true)))
    {
        return Err("invalid confirmation".into());
    }
    let fields: &[&str] = match method {
        "tone.status" => &[],
        "devices" | "status" | "upmix.status" | "upmix.stop" | "measure.latest"
        | "measure.status" | "measure.finish" => &[],
        "measure.pair" => &["device"],
        "measure.prepare" | "measure.start" => &["position"],
        "upmix.prepare" if params.get("source").is_some() => {
            &["device", "preset", "cuts", "source"]
        }
        "upmix.start" if params.get("source").is_some() => &["device", "preset", "source"],
        "upmix.prepare" => &["device", "preset", "cuts"],
        "upmix.start" => &["device", "preset"],
        _ => return Err("unknown method".into()),
    };
    let obj = params.as_object().ok_or("expected params object")?;
    if obj.len() != fields.len() + usize::from(once.is_some())
        || fields.iter().any(|k| {
            obj.get(*k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
        })
    {
        return Err("invalid parameters".into());
    }
    if let Some(raw) = params["cuts"].as_str() {
        audition::validate(&serde_json::from_str(raw).map_err(|e| format!("invalid cuts: {e}"))?)?;
    }
    if let Some(pos) = params["position"].as_str() {
        if !matches!(pos, "center" | "front" | "back" | "left" | "right") {
            return Err("invalid position".into());
        }
    }
    if let Some(mode) = params["preset"].as_str() {
        if !matches!(mode, "music" | "movie" | "ambience") {
            return Err("invalid preset".into());
        }
    }
    Ok(())
}

// Remove the reply listener on cancellation, failed delivery and timeout alike.
struct ReplyGuard(AppHandle, tauri::EventId);
impl Drop for ReplyGuard {
    fn drop(&mut self) {
        self.0.unlisten(self.1);
    }
}

async fn ui(app: &AppHandle, method: &str, params: &Value) -> Result<Value, String> {
    let reply = format!("soundmixer-reply-{}", uuid::Uuid::new_v4());
    let (tx, rx) = tokio::sync::oneshot::channel();
    let id = app.once(reply.clone(), move |event| {
        let _ = tx.send(event.payload().to_owned());
    });
    let _guard = ReplyGuard(app.clone(), id);
    let expires = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        + 2500;
    app.emit_to(
        "main",
        "soundmixer-control",
        json!({"method":method,"params":params,"reply":reply,"expires":expires}),
    )
    .map_err(|e| e.to_string())?;
    let raw = tokio::time::timeout(std::time::Duration::from_secs(4), rx)
        .await
        .map_err(|_| "界面响应超时，请检查状态，勿自动重试播放")?
        .map_err(|_| "界面已断开")?;
    let msg: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    if let Some(err) = msg["error"].as_str() {
        return Err(err.into());
    }
    Ok(msg["result"].clone())
}

pub(super) async fn ipc_dispatch(app: AppHandle, request: Value) -> Result<Value, String> {
    let method = request["method"].as_str().ok_or("invalid method")?;
    let params = &request["params"];
    validate(method, params)?;
    let state = app.state::<Arc<AppState>>();
    match method {
        "tone.play" => start_tone(state.inner().clone(), params),
        "tone.status" => Ok(state
            .tone_status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()),
        "devices" => {
            // CoreAudio's device list has no Windows endpoint form-factor metadata.
            let devices: Vec<_> = get_output_devices()?.into_iter().map(|d| {
                let ac3 = probe_encoded_audio_capabilities(Some(&d.id)).ok().map(|c| c.supports_ac3_transport);
                json!({"id":d.id,"name":d.name,"is_default":d.is_default,"channels":d.channels,"sample_rate":d.sample_rate,"supports_ac3_transport":ac3})
            }).collect();
            Ok(json!(devices))
        }
        "measure.latest" => latest(
            &app.path()
                .app_data_dir()
                .map_err(|e| e.to_string())?
                .join("measurements/hdmi-50"),
        ),
        "upmix.status" => Ok(json!(state.encoded_streaming.status())),
        "upmix.stop" => Ok(json!(stop_encoded_streaming(state).await?)),
        "status" => {
            let view = ui(&app, method, params).await?;
            Ok(json!({
                "pid":std::process::id(),
                "version":app.package_info().version.to_string(),
                "upmix":state.encoded_streaming.status(),
                "panel":view["panel"],
                "measurement":view["measurement"]
            }))
        }
        "measure.pair" | "upmix.prepare" => {
            if !matches!(
                state.encoded_streaming.status().phase,
                EncodedStreamingPhase::Idle
            ) {
                return Err("请先停止 HDMI 上混".into());
            }
            let device = params["device"].as_str().unwrap();
            if !get_output_devices()?.iter().any(|d| d.id == device)
                || !probe_encoded_audio_capabilities(Some(device))?.supports_ac3_transport
            {
                return Err("未找到支持 AC-3 的指定输出".into());
            }
            let result = ui(&app, method, params).await?;
            show_main_window(&app);
            Ok(result)
        }
        _ => ui(&app, method, params).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_shot_and_tones() {
        let mut p = json!({"device":"LG","channel":"C","frequency":600,"level":-48,"duration":3,"confirm_low_volume":true});
        assert_eq!(Tone::parse(&p).unwrap().1, 2);
        for (key, value) in [
            ("level", json!(-29)),
            ("channel", json!("LFE")),
            ("duration", json!(0)),
            ("frequency", json!(2001)),
            ("confirm_low_volume", json!(false)),
            ("extra", json!(true)),
        ] {
            let mut bad = p.clone();
            bad[key] = value;
            assert!(validate("tone.play", &bad).is_err());
        }
        p.as_object_mut().unwrap().remove("confirm_low_volume");
        assert!(validate("tone.play", &p).is_err());
        assert!(validate(
            "measure.start",
            &json!({"position":"center","confirm_low_volume":true})
        )
        .is_ok());
        assert!(validate(
            "upmix.start",
            &json!({"device":"LG","preset":"movie","confirm_low_volume":"true"})
        )
        .is_err());
        assert!(validate("upmix.stop", &json!({"confirm_low_volume":true})).is_err());
    }
    #[test]
    fn allowlist() {
        assert!(validate("measure.start", &json!({"position":"center"})).is_ok());
        for (m, p) in [
            (
                "measure.start",
                json!({"position":"center","confirmed":true}),
            ),
            ("measure.prepare", json!({"position":"oops"})),
            ("login", json!({})),
            ("upmix.start", json!({"device":"x","preset":"bad"})),
            ("devices", json!(null)),
        ] {
            assert!(validate(m, &p).is_err());
        }
    }
}
