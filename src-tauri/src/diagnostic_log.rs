//! Local, bounded, structured diagnostics. Never called from the audio callback.
//! No audio samples, device names/IDs, account data, paths, or arbitrary error text.
use serde::{Serialize, Serializer};
use std::{
    collections::hash_map::RandomState,
    fs::{self, OpenOptions},
    hash::{BuildHasher, Hash, Hasher},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, OnceLock,
    },
    time::Instant,
};
use time::{Date, Duration, Month, OffsetDateTime};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const RETENTION_DAYS: i64 = 5;
static LOGGER: OnceLock<Mutex<Writer>> = OnceLock::new();
static DEVICE_HASHER: OnceLock<RandomState> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static LAST_ENCODED_MODE: Mutex<Option<(&'static str, Option<&'static str>)>> = Mutex::new(None);

#[derive(Clone, Copy, Serialize, Default)]
pub(crate) struct Details {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_channels: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_channels: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_channels: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_sample_rate: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_sample_rate: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frames: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_format: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_device: Option<DeviceAlias>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual_device: Option<DeviceAlias>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_default: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_hdmi: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_usb: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apo_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker_mask: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codec: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoded_phase: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoded_codec: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eq_backend: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eq_status_scope: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eq_installed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eq_configured: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eq_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upmix_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eq_root_include_registered: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub safety_confirmed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receiver_locked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receiver_bursts: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receiver_carrier_bytes: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receiver_written_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receiver_fixture_duration_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receiver_actual_duration_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receiver_format_restored: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receiver_exclusive_released: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receiver_awaiting_observation: Option<bool>,
}

// A random, process-local pseudonym: useful for matching device enumeration and
// playback, not a raw name/ID or a persistent device identifier.
#[derive(Clone, Copy)]
pub(crate) struct DeviceAlias(u64);

impl Serialize for DeviceAlias {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("{:016x}", self.0))
    }
}

pub(crate) fn device_alias(id: Option<&str>) -> Option<DeviceAlias> {
    id.map(|id| {
        let mut hasher = DEVICE_HASHER.get_or_init(RandomState::new).build_hasher();
        id.hash(&mut hasher);
        DeviceAlias(hasher.finish())
    })
}

#[derive(Serialize)]
struct Entry<'a> {
    schema: u8,
    timestamp_unix_ms: i128,
    app_version: &'static str,
    os: &'static str,
    arch: &'static str,
    session: u64,
    operation_id: u64,
    operation: &'static str,
    phase: &'static str,
    stage: &'static str,
    elapsed_ms: u128,
    details: &'a Details,
}

static SESSION_ID: OnceLock<u64> = OnceLock::new();

fn session_id() -> u64 {
    *SESSION_ID.get_or_init(|| {
        let mut hasher = RandomState::new().build_hasher();
        0u8.hash(&mut hasher);
        hasher.finish()
    })
}

fn emit(
    id: u64,
    operation: &'static str,
    phase: &'static str,
    stage: &'static str,
    elapsed_ms: u128,
    details: &Details,
) {
    let Some(writer) = LOGGER.get() else { return };
    let now = OffsetDateTime::now_utc();
    let entry = Entry {
        schema: 1,
        timestamp_unix_ms: now.unix_timestamp_nanos() / 1_000_000,
        app_version: env!("CARGO_PKG_VERSION"),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        session: session_id(),
        operation_id: id,
        operation,
        phase,
        stage,
        elapsed_ms,
        details,
    };
    if let Ok(mut writer) = writer.lock() {
        // Logging failures must never change the behavior of audio operations.
        let _ = writer.write(now.date(), &entry);
    }
}

pub(crate) fn init(dir: PathBuf) {
    if let Ok(writer) = Writer::new(dir, MAX_FILE_BYTES) {
        let _ = LOGGER.set(Mutex::new(writer));
        record("app_start", "ok", Details::default());
    }
}

pub(crate) fn record(operation: &'static str, phase: &'static str, details: Details) {
    emit(0, operation, phase, "event", 0, &details)
}

// The UI polls status while displaying upmix controls. Record a transition once,
// never each polling tick and never the arbitrary diagnostic strings in status.
pub(crate) fn record_encoded_mode(phase: &'static str, codec: Option<&'static str>) {
    let Ok(mut last) = LAST_ENCODED_MODE.lock() else {
        return;
    };
    let current = (phase, codec);
    if *last != Some(current) {
        *last = Some(current);
        record(
            "encoded_streaming_state",
            "changed",
            Details {
                encoded_phase: Some(phase),
                encoded_codec: codec,
                ..Details::default()
            },
        );
    }
}

