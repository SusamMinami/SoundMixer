use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper::header::{
    ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS, ACCESS_CONTROL_ALLOW_ORIGIN,
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_SECURITY_POLICY, CONTENT_TYPE, LOCATION,
    REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS,
};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use if_addrs::{get_if_addrs, IfAddr};
use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::convert::Infallible;
use std::fs;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration as StdDuration, SystemTime, UNIX_EPOCH};
use time::{Duration, OffsetDateTime};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::RwLock;
use tokio::task::JoinHandle;
use tokio_rustls::rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::TlsAcceptor;

const MOBILE_PAGE: &[u8] = include_bytes!("../../mobile-web/index.html");
const HTTP_PORT: u16 = 8765;
const HTTPS_PORT: u16 = 8443;
const MAXIMUM_BODY_BYTES: usize = 256 * 1024;
const SESSION_LIFETIME_MS: u64 = 10 * 60 * 1000;

type HttpResponse = Response<Full<Bytes>>;

#[derive(Debug, Clone, Serialize)]
pub struct ServerInfo {
    pub transport: String,
    pub secure_mobile_url: String,
    pub local_api_url: String,
    pub local_ca_url: String,
    pub lan_address: String,
}

#[derive(Clone)]
struct ServerContext {
    info: ServerInfo,
    ca_certificate: Arc<Vec<u8>>,
    sessions: Arc<RwLock<HashMap<String, PairRecord>>>,
}

#[derive(Debug, Clone, Serialize)]
struct PairRecord {
    #[serde(skip_serializing_if = "Option::is_none")]
    offer: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    answer: Option<Value>,
    #[serde(rename = "expiresAt")]
    expires_at: u64,
}

#[derive(Debug, Deserialize)]
struct PairPatch {
    offer: Option<Value>,
    answer: Option<Value>,
}

struct CertificateMaterial {
    ca_certificate: Vec<u8>,
    tls_config: Arc<ServerConfig>,
}

pub struct LocalPairingServer {
    info: ServerInfo,
    tasks: Vec<JoinHandle<()>>,
}

impl LocalPairingServer {
    pub async fn start(data_dir: PathBuf) -> Result<Self, String> {
        let address = detect_lan_address()?;
        Self::start_with_address(data_dir, address, HTTP_PORT, HTTPS_PORT).await
    }

    async fn start_with_address(
        data_dir: PathBuf,
        address: Ipv4Addr,
        http_port: u16,
        https_port: u16,
    ) -> Result<Self, String> {
        let certificate_dir = data_dir.join("local-pairing");
        let certificates = ensure_certificates(&certificate_dir, address)?;
        let http_listener = bind_listener(http_port).await?;
        let https_listener = bind_listener(https_port).await?;
        let http_port = http_listener
            .local_addr()
            .map_err(|error| format!("无法读取局域网 HTTP 端口: {error}"))?
            .port();
        let https_port = https_listener
            .local_addr()
            .map_err(|error| format!("无法读取局域网 HTTPS 端口: {error}"))?
            .port();
        let info = ServerInfo {
            transport: "webrtc-datachannel".to_string(),
            secure_mobile_url: format!("https://{address}:{https_port}"),
            local_api_url: format!("http://127.0.0.1:{http_port}"),
            local_ca_url: format!("http://{address}:{http_port}/ca.crt"),
            lan_address: address.to_string(),
        };
        let context = Arc::new(ServerContext {
            info: info.clone(),
            ca_certificate: Arc::new(certificates.ca_certificate),
            sessions: Arc::new(RwLock::new(HashMap::new())),
        });
        let tasks = vec![
            tokio::spawn(run_http_server(http_listener, context.clone())),
            tokio::spawn(run_https_server(
                https_listener,
                context.clone(),
                certificates.tls_config,
            )),
            tokio::spawn(remove_expired_sessions(context.sessions.clone())),
        ];
        Ok(Self { info, tasks })
    }

    pub fn info(&self) -> ServerInfo {
        self.info.clone()
    }
}

