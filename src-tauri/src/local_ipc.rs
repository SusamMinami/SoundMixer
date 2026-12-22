use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::{DirBuilderExt, FileTypeExt, PermissionsExt},
    path::Path,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
    sync::Semaphore,
    time::timeout,
};

pub fn start(root: &Path, app: tauri::AppHandle) -> Result<(), String> {
    let dir = root.join("control");
    let setup = || -> std::io::Result<_> {
        if !dir.exists() {
            fs::DirBuilder::new().mode(0o700).create(&dir)?;
        }
        if !dir.symlink_metadata()?.is_dir() {
            return Err(std::io::Error::other("invalid control directory"));
        }
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("server.lock"))?;
        lock.try_lock().map_err(std::io::Error::other)?;
        let path = dir.join("v1.sock");
        if let Ok(m) = path.symlink_metadata() {
            if !m.file_type().is_socket() {
                return Err(std::io::Error::other("invalid socket path"));
            }
            match std::os::unix::net::UnixStream::connect(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                    fs::remove_file(&path)?
                }
                _ => return Err(std::io::Error::other("socket occupied")),
            }
        }
        let listener = std::os::unix::net::UnixListener::bind(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        Ok((listener, lock))
    };
    let (listener, lock) = setup().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn(async move {
        let _lock = lock;
        let Ok(listener) = tokio::net::UnixListener::from_std(listener) else {
            return;
        };
        let limit = Arc::new(Semaphore::new(12));
        loop {
            let Ok(permit) = limit.clone().acquire_owned().await else {
                break;
            };
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let app = app.clone();
            tokio::spawn(async move {
                let _permit = permit;
                let _ = timeout(Duration::from_secs(15), serve(stream, app)).await;
            });
        }
    });
    Ok(())
}
fn parse(line: &[u8]) -> Result<Value, String> {
    if !line.ends_with(b"\n") || line.len() > 16384 {
        return Err("invalid frame".into());
    }
    let r: Value = serde_json::from_slice(line).map_err(|_| "invalid json")?;
    if r["v"] != 1
        || !r["id"]
            .as_str()
            .is_some_and(|s| !s.is_empty() && s.len() <= 128)
        || !r["method"].is_string()
        || !r["params"].is_object()
    {
        return Err("invalid v1 request".into());
    }
    Ok(r)
}
async fn serve(mut stream: UnixStream, app: tauri::AppHandle) -> std::io::Result<()> {
    let mut line = Vec::new();
    let mut read = BufReader::new((&mut stream).take(16385));
    timeout(Duration::from_secs(2), read.read_until(b'\n', &mut line)).await??;
    let mut id = Value::Null;
    let result = match parse(&line) {
        Ok(request) => {
            id = request["id"].clone();
            crate::ipc_dispatch(app, request).await
        }
        Err(e) => Err(e),
    };
    let msg = match result {
        Ok(v) => json!({"v":1,"id":id,"ok":true,"result":v}),
        Err(e) => json!({"v":1,"id":id,"ok":false,"error":e}),
    };
    stream.write_all(format!("{msg}\n").as_bytes()).await
}
#[test]
fn reject_invalid_frames() {
    for line in [b"{}\n".as_slice(), b"{", b"{\"v\":2}\n", &vec![b' '; 16385]] {
        assert!(parse(line).is_err());
    }
}