pub(crate) struct Operation {
    id: u64,
    name: &'static str,
    started: Instant,
    stage: &'static str,
    details: Details,
    finished: bool,
}

impl Operation {
    pub(crate) fn begin(name: &'static str, details: Details) -> Self {
        let operation = Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            name,
            started: Instant::now(),
            stage: "request",
            details,
            finished: false,
        };
        operation.emit("started");
        operation
    }

    pub(crate) fn stage(&mut self, stage: &'static str) {
        self.stage = stage;
    }

    pub(crate) fn config(&mut self, config: Details) {
        self.details.output_channels = config.output_channels;
        self.details.output_sample_rate = config.output_sample_rate;
        self.details.actual_device = config.actual_device;
        self.details.sample_format = config.sample_format;
        self.details.host = config.host;
        self.emit("configured");
    }

    pub(crate) fn mode_snapshot(&self, details: Details) {
        emit(
            self.id,
            self.name,
            "mode_snapshot",
            self.stage,
            self.started.elapsed().as_millis(),
            &details,
        );
    }

    pub(crate) fn refused(&mut self) {
        self.emit("refused");
        self.finished = true;
    }

    pub(crate) fn receiver_report(&self, details: Details) {
        emit(
            self.id,
            self.name,
            "transport_report",
            "receiver_transport",
            self.started.elapsed().as_millis(),
            &details,
        );
    }

    pub(crate) fn eq_snapshot(&self, details: Details) {
        emit(
            self.id,
            self.name,
            "eq_snapshot",
            "before_playback",
            self.started.elapsed().as_millis(),
            &details,
        );
    }

    pub(crate) fn running(&mut self, frames: usize) {
        self.details.frames = Some(frames);
        self.emit("running");
    }

    pub(crate) fn finish(mut self, ok: bool) {
        self.emit(if ok { "completed" } else { "failed" });
        self.finished = true;
    }

    fn emit(&self, phase: &'static str) {
        emit(
            self.id,
            self.name,
            phase,
            self.stage,
            self.started.elapsed().as_millis(),
            &self.details,
        );
    }
}

impl Drop for Operation {
    fn drop(&mut self) {
        if !self.finished {
            self.emit("abandoned_or_error");
        }
    }
}

struct Writer {
    dir: PathBuf,
    cap: u64,
    pruned_day: Option<Date>,
}

impl Writer {
    fn new(dir: PathBuf, cap: u64) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        if !fs::symlink_metadata(&dir)?.file_type().is_dir() {
            return Err(io::Error::other("invalid diagnostics directory"));
        }
        Ok(Self {
            dir,
            cap,
            pruned_day: None,
        })
    }

    fn write(&mut self, today: Date, entry: &impl Serialize) -> io::Result<()> {
        if self.pruned_day != Some(today) {
            self.prune(today)?;
            self.pruned_day = Some(today);
        }
        let mut line = serde_json::to_vec(entry).map_err(io::Error::other)?;
        line.push(b'\n');
        if line.len() as u64 > self.cap {
            return Err(io::Error::other("diagnostics entry exceeds size limit"));
        }
        let current = self.dir.join(format!("{today}.jsonl"));
        let previous = self.dir.join(format!("{today}.1.jsonl"));
        let size = regular_file_len(&current)?.unwrap_or(0);
        if size.saturating_add(line.len() as u64) > self.cap {
            if regular_file_len(&previous)?.is_some() {
                fs::remove_file(&previous)?;
            }
            fs::rename(&current, &previous)?;
        }
        // File paths may only be our exact daily filenames. Reject existing
        // symlinks and other non-regular files instead of following them.
        regular_file_len(&current)?;
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(current)?.write_all(&line)?;
        Ok(())
    }

    fn prune(&self, today: Date) -> io::Result<()> {
        let cutoff = today
            .checked_sub(Duration::days(RETENTION_DAYS - 1))
            .unwrap_or(today);
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let name = entry.file_name();
            if entry.file_type()?.is_file()
                && name
                    .to_str()
                    .and_then(log_date)
                    .is_some_and(|date| date < cutoff)
            {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }
}