impl Drop for LocalPairingServer {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

async fn bind_listener(preferred_port: u16) -> Result<TcpListener, String> {
    match TcpListener::bind((Ipv4Addr::UNSPECIFIED, preferred_port)).await {
        Ok(listener) => Ok(listener),
        Err(_) if preferred_port != 0 => TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))
            .await
            .map_err(|error| format!("无法启动局域网服务: {error}")),
        Err(error) => Err(format!("无法启动局域网服务: {error}")),
    }
}

async fn run_http_server(listener: TcpListener, context: Arc<ServerContext>) {
    loop {
        let Ok((stream, peer)) = listener.accept().await else {
            tokio::time::sleep(StdDuration::from_millis(100)).await;
            continue;
        };
        let context = context.clone();
        tokio::spawn(async move {
            let service =
                service_fn(move |request| handle_request(request, context.clone(), false, peer));
            let _ = http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .await;
        });
    }
}

async fn run_https_server(
    listener: TcpListener,
    context: Arc<ServerContext>,
    tls_config: Arc<ServerConfig>,
) {
    let acceptor = TlsAcceptor::from(tls_config);
    loop {
        let Ok((stream, peer)) = listener.accept().await else {
            tokio::time::sleep(StdDuration::from_millis(100)).await;
            continue;
        };
        let context = context.clone();
        let acceptor = acceptor.clone();
        tokio::spawn(async move {
            let Ok(stream) = acceptor.accept(stream).await else {
                return;
            };
            serve_https_connection(stream, peer, context).await;
        });
    }
}

async fn serve_https_connection(
    stream: tokio_rustls::server::TlsStream<TcpStream>,
    peer: SocketAddr,
    context: Arc<ServerContext>,
) {
    let service = service_fn(move |request| handle_request(request, context.clone(), true, peer));
    let _ = http1::Builder::new()
        .serve_connection(TokioIo::new(stream), service)
        .await;
}

async fn handle_request(
    request: Request<Incoming>,
    context: Arc<ServerContext>,
    secure: bool,
    peer: SocketAddr,
) -> Result<HttpResponse, Infallible> {
    let path = request.uri().path().to_string();
    let response = if path == "/health" {
        json_response(
            StatusCode::OK,
            serde_json::json!({
                "ok": true,
                "secure": secure,
                "host": context.info.lan_address,
            }),
        )
    } else if path == "/ca.crt" {
        certificate_response(context.ca_certificate.as_slice())
    } else if let Some(code) = path.strip_prefix("/api/pair/") {
        if secure || peer.ip().is_loopback() {
            handle_pair_request(request, context, code.to_string()).await
        } else {
            json_error(StatusCode::FORBIDDEN, "pairing API requires HTTPS")
        }
    } else if secure && path == "/depth-scan.js" {
        bytes_response(
            StatusCode::OK,
            include_bytes!("../../mobile-web/depth-scan.js").to_vec(),
            "text/javascript; charset=utf-8",
        )
    } else if path == "/" || path == "/index.html" {
        if secure {
            mobile_page_response()
        } else {
            redirect_response(&context.info.secure_mobile_url, request.uri().query())
        }
    } else {
        json_error(StatusCode::NOT_FOUND, "not found")
    };
    Ok(response)
}

