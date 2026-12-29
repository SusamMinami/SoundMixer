use crate::calibration::{CalibrationResult, ListeningMode};
use dsp_core::UpmixConfig;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const MAX_PROFILES: usize = 50;
const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphicEqBand {
    pub frequency_hz: f32,
    pub gain_db: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SaveProfileRequest {
    pub name: String,
    pub output_device_id: String,
    pub output_device_name: String,
    pub device_type: String,
    pub upmix_config: Option<UpmixConfig>,
    #[serde(default)]
    pub user_eq: Vec<GraphicEqBand>,
    pub mark_active: bool,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub create_only: bool,
    #[serde(default)]
    pub correction: Option<CalibrationResult>,
    #[serde(default)]
    pub channel_names: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedProfile {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub created_at: u64,
    pub updated_at: u64,
    pub output_device_id: String,
    pub output_device_name: String,
    pub device_type: String,
    pub listening_mode: ListeningMode,
    pub upmix_config: Option<UpmixConfig>,
    #[serde(default)]
    pub user_eq: Vec<GraphicEqBand>,
    pub channel_names: Vec<String>,
    pub correction: CalibrationResult,
}

#[derive(Debug, Clone, Serialize)]
pub struct SavedProfileSummary {
    pub id: String,
    pub name: String,
    pub created_at: u64,
    pub updated_at: u64,
    pub output_device_id: String,
    pub output_device_name: String,
    pub device_type: String,
    pub listening_mode: ListeningMode,
    pub upmix_config: Option<UpmixConfig>,
    pub user_eq_enabled: bool,
    pub channel_count: usize,
    pub active: bool,
}

pub struct ProfileStore {
    directory: PathBuf,
    active_path: PathBuf,
}

impl ProfileStore {
    pub fn new(app_data_dir: &Path) -> Self {
        Self {
            directory: app_data_dir.join("profiles"),
            active_path: app_data_dir.join("active-profile.txt"),
        }
    }

    pub fn list(&self) -> Result<Vec<SavedProfileSummary>, String> {
        std::fs::create_dir_all(&self.directory)
            .map_err(|error| format!("无法创建方案目录: {error}"))?;
        let active_id = std::fs::read_to_string(&self.active_path)
            .ok()
            .map(|value| value.trim().to_string());
        let mut profiles: Vec<SavedProfileSummary> = std::fs::read_dir(&self.directory)
            .map_err(|error| format!("无法读取方案目录: {error}"))?
            .filter_map(Result::ok)
            .filter(|entry| {
                entry.path().extension().and_then(|value| value.to_str()) == Some("json")
            })
            .filter_map(|entry| self.read_path(&entry.path()).ok())
            .map(|profile| SavedProfileSummary {
                id: profile.id.clone(),
                name: profile.name,
                created_at: profile.created_at,
                updated_at: profile.updated_at,
                output_device_id: profile.output_device_id,
                output_device_name: profile.output_device_name,
                device_type: profile.device_type,
                listening_mode: profile.listening_mode,
                upmix_config: profile.upmix_config,
                user_eq_enabled: profile
                    .user_eq
                    .iter()
                    .any(|band| band.gain_db.abs() >= 0.05),
                channel_count: profile.correction.channel_results.len(),
                active: active_id.as_deref() == Some(profile.id.as_str()),
            })
            .collect();
        profiles.sort_by_key(|profile| std::cmp::Reverse(profile.updated_at));
        Ok(profiles)
    }

    pub fn save(
        &self,
        request: SaveProfileRequest,
        correction: CalibrationResult,
        channel_names: Vec<String>,
    ) -> Result<SavedProfile, String> {
        let name = validate_name(&request.name)?;
        if request.output_device_id.trim().is_empty() {
            return Err("方案必须绑定输出设备".to_string());
        }
        if request.create_only && request.profile_id.is_some() {
            return Err("另存为新方案时不能指定原方案".to_string());
        }
        if let Some(profile_id) = request.profile_id.as_deref() {
            validate_id(profile_id)?;
        }
        std::fs::create_dir_all(&self.directory)
            .map_err(|error| format!("无法创建方案目录: {error}"))?;
        let profiles = self.read_all()?;
        let same_name = profiles
            .iter()
            .find(|profile| profile.name.eq_ignore_ascii_case(&name));
        let existing = if request.create_only {
            if same_name.is_some() {
                return Err(format!("已存在同名方案“{name}”，请更换名称"));
            }
            None
        } else if let Some(profile_id) = request.profile_id.as_deref() {
            let target = profiles
                .iter()
                .find(|profile| profile.id == profile_id)
                .ok_or_else(|| "原方案不存在，可能已被删除".to_string())?;
            if same_name.is_some_and(|profile| profile.id != target.id) {
                return Err(format!("已存在同名方案“{name}”，请更换名称"));
            }
            Some(target)
        } else {
            same_name
        };
        if existing.is_none() && profiles.len() >= MAX_PROFILES {
            return Err(format!("最多保存 {MAX_PROFILES} 个方案"));
        }
        let now = unix_timestamp();
        let id = existing
            .map(|profile| profile.id.clone())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let profile = SavedProfile {
            schema_version: SCHEMA_VERSION,
            id,
            name,
            created_at: existing.map(|profile| profile.created_at).unwrap_or(now),
            updated_at: now,
            output_device_id: request.output_device_id,
            output_device_name: request.output_device_name,
            device_type: request.device_type,
            listening_mode: correction.listening_mode,
            upmix_config: request.upmix_config,
            user_eq: request.user_eq,
            channel_names,
            correction,
        };
        write_json_atomically(&self.path_for(&profile.id), &profile)?;
        Ok(profile)
    }

    pub fn load(&self, id: &str) -> Result<SavedProfile, String> {
        validate_id(id)?;
        self.read_path(&self.path_for(id))
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        validate_id(id)?;
        let path = self.path_for(id);
        if !path.exists() {
            return Err("方案不存在".to_string());
        }
        std::fs::remove_file(path).map_err(|error| format!("无法删除方案: {error}"))?;
        if std::fs::read_to_string(&self.active_path)
            .ok()
            .is_some_and(|value| value.trim() == id)
        {
            let _ = std::fs::remove_file(&self.active_path);
        }
        Ok(())
    }

    pub fn set_active(&self, id: &str) -> Result<(), String> {
        validate_id(id)?;
        std::fs::write(&self.active_path, id).map_err(|error| format!("无法记录当前方案: {error}"))
    }

    fn read_all(&self) -> Result<Vec<SavedProfile>, String> {
        std::fs::read_dir(&self.directory)
            .map_err(|error| format!("无法读取方案目录: {error}"))?
            .filter_map(Result::ok)
            .filter(|entry| {
                entry.path().extension().and_then(|value| value.to_str()) == Some("json")
            })
            .map(|entry| self.read_path(&entry.path()))
            .collect()
    }

    fn read_path(&self, path: &Path) -> Result<SavedProfile, String> {
        let contents = std::fs::read(path).map_err(|error| format!("无法读取方案文件: {error}"))?;
        let profile: SavedProfile = serde_json::from_slice(&contents)
            .map_err(|error| format!("方案文件已损坏: {error}"))?;
        if profile.schema_version != SCHEMA_VERSION {
            return Err("方案版本暂不兼容".to_string());
        }
        Ok(profile)
    }

    fn path_for(&self, id: &str) -> PathBuf {
        self.directory.join(format!("{id}.json"))
    }
}

fn validate_name(value: &str) -> Result<String, String> {
    let value = value.trim();
    let length = value.chars().count();
    if !(1..=48).contains(&length) {
        return Err("方案名称需为 1 至 48 个字符".to_string());
    }
    if value.chars().any(char::is_control) {
        return Err("方案名称包含无效字符".to_string());
    }
    Ok(value.to_string())
}

fn validate_id(value: &str) -> Result<(), String> {
    Uuid::parse_str(value)
        .map(|_| ())
        .map_err(|_| "方案 ID 无效".to_string())
}

fn write_json_atomically<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let temporary = path.with_extension("json.tmp");
    let backup = path.with_extension("json.bak");
    let contents =
        serde_json::to_vec_pretty(value).map_err(|error| format!("无法序列化方案: {error}"))?;
    std::fs::write(&temporary, contents)
        .map_err(|error| format!("无法写入临时方案文件: {error}"))?;
    if path.exists() {
        let _ = std::fs::remove_file(&backup);
        std::fs::rename(path, &backup).map_err(|error| format!("无法备份旧方案: {error}"))?;
    }
    if let Err(error) = std::fs::rename(&temporary, path) {
        if backup.exists() {
            let _ = std::fs::rename(&backup, path);
        }
        return Err(format!("无法保存方案: {error}"));
    }
    let _ = std::fs::remove_file(backup);
    Ok(())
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
    use crate::calibration::{ChannelCalibrationResult, NoiseProfileSummary};

    fn correction(listening_mode: ListeningMode) -> CalibrationResult {
        CalibrationResult {
            session_id: "session".to_string(),
            listening_mode,
            frequencies_hz: vec![100.0],
            measured_magnitude_db: vec![0.0],
            target_magnitude_db: vec![0.0],
            predicted_magnitude_db: vec![0.0],
            channel_results: vec![ChannelCalibrationResult {
                id: "front-left".to_string(),
                label: "左前置".to_string(),
                output_channel: 0,
                is_lfe: false,
                measured_magnitude_db: vec![0.0],
                target_magnitude_db: vec![0.0],
                predicted_magnitude_db: vec![0.0],
                residual_db: None,
            }],
            peq_channels: vec![Vec::new()],
            preamp_db: -3.0,
            fir_channels: Vec::new(),
            noise_profile: Some(NoiseProfileSummary {
                sample_rate: 48_000,
                duration_seconds: 3.0,
                rms_dbfs: -50.0,
                peak_dbfs: -30.0,
            }),
            level_trim_channels_db: vec![0.0],
            delay_channels_ms: vec![0.0],
            distance_compensation: None,
        }
    }

    #[test]
    fn profile_round_trip_updates_same_name_and_tracks_active_bits_ut() {
        let root = std::env::temp_dir().join(format!("profile-store-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let store = ProfileStore::new(&root);
        let request = SaveProfileRequest {
            name: "客厅".to_string(),
            output_device_id: "{endpoint}".to_string(),
            output_device_name: "HDMI".to_string(),
            device_type: "5.1".to_string(),
            upmix_config: Some(UpmixConfig::default()),
            user_eq: vec![GraphicEqBand {
                frequency_hz: 1_000.0,
                gain_db: 1.5,
            }],
            mark_active: true,
            profile_id: None,
            create_only: false,
            correction: None,
            channel_names: None,
        };
        let saved = store
            .save(
                request.clone(),
                correction(ListeningMode::WholeRoom),
                vec!["1".to_string()],
            )
            .unwrap();
        let updated = store
            .save(
                request,
                correction(ListeningMode::WholeRoom),
                vec!["1".to_string()],
            )
            .unwrap();
        store.set_active(&saved.id).unwrap();
        let loaded = store.load(&saved.id).unwrap();
        let summaries = store.list().unwrap();

        assert_eq!(loaded.name, "客厅");
        assert_eq!(loaded.user_eq.len(), 1);
        assert_eq!(updated.id, saved.id);
        assert_eq!(loaded.listening_mode, ListeningMode::WholeRoom);
        assert_eq!(summaries.len(), 1);
        assert!(summaries[0].active);
        assert!(summaries[0].user_eq_enabled);

        store.delete(&saved.id).unwrap();
        assert!(store.list().unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    fn request(name: &str) -> SaveProfileRequest {
        SaveProfileRequest {
            name: name.to_string(),
            output_device_id: "{endpoint}".to_string(),
            output_device_name: "HDMI".to_string(),
            device_type: "5.1".to_string(),
            upmix_config: None,
            user_eq: vec![GraphicEqBand {
                frequency_hz: 1_000.0,
                gain_db: 1.5,
            }],
            mark_active: false,
            profile_id: None,
            create_only: false,
            correction: None,
            channel_names: None,
        }
    }

    fn temp_store() -> (PathBuf, ProfileStore) {
        let root = std::env::temp_dir().join(format!("profile-store-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let store = ProfileStore::new(&root);
        (root, store)
    }

    #[test]
    fn profile_id_updates_exact_profile_and_create_only_never_overwrites_ut() {
        let (root, store) = temp_store();
        let original = store
            .save(
                request("客厅"),
                correction(ListeningMode::FixedPosition),
                vec!["1".to_string()],
            )
            .unwrap();
        let other = store
            .save(
                request("书房"),
                correction(ListeningMode::FixedPosition),
                vec!["1".to_string()],
            )
            .unwrap();

        let mut update = request("客厅");
        update.profile_id = Some(original.id.clone());
        update.output_device_name = "更新后的 HDMI".to_string();
        update.user_eq[0].gain_db = -2.5;
        let updated = store
            .save(
                update,
                correction(ListeningMode::FixedPosition),
                vec!["1".to_string()],
            )
            .unwrap();
        assert_eq!(updated.id, original.id);
        assert_eq!(updated.created_at, original.created_at);
        assert_eq!(updated.output_device_name, "更新后的 HDMI");
        assert_eq!(store.load(&original.id).unwrap().user_eq[0].gain_db, -2.5);

        let original_bytes = std::fs::read(store.path_for(&original.id)).unwrap();
        let other_bytes = std::fs::read(store.path_for(&other.id)).unwrap();
        let mut duplicate = request("客厅");
        duplicate.create_only = true;
        let error = store
            .save(
                duplicate,
                correction(ListeningMode::FixedPosition),
                vec!["1".to_string()],
            )
            .unwrap_err();
        assert!(error.contains("同名方案"));

        let mut rename = request("客厅影院");
        rename.create_only = true;
        let saved_as = store
            .save(
                rename,
                correction(ListeningMode::FixedPosition),
                vec!["1".to_string()],
            )
            .unwrap();
        assert_ne!(saved_as.id, original.id);
        assert_eq!(store.list().unwrap().len(), 3);
        assert_eq!(std::fs::read(store.path_for(&original.id)).unwrap(), original_bytes);
        assert_eq!(std::fs::read(store.path_for(&other.id)).unwrap(), other_bytes);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn update_rejects_conflicting_name_missing_target_and_invalid_modes_ut() {
        let (root, store) = temp_store();
        let living = store
            .save(
                request("LIVING"),
                correction(ListeningMode::FixedPosition),
                vec!["1".to_string()],
            )
            .unwrap();
        let study = store
            .save(
                request("Study"),
                correction(ListeningMode::FixedPosition),
                vec!["1".to_string()],
            )
            .unwrap();
        let study_bytes = std::fs::read(store.path_for(&study.id)).unwrap();

        let cases = [
            {
                let mut value = request("study");
                value.profile_id = Some(living.id.clone());
                value
            },
            {
                let mut value = request("New");
                value.profile_id = Some(Uuid::new_v4().to_string());
                value
            },
            {
                let mut value = request("New 2");
                value.profile_id = Some(living.id.clone());
                value.create_only = true;
                value
            },
            {
                let mut value = request("New 3");
                value.profile_id = Some("not-a-uuid".to_string());
                value
            },
        ];
        for value in cases {
            assert!(store
                .save(
                    value,
                    correction(ListeningMode::FixedPosition),
                    vec!["1".to_string()],
                )
                .is_err());
        }
        assert_eq!(store.load(&living.id).unwrap().name, "LIVING");
        assert_eq!(std::fs::read(store.path_for(&study.id)).unwrap(), study_bytes);
        assert_eq!(store.list().unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn failed_atomic_write_keeps_existing_profile_intact_ut() {
        let (root, store) = temp_store();
        let saved = store
            .save(
                request("客厅"),
                correction(ListeningMode::FixedPosition),
                vec!["1".to_string()],
            )
            .unwrap();
        let original_bytes = std::fs::read(store.path_for(&saved.id)).unwrap();
        std::fs::create_dir(store.path_for(&saved.id).with_extension("json.tmp")).unwrap();

        let mut update = request("客厅");
        update.profile_id = Some(saved.id.clone());
        update.user_eq[0].gain_db = 5.0;
        let error = store
            .save(
                update,
                correction(ListeningMode::FixedPosition),
                vec!["1".to_string()],
            )
            .unwrap_err();
        assert!(error.contains("无法写入临时方案文件"));
        assert_eq!(std::fs::read(store.path_for(&saved.id)).unwrap(), original_bytes);
        assert_eq!(store.load(&saved.id).unwrap().user_eq[0].gain_db, 1.5);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn invalid_names_are_rejected_without_writing_profiles_ut() {
        let (root, store) = temp_store();
        for name in ["", "   ", &"频".repeat(49), "客厅\n影院"] {
            assert!(store
                .save(
                    request(name),
                    correction(ListeningMode::FixedPosition),
                    vec!["1".to_string()],
                )
                .is_err());
        }
        assert!(store.list().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn legacy_request_without_id_fields_deserializes_and_updates_by_name_ut() {
        let value = serde_json::json!({
            "name": "旧版方案",
            "output_device_id": "{endpoint}",
            "output_device_name": "HDMI",
            "device_type": "5.1",
            "upmix_config": null,
            "user_eq": [],
            "mark_active": false
        });
        let legacy: SaveProfileRequest = serde_json::from_value(value).unwrap();
        assert!(legacy.profile_id.is_none());
        assert!(!legacy.create_only);

        let (root, store) = temp_store();
        let first = store
            .save(
                legacy.clone(),
                correction(ListeningMode::FixedPosition),
                vec!["1".to_string()],
            )
            .unwrap();
        let second = store
            .save(
                legacy,
                correction(ListeningMode::FixedPosition),
                vec!["1".to_string()],
            )
            .unwrap();
        assert_eq!(second.id, first.id);
        assert_eq!(store.list().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(root);
    }
}