fn regular_file_len(path: &Path) -> io::Result<Option<u64>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_file() => Ok(Some(meta.len())),
        Ok(_) => Err(io::Error::other("not a regular diagnostics file")),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

fn log_date(filename: &str) -> Option<Date> {
    let stem = filename
        .strip_suffix(".1.jsonl")
        .or_else(|| filename.strip_suffix(".jsonl"))?;
    let bytes = stem.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes
            .iter()
            .enumerate()
            .any(|(index, byte)| index != 4 && index != 7 && !byte.is_ascii_digit())
    {
        return None;
    }
    Date::from_calendar_date(
        stem[..4].parse().ok()?,
        Month::try_from(stem[5..7].parse::<u8>().ok()?).ok()?,
        stem[8..].parse().ok()?,
    )
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "soundmixer-diagnostics-test-{}",
                uuid::Uuid::new_v4()
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn retains_today_and_four_prior_utc_calendar_days_only() {
        let dir = TempDir::new();
        for name in [
            "2026-12-24.jsonl",
            "2026-12-24.1.jsonl",
            "2026-12-25.jsonl",
            "2026-12-26.jsonl",
            "other.log",
            "2026-02-31.jsonl",
        ] {
            fs::write(dir.0.join(name), b"x").unwrap();
        }
        let mut writer = Writer::new(dir.0.clone(), MAX_FILE_BYTES).unwrap();
        let today = Date::from_calendar_date(2026, Month::December, 29).unwrap();
        writer.write(today, &json!({"phase":"completed"})).unwrap();
        for name in ["2026-12-24.jsonl", "2026-12-24.1.jsonl"] {
            assert!(!dir.0.join(name).exists());
        }
        for name in [
            "2026-12-25.jsonl",
            "2026-12-26.jsonl",
            "2026-12-29.jsonl",
            "other.log",
            "2026-02-31.jsonl",
        ] {
            assert!(dir.0.join(name).exists());
        }
        // Next calendar day removes the now-outside-window fifth day.
        writer
            .write(today.next_day().unwrap(), &json!({"phase":"completed"}))
            .unwrap();
        assert!(!dir.0.join("2026-12-25.jsonl").exists());
    }

    #[test]
    fn caps_two_files_and_keeps_latest_records_and_valid_json_lines() {
        let dir = TempDir::new();
        let mut writer = Writer::new(dir.0.clone(), 64).unwrap();
        let today = Date::from_calendar_date(2026, Month::December, 29).unwrap();
        for i in 0..100 {
            writer.write(today, &json!({"sequence": i})).unwrap();
        }
        let files: Vec<_> = fs::read_dir(&dir.0).unwrap().map(|x| x.unwrap()).collect();
        assert_eq!(files.len(), 2);
        let current = fs::read_to_string(dir.0.join("2026-12-29.jsonl")).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(current.lines().last().unwrap()).unwrap()
                ["sequence"],
            99
        );
        for file in files {
            assert!(file.metadata().unwrap().len() <= 64);
            for line in fs::read_to_string(file.path()).unwrap().lines() {
                serde_json::from_str::<serde_json::Value>(line).unwrap();
            }
        }
    }

    #[test]
    fn serializes_only_pseudonymous_device_and_numeric_config() {
        let private = "Sam's headphones/secret-token";
        let details = Details {
            selected_device: device_alias(Some(private)),
            output_channels: Some(6),
            ..Details::default()
        };
        let result = serde_json::to_string(&details).unwrap();
        assert!(!result.contains(private));
        assert!(!result.contains("secret-token"));
        let value: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(value["output_channels"], 6);
        assert_eq!(
            value["selected_device"],
            serde_json::to_value(device_alias(Some(private))).unwrap()
        );
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_log_symlink() {
        use std::os::unix::fs::symlink;
        let dir = TempDir::new();
        let untouched = dir.0.join("not-a-log.txt");
        fs::write(&untouched, b"untouched").unwrap();
        symlink(&untouched, dir.0.join("2026-12-29.jsonl")).unwrap();
        let mut writer = Writer::new(dir.0.clone(), 64).unwrap();
        let today = Date::from_calendar_date(2026, Month::December, 29).unwrap();
        assert!(writer.write(today, &json!({"sequence":1})).is_err());
        assert_eq!(fs::read(&untouched).unwrap(), b"untouched");
    }
}