async fn handle_pair_request(
    request: Request<Incoming>,
    context: Arc<ServerContext>,
    code: String,
) -> HttpResponse {
    if request.method() == Method::OPTIONS {
        return empty_response(StatusCode::NO_CONTENT);
    }
    if !valid_pairing_code(&code) {
        return json_error(StatusCode::BAD_REQUEST, "invalid pairing code");
    }
    let now = unix_time_ms();
    {
        let mut sessions = context.sessions.write().await;
        if sessions
            .get(&code)
            .is_some_and(|record| record.expires_at <= now)
        {
            sessions.remove(&code);
            return json_error(StatusCode::GONE, "pairing session expired");
        }
    }
    if request.method() == Method::GET {
        let sessions = context.sessions.read().await;
        return json_response(
            StatusCode::OK,
            sessions.get(&code).cloned().unwrap_or(PairRecord {
                offer: None,
                answer: None,
                expires_at: now + SESSION_LIFETIME_MS,
            }),
        );
    }
    if request.method() != Method::PUT {
        return json_error(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }
    let body = match Limited::new(request.into_body(), MAXIMUM_BODY_BYTES)
        .collect()
        .await
    {
        Ok(body) => body.to_bytes(),
        Err(_) => return json_error(StatusCode::BAD_REQUEST, "request body too large"),
    };
    let patch: PairPatch = match serde_json::from_slice(&body) {
        Ok(patch) => patch,
        Err(_) => return json_error(StatusCode::BAD_REQUEST, "invalid JSON"),
    };
    if let Err(message) = validate_session_description(patch.offer.as_ref(), "offer") {
        return json_error(StatusCode::BAD_REQUEST, message);
    }
    if let Err(message) = validate_session_description(patch.answer.as_ref(), "answer") {
        return json_error(StatusCode::BAD_REQUEST, message);
    }
    if patch.offer.is_none() && patch.answer.is_none() {
        return json_error(StatusCode::BAD_REQUEST, "offer or answer is required");
    }
    let mut sessions = context.sessions.write().await;
    let existing = sessions.get(&code);
    let record = PairRecord {
        offer: patch
            .offer
            .or_else(|| existing.and_then(|record| record.offer.clone())),
        answer: patch
            .answer
            .or_else(|| existing.and_then(|record| record.answer.clone())),
        expires_at: now + SESSION_LIFETIME_MS,
    };
    sessions.insert(code, record.clone());
    json_response(StatusCode::OK, record)
}

fn validate_session_description(
    description: Option<&Value>,
    expected_type: &'static str,
) -> Result<(), &'static str> {
    let Some(description) = description else {
        return Ok(());
    };
    let valid = description
        .as_object()
        .and_then(|object| Some((object.get("type")?.as_str()?, object.get("sdp")?.as_str()?)))
        .is_some_and(|(description_type, sdp)| {
            description_type == expected_type && sdp.len() <= 128 * 1024
        });
    if valid {
        Ok(())
    } else if expected_type == "offer" {
        Err("invalid offer")
    } else {
        Err("invalid answer")
    }
}

fn valid_pairing_code(code: &str) -> bool {
    (16..=96).contains(&code.len())
        && code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

async fn remove_expired_sessions(sessions: Arc<RwLock<HashMap<String, PairRecord>>>) {
    let mut interval = tokio::time::interval(StdDuration::from_secs(60));
    loop {
        interval.tick().await;
        let now = unix_time_ms();
        sessions
            .write()
            .await
            .retain(|_, record| record.expires_at > now);
    }
}

fn unix_time_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn mobile_page_response() -> HttpResponse {
    let mut response = bytes_response(
        StatusCode::OK,
        MOBILE_PAGE.to_vec(),
        "text/html; charset=utf-8",
    );
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_SECURITY_POLICY,
        "default-src 'self'; connect-src 'self' https://stun.cloudflare.com https://api.samluo.top; script-src 'self' 'unsafe-inline' blob:; style-src 'self' 'unsafe-inline'; media-src 'self' blob:; worker-src blob:"
            .parse()
            .expect("static CSP is valid"),
    );
    headers.insert(
        REFERRER_POLICY,
        "no-referrer".parse().expect("static header is valid"),
    );
    response
}

fn certificate_response(certificate: &[u8]) -> HttpResponse {
    let mut response = bytes_response(
        StatusCode::OK,
        certificate.to_vec(),
        "application/x-x509-ca-cert",
    );
    response.headers_mut().insert(
        CONTENT_DISPOSITION,
        "attachment; filename=\"soundmixer-local-ca.crt\""
            .parse()
            .expect("static header is valid"),
    );
    response
}

