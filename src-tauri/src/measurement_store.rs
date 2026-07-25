use crate::calibration::{
    CalibrationSession, CalibrationSessionState, ListeningMode, MeasurementChannel,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const SCHEMA_VERSION: u32 = 1;
const MAX_RAW_SECONDS: usize = 60;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeasurementSessionContext {
    pub device_type: String,
    pub output_device_id: Option<String>,
    pub connection_mode: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RawRecordingKind {
    Ambient,
    Auxiliary,
    Distance,
    Measurement,
    RoomScan,
    Verification,
}

impl RawRecordingKind {
    fn slug(self) -> &'static str {
        match self {
            Self::Ambient => "ambient",
            Self::Auxiliary => "auxiliary",
            Self::Distance => "distance",
            Self::Measurement => "measurement",
            Self::RoomScan => "room-scan",
            Self::Verification => "verification",
        }
    }

    fn is_retriable_measurement(self) -> bool {
        matches!(self, Self::Measurement | Self::RoomScan)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RawRecordingStatus {
    Pending,
    Accepted,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawRecordingInfo {
    pub id: String,
    pub kind: RawRecordingKind,
    pub measurement_key: Option<u32>,
    pub attempt: u32,
    pub file_name: String,
    pub sample_rate: u32,
    pub sample_count: usize,
    pub duration_seconds: f32,
    pub bytes: u64,
    pub status: RawRecordingStatus,
    pub error: Option<String>,
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FailedMeasurementInfo {
    pub measurement_key: u32,
    pub point_index: Option<usize>,
    pub channel_index: usize,
    pub channel_label: String,
    pub attempt: u32,
    pub error: String,
    pub failed_at: u64,
}

pub struct LoadedMeasurementSession {
    pub session: CalibrationSession,
    pub context: MeasurementSessionContext,
    pub updated_at: u64,
    pub failed_measurements: Vec<FailedMeasurementInfo>,
    pub raw_recordings: Vec<RawRecordingInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MeasurementManifest {
    schema_version: u32,
    owner_user_id: String,
    context: MeasurementSessionContext,
    created_at: u64,
    updated_at: u64,
    state: CalibrationSessionState,
    completed_measurement_keys: BTreeSet<u32>,
    failed_measurements: BTreeMap<u32, FailedMeasurementInfo>,
    raw_recordings: Vec<RawRecordingInfo>,
}

pub struct MeasurementStore {
    root: PathBuf,
}

impl MeasurementStore {
    pub fn new(app_data_dir: &Path) -> Self {
        Self {
            root: app_data_dir.join("measurements"),
        }
    }

    pub fn start(
        &self,
        owner_user_id: &str,
        context: MeasurementSessionContext,
        session: &CalibrationSession,
    ) -> Result<(), String> {
        validate_user_id(owner_user_id)?;
        validate_session_id(&session.id)?;
        let now = unix_timestamp();
        let directory = self.session_directory(&session.id);
        std::fs::create_dir_all(directory.join("raw"))
            .map_err(|error| format!("无法创建原始录音目录: {error}"))?;
        std::fs::create_dir_all(directory.join("results"))
            .map_err(|error| format!("无法创建测量结果目录: {error}"))?;
        let manifest = MeasurementManifest {
            schema_version: SCHEMA_VERSION,
            owner_user_id: owner_user_id.to_string(),
            context,
            created_at: now,
            updated_at: now,
            state: session.persistent_state(),
            completed_measurement_keys: BTreeSet::new(),
            failed_measurements: BTreeMap::new(),
            raw_recordings: Vec::new(),
        };
        self.write_manifest(&manifest)?;
        self.write_latest(owner_user_id, &session.id)
    }

    pub fn load_latest(
        &self,
        owner_user_id: &str,
    ) -> Result<Option<LoadedMeasurementSession>, String> {
        validate_user_id(owner_user_id)?;
        let latest_path = self.latest_path(owner_user_id);
        let session_id = match std::fs::read_to_string(&latest_path) {
            Ok(value) => value.trim().to_string(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("无法读取可恢复测量会话: {error}")),
        };
        validate_session_id(&session_id)?;
        let mut manifest = self.read_manifest(&session_id)?;
        if manifest.owner_user_id != owner_user_id {
            return Err("可恢复测量会话不属于当前账户".to_string());
        }
        if self.recover_pending_attempts(&mut manifest) {
            self.write_manifest(&manifest)?;
        }
        let mut measurements = BTreeMap::new();
        for key in &manifest.completed_measurement_keys {
            let path = self.result_path(&session_id, *key);
            let contents =
                std::fs::read(&path).map_err(|error| format!("无法读取测量结果 {key}: {error}"))?;
            let result = serde_json::from_slice(&contents)
                .map_err(|error| format!("测量结果 {key} 已损坏: {error}"))?;
            measurements.insert(*key, result);
        }
        Ok(Some(LoadedMeasurementSession {
            session: CalibrationSession::restore(manifest.state, measurements),
            context: manifest.context,
            updated_at: manifest.updated_at,
            failed_measurements: manifest.failed_measurements.into_values().collect(),
            raw_recordings: manifest.raw_recordings,
        }))
    }

    pub fn save_raw_recording(
        &self,
        session_id: &str,
        kind: RawRecordingKind,
        measurement_key: Option<u32>,
        sample_rate: u32,
        samples: &[f32],
    ) -> Result<RawRecordingInfo, String> {
        validate_session_id(session_id)?;
        validate_raw_recording(sample_rate, samples)?;
        let mut manifest = self.read_manifest(session_id)?;
        let attempt = manifest
            .raw_recordings
            .iter()
            .filter(|recording| {
                recording.kind == kind && recording.measurement_key == measurement_key
            })
            .count() as u32
            + 1;
        let key_suffix = measurement_key
            .map(|key| format!("-{key:03}"))
            .unwrap_or_default();
        let file_name = format!(
            "{}{}-attempt-{attempt:02}-{}.wav",
            kind.slug(),
            key_suffix,
            Uuid::new_v4()
        );
        let path = self
            .session_directory(session_id)
            .join("raw")
            .join(&file_name);
        write_float_wav_atomically(&path, sample_rate, samples)?;
        let info = RawRecordingInfo {
            id: Uuid::new_v4().to_string(),
            kind,
            measurement_key,
            attempt,
            file_name,
            sample_rate,
            sample_count: samples.len(),
            duration_seconds: samples.len() as f32 / sample_rate as f32,
            bytes: std::fs::metadata(&path)
                .map(|value| value.len())
                .unwrap_or(0),
            status: RawRecordingStatus::Pending,
            error: None,
            created_at: unix_timestamp(),
        };
        manifest.updated_at = unix_timestamp();
        manifest.raw_recordings.push(info.clone());
        self.write_manifest(&manifest)?;
        Ok(info)
    }

    pub fn record_success(
        &self,
        session: &CalibrationSession,
        raw_recording_id: &str,
        measurement_key: Option<u32>,
    ) -> Result<(), String> {
        let mut manifest = self.read_manifest(&session.id)?;
        manifest.state = session.persistent_state();
        manifest.updated_at = unix_timestamp();
        update_raw_status(
            &mut manifest,
            raw_recording_id,
            RawRecordingStatus::Accepted,
            None,
        )?;
        if let Some(key) = measurement_key {
            let result = session
                .measurements
                .get(&key)
                .ok_or_else(|| format!("测量结果 {key} 不存在"))?;
            write_json_atomically(&self.result_path(&session.id, key), result)?;
            manifest.completed_measurement_keys.insert(key);
            manifest.failed_measurements.remove(&key);
        }
        self.write_manifest(&manifest)
    }

    pub fn record_failure(
        &self,
        session: &CalibrationSession,
        raw_recording_id: Option<&str>,
        kind: RawRecordingKind,
        measurement_key: Option<u32>,
        error: &str,
    ) -> Result<(), String> {
        let mut manifest = self.read_manifest(&session.id)?;
        manifest.state = session.persistent_state();
        manifest.updated_at = unix_timestamp();
        if let Some(raw_recording_id) = raw_recording_id {
            update_raw_status(
                &mut manifest,
                raw_recording_id,
                RawRecordingStatus::Failed,
                Some(error),
            )?;
        }
        if kind.is_retriable_measurement() {
            if let Some(key) = measurement_key {
                manifest.completed_measurement_keys.remove(&key);
                let _ = std::fs::remove_file(self.result_path(&session.id, key));
                let attempt = manifest
                    .raw_recordings
                    .iter()
                    .filter(|recording| {
                        recording.kind == kind && recording.measurement_key == Some(key)
                    })
                    .map(|recording| recording.attempt)
                    .max()
                    .unwrap_or(1);
                manifest
                    .failed_measurements
                    .insert(key, failed_measurement(session, key, attempt, error));
            }
        }
        self.write_manifest(&manifest)
    }

    pub fn persist_state(&self, session: &CalibrationSession) -> Result<(), String> {
        let mut manifest = self.read_manifest(&session.id)?;
        manifest.state = session.persistent_state();
        manifest.updated_at = unix_timestamp();
        self.write_manifest(&manifest)
    }

    pub fn clear_measurements(&self, session: &CalibrationSession) -> Result<(), String> {
        let mut manifest = self.read_manifest(&session.id)?;
        let completed_keys = manifest.completed_measurement_keys.clone();
        manifest.state = session.persistent_state();
        manifest.completed_measurement_keys.clear();
        manifest.failed_measurements.clear();
        manifest.updated_at = unix_timestamp();
        self.write_manifest(&manifest)?;
        for key in completed_keys {
            let _ = std::fs::remove_file(self.result_path(&session.id, key));
        }
        Ok(())
    }

    pub fn session_directory_path(&self, session_id: &str) -> Result<String, String> {
        validate_session_id(session_id)?;
        Ok(self
            .session_directory(session_id)
            .to_string_lossy()
            .into_owned())
    }

    fn recover_pending_attempts(&self, manifest: &mut MeasurementManifest) -> bool {
        let pending: Vec<(String, RawRecordingKind, Option<u32>, u32)> = manifest
            .raw_recordings
            .iter()
            .filter(|recording| recording.status == RawRecordingStatus::Pending)
            .map(|recording| {
                (
                    recording.id.clone(),
                    recording.kind,
                    recording.measurement_key,
                    recording.attempt,
                )
            })
            .collect();
        if pending.is_empty() {
            return false;
        }
        let message = "应用在录音分析完成前中断，请单独重测该声道";
        for (id, kind, key, attempt) in pending {
            if let Some(recording) = manifest
                .raw_recordings
                .iter_mut()
                .find(|recording| recording.id == id)
            {
                recording.status = RawRecordingStatus::Failed;
                recording.error = Some(message.to_string());
            }
            if kind.is_retriable_measurement() {
                if let Some(key) = key {
                    manifest.completed_measurement_keys.remove(&key);
                    manifest.failed_measurements.insert(
                        key,
                        failed_measurement_from_state(&manifest.state, key, attempt, message),
                    );
                }
            }
        }
        manifest.updated_at = unix_timestamp();
        true
    }

    fn read_manifest(&self, session_id: &str) -> Result<MeasurementManifest, String> {
        let path = self.manifest_path(session_id);
        let contents = std::fs::read(&path)
            .or_else(|primary_error| std::fs::read(backup_path(&path)).map_err(|_| primary_error))
            .map_err(|error| format!("无法读取测量会话清单: {error}"))?;
        let manifest: MeasurementManifest = serde_json::from_slice(&contents)
            .map_err(|error| format!("测量会话清单已损坏: {error}"))?;
        if manifest.schema_version != SCHEMA_VERSION || manifest.state.id != session_id {
            return Err("测量会话版本或标识不兼容".to_string());
        }
        Ok(manifest)
    }

    fn write_manifest(&self, manifest: &MeasurementManifest) -> Result<(), String> {
        let directory = self.session_directory(&manifest.state.id);
        std::fs::create_dir_all(&directory)
            .map_err(|error| format!("无法创建测量会话目录: {error}"))?;
        write_json_atomically(&directory.join("manifest.json"), manifest)
    }

    fn write_latest(&self, owner_user_id: &str, session_id: &str) -> Result<(), String> {
        let path = self.latest_path(owner_user_id);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("无法创建测量索引目录: {error}"))?;
        }
        let temporary = path.with_extension("tmp");
        std::fs::write(&temporary, session_id)
            .map_err(|error| format!("无法写入测量会话索引: {error}"))?;
        replace_file(&temporary, &path)
    }

    fn latest_path(&self, owner_user_id: &str) -> PathBuf {
        self.root
            .join("users")
            .join(format!("{owner_user_id}.latest"))
    }

    fn session_directory(&self, session_id: &str) -> PathBuf {
        self.root.join("sessions").join(session_id)
    }

    fn manifest_path(&self, session_id: &str) -> PathBuf {
        self.session_directory(session_id).join("manifest.json")
    }

    fn result_path(&self, session_id: &str, key: u32) -> PathBuf {
        self.session_directory(session_id)
            .join("results")
            .join(format!("{key:03}.json"))
    }
}

fn failed_measurement(
    session: &CalibrationSession,
    key: u32,
    attempt: u32,
    error: &str,
) -> FailedMeasurementInfo {
    failed_measurement_parts(
        session.listening_mode,
        &session.channels,
        key,
        attempt,
        error,
    )
}

fn failed_measurement_from_state(
    state: &CalibrationSessionState,
    key: u32,
    attempt: u32,
    error: &str,
) -> FailedMeasurementInfo {
    failed_measurement_parts(state.listening_mode, &state.channels, key, attempt, error)
}

fn failed_measurement_parts(
    listening_mode: ListeningMode,
    channels: &[MeasurementChannel],
    key: u32,
    attempt: u32,
    error: &str,
) -> FailedMeasurementInfo {
    let channel_count = channels.len().max(1);
    let zero_based = key.saturating_sub(1) as usize;
    let channel_index = zero_based % channel_count;
    FailedMeasurementInfo {
        measurement_key: key,
        point_index: (listening_mode == ListeningMode::FixedPosition)
            .then_some(zero_based / channel_count + 1),
        channel_index,
        channel_label: channels
            .get(channel_index)
            .map(|channel| channel.label.clone())
            .unwrap_or_else(|| format!("声道 {}", channel_index + 1)),
        attempt,
        error: error.to_string(),
        failed_at: unix_timestamp(),
    }
}

fn update_raw_status(
    manifest: &mut MeasurementManifest,
    id: &str,
    status: RawRecordingStatus,
    error: Option<&str>,
) -> Result<(), String> {
    let recording = manifest
        .raw_recordings
        .iter_mut()
        .find(|recording| recording.id == id)
        .ok_or_else(|| "原始录音清单项不存在".to_string())?;
    recording.status = status;
    recording.error = error.map(str::to_string);
    Ok(())
}

fn validate_raw_recording(sample_rate: u32, samples: &[f32]) -> Result<(), String> {
    if !(8_000..=192_000).contains(&sample_rate) {
        return Err("原始录音采样率必须在 8 kHz 至 192 kHz 之间".to_string());
    }
    if samples.len() > sample_rate as usize * MAX_RAW_SECONDS {
        return Err(format!("原始录音不能超过 {MAX_RAW_SECONDS} 秒"));
    }
    if samples.iter().any(|sample| !sample.is_finite()) {
        return Err("原始录音包含无效采样值".to_string());
    }
    Ok(())
}

fn validate_user_id(value: &str) -> Result<(), String> {
    if value.is_empty()
        || value.len() > 128
        || !value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        return Err("账户 ID 无效".to_string());
    }
    Ok(())
}

fn validate_session_id(value: &str) -> Result<(), String> {
    Uuid::parse_str(value)
        .map(|_| ())
        .map_err(|_| "测量会话 ID 无效".to_string())
}

fn write_float_wav_atomically(
    path: &Path,
    sample_rate: u32,
    samples: &[f32],
) -> Result<(), String> {
    let temporary = path.with_extension("wav.tmp");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(&temporary, spec)
        .map_err(|error| format!("无法创建原始 WAV: {error}"))?;
    for sample in samples {
        writer
            .write_sample(*sample)
            .map_err(|error| format!("无法写入原始 WAV: {error}"))?;
    }
    writer
        .finalize()
        .map_err(|error| format!("无法完成原始 WAV: {error}"))?;
    replace_file(&temporary, path)
}

fn write_json_atomically<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let temporary = path.with_extension("json.tmp");
    let contents =
        serde_json::to_vec(value).map_err(|error| format!("无法序列化测量数据: {error}"))?;
    std::fs::write(&temporary, contents)
        .map_err(|error| format!("无法写入临时测量文件: {error}"))?;
    replace_file(&temporary, path)
}

fn replace_file(temporary: &Path, destination: &Path) -> Result<(), String> {
    #[cfg(not(target_os = "windows"))]
    {
        std::fs::rename(temporary, destination)
            .map_err(|error| format!("无法提交测量文件: {error}"))
    }
    #[cfg(target_os = "windows")]
    {
        let backup = backup_path(destination);
        if destination.exists() {
            let _ = std::fs::remove_file(&backup);
            std::fs::rename(destination, &backup)
                .map_err(|error| format!("无法备份旧测量文件: {error}"))?;
        }
        if let Err(error) = std::fs::rename(temporary, destination) {
            if backup.exists() {
                let _ = std::fs::rename(&backup, destination);
            }
            return Err(format!("无法提交测量文件: {error}"));
        }
        let _ = std::fs::remove_file(backup);
        Ok(())
    }
}

fn backup_path(path: &Path) -> PathBuf {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| format!("{value}.bak"))
        .unwrap_or_else(|| "bak".to_string());
    path.with_extension(extension)
}

fn unix_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calibration::{ChannelLayout, ListeningMode};
    use dsp_core::MeasurementResult;

    fn measurement() -> MeasurementResult {
        MeasurementResult {
            sample_rate: 48_000,
            sweep_offset_samples: 10,
            impulse_response: vec![1.0, 0.0],
            frequencies_hz: vec![100.0, 1_000.0],
            magnitude_db: vec![0.0, -1.0],
            residual_db: None,
        }
    }

    #[test]
    fn session_round_trip_keeps_raw_results_and_failures_bits_ut() {
        let root = std::env::temp_dir().join(format!("measurement-store-{}", Uuid::new_v4()));
        let store = MeasurementStore::new(&root);
        let (mut session, _) =
            CalibrationSession::new(ChannelLayout::Stereo, ListeningMode::FixedPosition).unwrap();
        store
            .start(
                "user-1",
                MeasurementSessionContext {
                    device_type: "wired".to_string(),
                    output_device_id: Some("output".to_string()),
                    connection_mode: "web".to_string(),
                },
                &session,
            )
            .unwrap();
        let raw = store
            .save_raw_recording(
                &session.id,
                RawRecordingKind::Measurement,
                Some(1),
                48_000,
                &[0.0; 128],
            )
            .unwrap();
        session.measurements.insert(1, measurement());
        store.record_success(&session, &raw.id, Some(1)).unwrap();

        let restored = store.load_latest("user-1").unwrap().unwrap();
        assert!(restored.session.measurements.contains_key(&1));
        assert_eq!(
            restored.raw_recordings[0].status,
            RawRecordingStatus::Accepted
        );

        let failed_raw = store
            .save_raw_recording(
                &session.id,
                RawRecordingKind::Measurement,
                Some(1),
                48_000,
                &[0.0; 128],
            )
            .unwrap();
        session.remove_measurement(1);
        store
            .record_failure(
                &session,
                Some(&failed_raw.id),
                RawRecordingKind::Measurement,
                Some(1),
                "信号不足",
            )
            .unwrap();
        let restored = store.load_latest("user-1").unwrap().unwrap();
        assert!(!restored.session.measurements.contains_key(&1));
        assert_eq!(restored.failed_measurements[0].measurement_key, 1);
        assert_eq!(restored.raw_recordings.len(), 2);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn pending_attempt_is_marked_failed_after_restart_bits_ut() {
        let root = std::env::temp_dir().join(format!("measurement-store-{}", Uuid::new_v4()));
        let store = MeasurementStore::new(&root);
        let (session, _) =
            CalibrationSession::new(ChannelLayout::Stereo, ListeningMode::WholeRoom).unwrap();
        store
            .start(
                "user-2",
                MeasurementSessionContext {
                    device_type: "wired".to_string(),
                    output_device_id: None,
                    connection_mode: "web".to_string(),
                },
                &session,
            )
            .unwrap();
        store
            .save_raw_recording(
                &session.id,
                RawRecordingKind::RoomScan,
                Some(1),
                48_000,
                &[0.0; 128],
            )
            .unwrap();
        let restored = store.load_latest("user-2").unwrap().unwrap();
        assert_eq!(
            restored.raw_recordings[0].status,
            RawRecordingStatus::Failed
        );
        assert_eq!(restored.failed_measurements[0].channel_index, 0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn clearing_measurements_removes_recovery_results_and_failures_bits_ut() {
        let root = std::env::temp_dir().join(format!("measurement-store-{}", Uuid::new_v4()));
        let store = MeasurementStore::new(&root);
        let (mut session, _) =
            CalibrationSession::new(ChannelLayout::Stereo, ListeningMode::FixedPosition).unwrap();
        store
            .start(
                "user-3",
                MeasurementSessionContext {
                    device_type: "wired".to_string(),
                    output_device_id: Some("output".to_string()),
                    connection_mode: "web".to_string(),
                },
                &session,
            )
            .unwrap();
        let raw = store
            .save_raw_recording(
                &session.id,
                RawRecordingKind::Measurement,
                Some(1),
                48_000,
                &[0.0; 128],
            )
            .unwrap();
        session.measurements.insert(1, measurement());
        store.record_success(&session, &raw.id, Some(1)).unwrap();
        store
            .record_failure(
                &session,
                None,
                RawRecordingKind::Measurement,
                Some(2),
                "需要重测",
            )
            .unwrap();

        store.clear_measurements(&session).unwrap();
        session.clear_measurements();
        let restored = store.load_latest("user-3").unwrap().unwrap();

        assert!(restored.session.measurements.is_empty());
        assert!(restored.failed_measurements.is_empty());
        assert_eq!(restored.raw_recordings.len(), 1);
        let _ = std::fs::remove_dir_all(root);
    }
}