fn redirect_response(base: &str, query: Option<&str>) -> HttpResponse {
    let location = match query {
        Some(query) => format!("{base}/?{query}"),
        None => format!("{base}/"),
    };
    let mut response = empty_response(StatusCode::FOUND);
    if let Ok(value) = location.parse() {
        response.headers_mut().insert(LOCATION, value);
    }
    response
}

fn json_response(value_status: StatusCode, value: impl Serialize) -> HttpResponse {
    match serde_json::to_vec(&value) {
        Ok(body) => bytes_response(value_status, body, "application/json; charset=utf-8"),
        Err(_) => json_error(StatusCode::INTERNAL_SERVER_ERROR, "serialization error"),
    }
}

fn json_error(status: StatusCode, message: impl Into<String>) -> HttpResponse {
    let body = serde_json::to_vec(&serde_json::json!({ "error": message.into() }))
        .unwrap_or_else(|_| b"{\"error\":\"server error\"}".to_vec());
    bytes_response(status, body, "application/json; charset=utf-8")
}

fn empty_response(status: StatusCode) -> HttpResponse {
    bytes_response(status, Vec::new(), "text/plain; charset=utf-8")
}

fn bytes_response(status: StatusCode, body: Vec<u8>, content_type: &'static str) -> HttpResponse {
    let mut response = Response::new(Full::new(Bytes::from(body)));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        content_type.parse().expect("static content type is valid"),
    );
    headers.insert(
        CACHE_CONTROL,
        "no-store".parse().expect("static header is valid"),
    );
    headers.insert(
        X_CONTENT_TYPE_OPTIONS,
        "nosniff".parse().expect("static header is valid"),
    );
    headers.insert(
        ACCESS_CONTROL_ALLOW_ORIGIN,
        "*".parse().expect("static header is valid"),
    );
    headers.insert(
        ACCESS_CONTROL_ALLOW_METHODS,
        "GET, PUT, OPTIONS".parse().expect("static header is valid"),
    );
    headers.insert(
        ACCESS_CONTROL_ALLOW_HEADERS,
        "content-type".parse().expect("static header is valid"),
    );
    response
}

fn detect_lan_address() -> Result<Ipv4Addr, String> {
    let interfaces = get_if_addrs().map_err(|error| format!("无法读取局域网网络接口: {error}"))?;
    let mut candidates: Vec<(u8, String, Ipv4Addr)> = interfaces
        .into_iter()
        .filter_map(|interface| {
            let IfAddr::V4(address) = interface.addr else {
                return None;
            };
            if address.ip.is_loopback() || !is_lan_address(address.ip) {
                return None;
            }
            Some((
                interface_priority(&interface.name),
                interface.name,
                address.ip,
            ))
        })
        .collect();
    candidates.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.cmp(&right.1))
            .then_with(|| left.2.octets().cmp(&right.2.octets()))
    });
    candidates
        .first()
        .map(|(_, _, address)| *address)
        .ok_or_else(|| {
            "未检测到可供手机访问的局域网 IPv4 地址，请先连接 Wi-Fi 或 USB 网络".to_string()
        })
}

fn is_lan_address(address: Ipv4Addr) -> bool {
    let octets = address.octets();
    address.is_private()
        || address.is_link_local()
        || (octets[0] == 100 && (64..=127).contains(&octets[1]))
}

fn interface_priority(name: &str) -> u8 {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("utun")
        || lower.starts_with("tun")
        || lower.starts_with("tap")
        || lower.contains("tailscale")
        || lower.contains("vpn")
    {
        100
    } else if lower.starts_with("en") || lower.contains("wi-fi") || lower.contains("wlan") {
        0
    } else if lower.contains("ethernet") || lower.starts_with("eth") {
        1
    } else if lower.starts_with("bridge") || lower.contains("usb") {
        2
    } else {
        10
    }
}

fn ensure_certificates(
    certificate_dir: &Path,
    address: Ipv4Addr,
) -> Result<CertificateMaterial, String> {
    fs::create_dir_all(certificate_dir)
        .map_err(|error| format!("无法创建局域网证书目录: {error}"))?;
    let ca_key_path = certificate_dir.join("soundmixer-local-ca-key.pem");
    let ca_certificate_path = certificate_dir.join("soundmixer-local-ca.crt");
    let (ca_key_pem, ca_certificate_pem) = if ca_key_path.is_file() && ca_certificate_path.is_file()
    {
        (
            fs::read_to_string(&ca_key_path)
                .map_err(|error| format!("无法读取局域网 CA 私钥: {error}"))?,
            fs::read(&ca_certificate_path)
                .map_err(|error| format!("无法读取局域网 CA 证书: {error}"))?,
        )
    } else {
        let key = KeyPair::generate().map_err(certificate_error)?;
        let certificate = ca_parameters()?
            .self_signed(&key)
            .map_err(certificate_error)?;
        let key_pem = key.serialize_pem();
        let certificate_pem = certificate.pem().into_bytes();
        write_private_file(&ca_key_path, key_pem.as_bytes())?;
        fs::write(&ca_certificate_path, &certificate_pem)
            .map_err(|error| format!("无法保存局域网 CA 证书: {error}"))?;
        (key_pem, certificate_pem)
    };
    let ca_key = KeyPair::from_pem(&ca_key_pem).map_err(certificate_error)?;
    let issuer = Issuer::new(ca_parameters()?, ca_key);
    let server_key = KeyPair::generate().map_err(certificate_error)?;
    let mut server_parameters =
        CertificateParams::new(vec![address.to_string(), "localhost".to_string()])
            .map_err(certificate_error)?;
    server_parameters.distinguished_name = DistinguishedName::new();
    server_parameters
        .distinguished_name
        .push(DnType::CommonName, address.to_string());
    server_parameters.use_authority_key_identifier_extension = true;
    server_parameters
        .key_usages
        .push(KeyUsagePurpose::DigitalSignature);
    server_parameters
        .extended_key_usages
        .push(ExtendedKeyUsagePurpose::ServerAuth);
    let now = OffsetDateTime::now_utc();
    server_parameters.not_before = now - Duration::days(1);
    server_parameters.not_after = now + Duration::days(365);
    let server_certificate = server_parameters
        .signed_by(&server_key, &issuer)
        .map_err(certificate_error)?;
    let address_slug = address.to_string().replace('.', "-");
    let server_key_path = certificate_dir.join(format!("server-{address_slug}-key.pem"));
    let server_certificate_path = certificate_dir.join(format!("server-{address_slug}.crt"));
    write_private_file(&server_key_path, server_key.serialize_pem().as_bytes())?;
    fs::write(&server_certificate_path, server_certificate.pem())
        .map_err(|error| format!("无法保存局域网 HTTPS 证书: {error}"))?;
    let private_key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(server_key.serialize_der()));
    let tls_config = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![server_certificate.der().clone()], private_key)
        .map_err(|error| format!("无法配置局域网 HTTPS: {error}"))?;
    Ok(CertificateMaterial {
        ca_certificate: ca_certificate_pem,
        tls_config: Arc::new(tls_config),
    })
}

fn ca_parameters() -> Result<CertificateParams, String> {
    let mut parameters = CertificateParams::new(Vec::<String>::new()).map_err(certificate_error)?;
    parameters.distinguished_name = DistinguishedName::new();
    parameters
        .distinguished_name
        .push(DnType::CommonName, "SoundMixer Local CA");
    parameters.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    parameters
        .key_usages
        .extend([KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign]);
    let now = OffsetDateTime::now_utc();
    parameters.not_before = now - Duration::days(1);
    parameters.not_after = now + Duration::days(3650);
    Ok(parameters)
}

fn certificate_error(error: rcgen::Error) -> String {
    format!("无法生成局域网 HTTPS 证书: {error}")
}

fn write_private_file(path: &Path, contents: &[u8]) -> Result<(), String> {
    fs::write(path, contents).map_err(|error| format!("无法保存局域网证书私钥: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("无法限制局域网证书私钥权限: {error}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lan_address_and_interface_priority_are_deterministic_bits_ut() {
        assert!(is_lan_address(Ipv4Addr::new(192, 168, 1, 20)));
        assert!(is_lan_address(Ipv4Addr::new(100, 64, 2, 3)));
        assert!(!is_lan_address(Ipv4Addr::new(8, 8, 8, 8)));
        assert!(interface_priority("en0") < interface_priority("bridge100"));
        assert!(interface_priority("bridge100") < interface_priority("utun4"));
    }

    #[test]
    fn pairing_payload_validation_rejects_wrong_type_and_oversize_bits_ut() {
        let offer = serde_json::json!({ "type": "offer", "sdp": "v=0" });
        assert!(validate_session_description(Some(&offer), "offer").is_ok());
        assert!(validate_session_description(Some(&offer), "answer").is_err());
        let oversized = serde_json::json!({
            "type": "offer",
            "sdp": "x".repeat(128 * 1024 + 1),
        });
        assert!(validate_session_description(Some(&oversized), "offer").is_err());
        assert!(valid_pairing_code("0123456789abcdef"));
        assert!(!valid_pairing_code("../../not-valid"));
    }

    #[tokio::test]
    async fn embedded_server_serves_http_https_and_pairing_bits_ut() {
        let directory =
            std::env::temp_dir().join(format!("soundmixer-local-pairing-{}", uuid::Uuid::new_v4()));
        let server =
            LocalPairingServer::start_with_address(directory.clone(), Ipv4Addr::LOCALHOST, 0, 0)
                .await
                .expect("server should start");
        let info = server.info();
        let client = reqwest::Client::new();
        let health: Value = client
            .get(format!("{}/health", info.local_api_url))
            .send()
            .await
            .expect("HTTP health request should succeed")
            .json()
            .await
            .expect("health response should be JSON");
        assert_eq!(health["ok"], true);
        let ca_certificate = client
            .get(&info.local_ca_url)
            .send()
            .await
            .expect("CA download should succeed")
            .bytes()
            .await
            .expect("CA response should have bytes");
        let root = reqwest::Certificate::from_pem(&ca_certificate)
            .expect("generated CA certificate should parse");
        let secure_client = reqwest::Client::builder()
            .add_root_certificate(root)
            .no_proxy()
            .build()
            .expect("secure test client should build");
        let secure_health: Value = secure_client
            .get(format!("{}/health", info.secure_mobile_url))
            .send()
            .await
            .expect("HTTPS health request should succeed")
            .json()
            .await
            .expect("HTTPS health response should be JSON");
        assert_eq!(secure_health["secure"], true);
        let depth_script = secure_client
            .get(format!("{}/depth-scan.js", info.secure_mobile_url))
            .send()
            .await
            .expect("embedded depth scanner should load over HTTPS");
        assert_eq!(depth_script.status(), StatusCode::OK);
        assert_eq!(
            depth_script.headers()[CONTENT_TYPE],
            "text/javascript; charset=utf-8"
        );
        assert!(depth_script.text().await.unwrap().contains("createDepthScan"));
        let pairing_url = format!(
            "{}/api/pair/0123456789abcdef0123456789abcdef",
            info.local_api_url
        );
        client
            .put(&pairing_url)
            .json(&serde_json::json!({
                "offer": { "type": "offer", "sdp": "v=0" },
            }))
            .send()
            .await
            .expect("offer request should succeed")
            .error_for_status()
            .expect("offer response should be successful");
        let pair_record: Value = client
            .get(pairing_url)
            .send()
            .await
            .expect("pairing GET should succeed")
            .json()
            .await
            .expect("pairing response should be JSON");
        assert_eq!(pair_record["offer"]["type"], "offer");
        drop(server);
        let _ = fs::remove_dir_all(directory);
    }
}
