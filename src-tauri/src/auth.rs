use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use reqwest::{Client, StatusCode};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;
use uuid::Uuid;

const LICENSE_FILE_NAME: &str = "license.json";
const PRODUCT_ID: &str = "desktop_pro";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountPlan {
    #[default]
    Free,
    Pro,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LicenseClaims {
    pub license_id: String,
    pub user_id: String,
    pub email: String,
    pub display_name: Option<String>,
    pub plan: AccountPlan,
    pub issued_at: u64,
    pub offline_expires_at: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthStatus {
    pub signed_in: bool,
    pub is_guest: bool,
    pub user_id: Option<String>,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub plan: AccountPlan,
    pub is_pro: bool,
    pub offline: bool,
    pub offline_expires_at: Option<u64>,
    pub api_configured: bool,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SocialLoginCapabilities {
    pub wechat: bool,
    pub alipay: bool,
    pub qq: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AuthCapabilities {
    pub email_login: bool,
    pub social_login: SocialLoginCapabilities,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthClientConfig {
    pub api_url: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PaymentProvider {
    Wechat,
    Alipay,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SocialProvider {
    Wechat,
    Alipay,
    Qq,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentOrder {
    pub order_id: String,
    pub provider: PaymentProvider,
    pub status: PaymentStatus,
    pub qr_code_url: String,
    pub amount_cny_fen: u32,
    pub expires_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SocialLoginStart {
    pub login_id: String,
    pub provider: SocialProvider,
    pub authorization_url: String,
    pub poll_secret: String,
    pub expires_at: u64,
    pub poll_interval_seconds: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SocialLoginCheck {
    pub status: String,
    pub message: Option<String>,
    pub auth_status: Option<AuthStatus>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PaymentStatus {
    Pending,
    Paid,
    Closed,
    Expired,
}

#[derive(Debug, Deserialize)]
struct AuthResponse {
    access_token: String,
    license_token: String,
}

#[derive(Debug, Serialize)]
struct CredentialsRequest<'a> {
    email: &'a str,
    password: &'a str,
    client: &'static str,
}

#[derive(Debug, Serialize)]
struct CreateOrderRequest {
    provider: PaymentProvider,
    product_id: &'static str,
}

#[derive(Debug, Serialize)]
struct SocialLoginStartRequest {
    provider: SocialProvider,
    client: &'static str,
}

#[derive(Debug, Serialize)]
struct SocialLoginPollRequest<'a> {
    login_id: &'a str,
    poll_secret: &'a str,
}

#[derive(Debug, Deserialize)]
struct SocialLoginPollResponse {
    status: String,
    message: Option<String>,
    access_token: Option<String>,
    license_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PaymentStatusResponse {
    order_id: String,
    provider: PaymentProvider,
    status: PaymentStatus,
    qr_code_url: String,
    amount_cny_fen: u32,
    expires_at: u64,
    license_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ApiError {
    message: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredLicense {
    token: String,
}

pub struct AuthService {
    state_dir: PathBuf,
    api_url: Option<String>,
    verifying_key: Option<VerifyingKey>,
    client: Client,
    access_token: Mutex<Option<String>>,
    guest_claims: Mutex<Option<LicenseClaims>>,
    #[cfg(any(debug_assertions, feature = "test-entitlement"))]
    developer_claims: Option<LicenseClaims>,
}

impl AuthService {
    pub fn new(state_dir: PathBuf) -> Self {
        let api_url = configured_value(
            "TUNING_EXPERT_API_URL",
            option_env!("TUNING_EXPERT_API_URL"),
        )
        .or_else(|| Some("https://api.samluo.top".to_string()))
        .map(|value| value.trim_end_matches('/').to_string());
        let verifying_key = configured_value(
            "TUNING_EXPERT_LICENSE_PUBLIC_KEY",
            option_env!("TUNING_EXPERT_LICENSE_PUBLIC_KEY"),
        )
        .and_then(|value| decode_verifying_key(&value).ok());
        Self {
            state_dir,
            api_url,
            verifying_key,
            client: Client::builder()
                .timeout(Duration::from_secs(15))
                .build()
                .expect("failed to build authorization HTTP client"),
            access_token: Mutex::new(None),
            guest_claims: Mutex::new(None),
            #[cfg(any(debug_assertions, feature = "test-entitlement"))]
            developer_claims: developer_claims(),
        }
    }

    #[cfg(test)]
    fn with_key(state_dir: PathBuf, verifying_key: VerifyingKey) -> Self {
        Self {
            state_dir,
            api_url: Some("https://api.example.test".to_string()),
            verifying_key: Some(verifying_key),
            client: Client::new(),
            access_token: Mutex::new(None),
            guest_claims: Mutex::new(None),
            developer_claims: None,
        }
    }

    pub async fn status(&self) -> AuthStatus {
        #[cfg(any(debug_assertions, feature = "test-entitlement"))]
        if let Some(claims) = self.developer_claims.clone() {
            let is_pro = claims.plan == AccountPlan::Pro;
            return AuthStatus {
                signed_in: true,
                is_guest: false,
                user_id: Some(claims.user_id),
                email: Some(claims.email),
                display_name: claims.display_name,
                plan: claims.plan,
                is_pro,
                offline: true,
                offline_expires_at: None,
                api_configured: false,
                message: if cfg!(feature = "test-entitlement") {
                    "全功能测试构建：已开放专业版功能，不得作为正式发行包".to_string()
                } else {
                    "本地开发测试授权，仅用于未签名 debug 构建".to_string()
                },
            };
        }
        match self.load_claims() {
            Ok(claims) => {
                return status_from_claims(
                    claims,
                    self.access_token.lock().await.is_none(),
                    self.is_configured(),
                );
            }
            Err(error) => {
                if let Some(claims) = self.guest_claims.lock().await.clone() {
                    return status_from_guest(claims, self.is_configured());
                }
                AuthStatus {
                    signed_in: false,
                    is_guest: false,
                    user_id: None,
                    email: None,
                    display_name: None,
                    plan: AccountPlan::Free,
                    is_pro: false,
                    offline: false,
                    offline_expires_at: None,
                    api_configured: self.is_configured(),
                    message: error,
                }
            }
        }
    }

    pub fn client_config(&self) -> AuthClientConfig {
        AuthClientConfig {
            api_url: self.api_url.clone(),
        }
    }

    pub async fn login(&self, email: &str, password: &str) -> Result<AuthStatus, String> {
        self.authenticate("/v1/auth/login", email, password).await
    }

    pub async fn capabilities(&self) -> Result<AuthCapabilities, String> {
        if !self.is_configured() {
            return Ok(AuthCapabilities::default());
        }
        self.public_request::<(), AuthCapabilities>(reqwest::Method::GET, "/v1/auth/config", None)
            .await
    }

    pub async fn register(&self, email: &str, password: &str) -> Result<AuthStatus, String> {
        self.authenticate("/v1/auth/register", email, password)
            .await
    }

    pub async fn start_social_login(
        &self,
        provider: SocialProvider,
    ) -> Result<SocialLoginStart, String> {
        self.public_request(
            reqwest::Method::POST,
            "/v1/auth/social/start",
            Some(&SocialLoginStartRequest {
                provider,
                client: "desktop",
            }),
        )
        .await
    }

    pub async fn check_social_login(
        &self,
        login_id: &str,
        poll_secret: &str,
    ) -> Result<SocialLoginCheck, String> {
        Uuid::parse_str(login_id).map_err(|_| "第三方登录 ID 无效".to_string())?;
        if poll_secret.len() < 32 || poll_secret.len() > 128 {
            return Err("第三方登录轮询密钥无效".to_string());
        }
        let response: SocialLoginPollResponse = self
            .public_request(
                reqwest::Method::POST,
                "/v1/auth/social/status",
                Some(&SocialLoginPollRequest {
                    login_id,
                    poll_secret,
                }),
            )
            .await?;
        if response.status != "complete" {
            return Ok(SocialLoginCheck {
                status: response.status,
                message: response.message,
                auth_status: None,
            });
        }
        let access_token = response
            .access_token
            .ok_or_else(|| "第三方登录未返回访问令牌".to_string())?;
        let license_token = response
            .license_token
            .ok_or_else(|| "第三方登录未返回许可证".to_string())?;
        let claims = self.verify_license(&license_token)?;
        self.persist_license(&license_token)?;
        *self.access_token.lock().await = Some(access_token);
        *self.guest_claims.lock().await = None;
        Ok(SocialLoginCheck {
            status: "complete".to_string(),
            message: None,
            auth_status: Some(status_from_claims(claims, false, self.is_configured())),
        })
    }

    pub async fn logout(&self) -> Result<(), String> {
        *self.access_token.lock().await = None;
        *self.guest_claims.lock().await = None;
        let path = self.license_path();
        if path.exists() {
            std::fs::remove_file(path).map_err(|error| format!("无法清除本地许可证: {error}"))?;
        }
        Ok(())
    }

    pub async fn require_authenticated(&self) -> Result<LicenseClaims, String> {
        #[cfg(any(debug_assertions, feature = "test-entitlement"))]
        if let Some(claims) = self.developer_claims.clone() {
            return Ok(claims);
        }
        match self.load_claims() {
            Ok(claims) => Ok(claims),
            Err(_) => self
                .guest_claims
                .lock()
                .await
                .clone()
                .ok_or_else(|| "请先登录账户或选择游客继续".to_string()),
        }
    }

    pub async fn start_guest_session(&self) -> AuthStatus {
        if let Ok(claims) = self.load_claims() {
            return status_from_claims(
                claims,
                self.access_token.lock().await.is_none(),
                self.is_configured(),
            );
        }
        let mut guest = self.guest_claims.lock().await;
        let claims = guest
            .get_or_insert_with(|| LicenseClaims {
                license_id: format!("guest-{}", Uuid::new_v4()),
                user_id: format!("guest-{}", Uuid::new_v4()),
                email: "guest@local.invalid".to_string(),
                display_name: Some("游客".to_string()),
                plan: AccountPlan::Free,
                issued_at: now_unix(),
                offline_expires_at: None,
            })
            .clone();
        status_from_guest(claims, self.is_configured())
    }

    pub async fn accept_paired_auth(
        &self,
        access_token: String,
        license_token: String,
    ) -> Result<AuthStatus, String> {
        if !(32..=256).contains(&access_token.len())
            || !access_token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err("手机登录访问令牌无效".to_string());
        }
        if !(64..=4096).contains(&license_token.len()) {
            return Err("手机登录许可证无效".to_string());
        }
        let claims = self.verify_license(&license_token)?;
        self.persist_license(&license_token)?;
        *self.access_token.lock().await = Some(access_token);
        *self.guest_claims.lock().await = None;
        Ok(status_from_claims(claims, false, self.is_configured()))
    }

    pub async fn require_pro(&self) -> Result<LicenseClaims, String> {
        let claims = self.require_authenticated().await?;
        if claims.plan != AccountPlan::Pro {
            return Err("此功能需要桌面专业版".to_string());
        }
        Ok(claims)
    }

    pub async fn create_payment_order(
        &self,
        provider: PaymentProvider,
    ) -> Result<PaymentOrder, String> {
        self.require_authenticated().await?;
        let response: PaymentOrder = self
            .authorized_request(
                reqwest::Method::POST,
                "/v1/payments/orders",
                Some(&CreateOrderRequest {
                    provider,
                    product_id: PRODUCT_ID,
                }),
            )
            .await?;
        Ok(response)
    }

    pub async fn check_payment_order(&self, order_id: &str) -> Result<PaymentOrder, String> {
        if order_id.is_empty()
            || !order_id
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
        {
            return Err("支付订单号无效".to_string());
        }
        let path = format!("/v1/payments/orders/{order_id}");
        let response: PaymentStatusResponse = self
            .authorized_request::<(), _>(reqwest::Method::GET, &path, None)
            .await?;
        if response.status == PaymentStatus::Paid {
            let token = response
                .license_token
                .as_deref()
                .ok_or_else(|| "支付成功但授权服务未返回许可证".to_string())?;
            let claims = self.verify_license(token)?;
            if claims.plan != AccountPlan::Pro {
                return Err("授权服务返回的许可证不是专业版".to_string());
            }
            self.persist_license(token)?;
        }
        Ok(PaymentOrder {
            order_id: response.order_id,
            provider: response.provider,
            status: response.status,
            qr_code_url: response.qr_code_url,
            amount_cny_fen: response.amount_cny_fen,
            expires_at: response.expires_at,
        })
    }

    fn is_configured(&self) -> bool {
        self.api_url.is_some() && self.verifying_key.is_some()
    }

    async fn authenticate(
        &self,
        path: &str,
        email: &str,
        password: &str,
    ) -> Result<AuthStatus, String> {
        let email = email.trim();
        if !email.contains('@') || email.len() > 254 {
            return Err("请输入有效邮箱地址".to_string());
        }
        if password.len() < 8 || password.len() > 128 {
            return Err("密码长度必须为 8–128 个字符".to_string());
        }
        let response: AuthResponse = self
            .public_request(
                reqwest::Method::POST,
                path,
                Some(&CredentialsRequest {
                    email,
                    password,
                    client: "desktop",
                }),
            )
            .await?;
        let claims = self.verify_license(&response.license_token)?;
        if !claims.email.eq_ignore_ascii_case(email) {
            return Err("许可证账户与登录账户不一致".to_string());
        }
        self.persist_license(&response.license_token)?;
        *self.access_token.lock().await = Some(response.access_token);
        *self.guest_claims.lock().await = None;
        Ok(status_from_claims(claims, false, self.is_configured()))
    }

    async fn public_request<B: Serialize + ?Sized, R: DeserializeOwned>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<R, String> {
        let api_url = self
            .api_url
            .as_ref()
            .ok_or_else(|| "尚未配置授权服务地址".to_string())?;
        if self.verifying_key.is_none() {
            return Err("尚未配置许可证公钥".to_string());
        }
        let mut request = self.client.request(method, format!("{api_url}{path}"));
        if let Some(body) = body {
            request = request.json(body);
        }
        parse_response(request.send().await.map_err(network_error)?).await
    }

    async fn authorized_request<B: Serialize + ?Sized, R: DeserializeOwned>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<R, String> {
        let access_token = self
            .access_token
            .lock()
            .await
            .clone()
            .ok_or_else(|| "离线许可证可继续使用，但购买前需要重新登录".to_string())?;
        let api_url = self
            .api_url
            .as_ref()
            .ok_or_else(|| "尚未配置授权服务地址".to_string())?;
        let mut request = self
            .client
            .request(method, format!("{api_url}{path}"))
            .bearer_auth(access_token);
        if let Some(body) = body {
            request = request.json(body);
        }
        parse_response(request.send().await.map_err(network_error)?).await
    }

    fn load_claims(&self) -> Result<LicenseClaims, String> {
        let key = self
            .verifying_key
            .as_ref()
            .ok_or_else(|| "许可证公钥未配置".to_string())?;
        let content =
            std::fs::read_to_string(self.license_path()).map_err(|_| "尚未登录".to_string())?;
        let stored: StoredLicense =
            serde_json::from_str(&content).map_err(|_| "本地许可证已损坏".to_string())?;
        verify_license_token(&stored.token, key)
    }

    fn verify_license(&self, token: &str) -> Result<LicenseClaims, String> {
        let key = self
            .verifying_key
            .as_ref()
            .ok_or_else(|| "许可证公钥未配置".to_string())?;
        verify_license_token(token, key)
    }

    fn persist_license(&self, token: &str) -> Result<(), String> {
        std::fs::create_dir_all(&self.state_dir)
            .map_err(|error| format!("无法创建授权目录: {error}"))?;
        let destination = self.license_path();
        let temporary = destination.with_extension("tmp");
        let content = serde_json::to_vec(&StoredLicense {
            token: token.to_string(),
        })
        .map_err(|error| format!("无法序列化许可证: {error}"))?;
        std::fs::write(&temporary, content).map_err(|error| format!("无法写入许可证: {error}"))?;
        replace_file(&temporary, &destination)
    }

    fn license_path(&self) -> PathBuf {
        self.state_dir.join(LICENSE_FILE_NAME)
    }
}

fn configured_value(name: &str, compiled: Option<&str>) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            compiled
                .map(str::to_string)
                .filter(|value| !value.trim().is_empty())
        })
}

#[cfg(any(debug_assertions, feature = "test-entitlement"))]
fn developer_claims() -> Option<LicenseClaims> {
    #[cfg(feature = "test-entitlement")]
    let plan = AccountPlan::Pro;
    #[cfg(not(feature = "test-entitlement"))]
    let plan = {
        let configured = configured_value(
            "TUNING_EXPERT_DEV_AUTH",
            option_env!("TUNING_EXPERT_DEV_AUTH"),
        )
        .unwrap_or_else(|| "pro".to_string());
        match configured.trim().to_ascii_lowercase().as_str() {
            "free" => AccountPlan::Free,
            "pro" => AccountPlan::Pro,
            invalid => {
                eprintln!("忽略无效的 TUNING_EXPERT_DEV_AUTH={invalid:?}，仅支持 free 或 pro");
                return None;
            }
        }
    };
    let test_release = cfg!(feature = "test-entitlement");
    Some(LicenseClaims {
        license_id: if test_release {
            "local-test-release-license".to_string()
        } else {
            "local-debug-license".to_string()
        },
        user_id: if test_release {
            "local-test-release-user".to_string()
        } else {
            "local-debug-user".to_string()
        },
        email: if test_release {
            "test-release@localhost".to_string()
        } else {
            "debug@localhost".to_string()
        },
        display_name: Some(if test_release {
            "全功能测试版".to_string()
        } else {
            "本地实机测试".to_string()
        }),
        plan,
        issued_at: now_unix(),
        offline_expires_at: None,
    })
}

fn decode_verifying_key(encoded: &str) -> Result<VerifyingKey, String> {
    let bytes = URL_SAFE_NO_PAD
        .decode(encoded.trim())
        .map_err(|_| "许可证公钥不是有效的 base64url".to_string())?;
    let bytes: [u8; 32] = bytes
        .try_into()
        .map_err(|_| "许可证公钥必须为 32 字节 Ed25519 公钥".to_string())?;
    VerifyingKey::from_bytes(&bytes).map_err(|_| "许可证公钥无效".to_string())
}

fn verify_license_token(token: &str, key: &VerifyingKey) -> Result<LicenseClaims, String> {
    let mut parts = token.split('.');
    let payload = parts.next().unwrap_or_default();
    let signature = parts.next().unwrap_or_default();
    if payload.is_empty() || signature.is_empty() || parts.next().is_some() {
        return Err("许可证格式无效".to_string());
    }
    let signature_bytes = URL_SAFE_NO_PAD
        .decode(signature)
        .map_err(|_| "许可证签名编码无效".to_string())?;
    let signature =
        Signature::from_slice(&signature_bytes).map_err(|_| "许可证签名长度无效".to_string())?;
    key.verify(payload.as_bytes(), &signature)
        .map_err(|_| "许可证签名验证失败".to_string())?;
    let payload = URL_SAFE_NO_PAD
        .decode(payload)
        .map_err(|_| "许可证内容编码无效".to_string())?;
    let claims: LicenseClaims =
        serde_json::from_slice(&payload).map_err(|_| "许可证内容无效".to_string())?;
    if claims.user_id.is_empty() || claims.email.is_empty() || claims.license_id.is_empty() {
        return Err("许可证缺少账户信息".to_string());
    }
    if let Some(expires_at) = claims.offline_expires_at {
        if now_unix() > expires_at {
            return Err("离线许可证已过期，请联网重新登录".to_string());
        }
    }
    Ok(claims)
}

fn status_from_claims(claims: LicenseClaims, offline: bool, api_configured: bool) -> AuthStatus {
    let is_pro = claims.plan == AccountPlan::Pro;
    AuthStatus {
        signed_in: true,
        is_guest: false,
        user_id: Some(claims.user_id),
        email: Some(claims.email),
        display_name: claims.display_name,
        plan: claims.plan,
        is_pro,
        offline,
        offline_expires_at: claims.offline_expires_at,
        api_configured,
        message: if offline {
            "已使用本机签名许可证离线登录".to_string()
        } else if is_pro {
            "桌面专业版已激活".to_string()
        } else {
            "免费版账户已登录".to_string()
        },
    }
}

fn status_from_guest(claims: LicenseClaims, api_configured: bool) -> AuthStatus {
    AuthStatus {
        signed_in: false,
        is_guest: true,
        user_id: Some(claims.user_id),
        email: None,
        display_name: Some("游客".to_string()),
        plan: AccountPlan::Free,
        is_pro: false,
        offline: true,
        offline_expires_at: None,
        api_configured,
        message: "游客模式仅在本次运行有效，可完成测量和结果预览".to_string(),
    }
}

async fn parse_response<R: DeserializeOwned>(response: reqwest::Response) -> Result<R, String> {
    let status = response.status();
    if status.is_success() {
        return response
            .json()
            .await
            .map_err(|error| format!("授权服务响应格式无效: {error}"));
    }
    let message = response
        .json::<ApiError>()
        .await
        .ok()
        .and_then(|error| error.message)
        .unwrap_or_else(|| default_http_error(status));
    Err(message)
}

fn default_http_error(status: StatusCode) -> String {
    match status {
        StatusCode::UNAUTHORIZED => "邮箱或密码错误".to_string(),
        StatusCode::CONFLICT => "该邮箱已经注册".to_string(),
        StatusCode::TOO_MANY_REQUESTS => "请求过于频繁，请稍后重试".to_string(),
        _ => format!("授权服务返回错误: {status}"),
    }
}

fn network_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "连接授权服务超时".to_string()
    } else {
        format!("无法连接授权服务: {error}")
    }
}

fn replace_file(source: &Path, destination: &Path) -> Result<(), String> {
    if destination.exists() {
        std::fs::remove_file(destination).map_err(|error| format!("无法更新许可证: {error}"))?;
    }
    std::fs::rename(source, destination).map_err(|error| format!("无法保存许可证: {error}"))
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn signed_token(
        signing_key: &SigningKey,
        plan: AccountPlan,
        expires_at: Option<u64>,
    ) -> String {
        let claims = LicenseClaims {
            license_id: "license-1".to_string(),
            user_id: "user-1".to_string(),
            email: "user@example.com".to_string(),
            display_name: Some("测试用户".to_string()),
            plan,
            issued_at: now_unix(),
            offline_expires_at: expires_at,
        };
        let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims).unwrap());
        let signature = signing_key.sign(payload.as_bytes());
        format!("{payload}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
    }

    #[tokio::test]
    async fn signed_pro_license_supports_offline_entitlement_bits_ut() {
        let signing_key = SigningKey::from_bytes(&[7_u8; 32]);
        let root = std::env::temp_dir().join(format!("tuning-auth-{}", uuid::Uuid::new_v4()));
        let service = AuthService::with_key(root.clone(), signing_key.verifying_key());
        let token = signed_token(&signing_key, AccountPlan::Pro, None);
        service.persist_license(&token).unwrap();

        let status = service.status().await;
        assert!(status.signed_in);
        assert!(status.is_pro);
        assert!(status.offline);
        service.require_pro().await.unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(feature = "test-entitlement")]
    #[tokio::test]
    async fn test_entitlement_build_forces_local_pro_access_bits_ut() {
        let root = std::env::temp_dir().join(format!("tuning-test-release-{}", Uuid::new_v4()));
        let service = AuthService::new(root);

        let status = service.status().await;
        assert!(status.signed_in);
        assert!(status.is_pro);
        assert_eq!(status.display_name.as_deref(), Some("全功能测试版"));
        assert!(status.message.contains("不得作为正式发行包"));
        assert_eq!(service.require_pro().await.unwrap().plan, AccountPlan::Pro);
    }

    #[tokio::test]
    async fn free_license_cannot_use_pro_features_bits_ut() {
        let signing_key = SigningKey::from_bytes(&[8_u8; 32]);
        let root = std::env::temp_dir().join(format!("tuning-auth-{}", uuid::Uuid::new_v4()));
        let service = AuthService::with_key(root.clone(), signing_key.verifying_key());
        service
            .persist_license(&signed_token(&signing_key, AccountPlan::Free, None))
            .unwrap();

        assert!(service.require_authenticated().await.is_ok());
        assert_eq!(
            service.require_pro().await.unwrap_err(),
            "此功能需要桌面专业版"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn guest_session_allows_measurement_but_not_pro_features_bits_ut() {
        let signing_key = SigningKey::from_bytes(&[10_u8; 32]);
        let root = std::env::temp_dir().join(format!("tuning-auth-{}", uuid::Uuid::new_v4()));
        let service = AuthService::with_key(root, signing_key.verifying_key());

        let status = service.start_guest_session().await;
        assert!(!status.signed_in);
        assert!(status.is_guest);
        assert!(service.require_authenticated().await.is_ok());
        assert_eq!(
            service.require_pro().await.unwrap_err(),
            "此功能需要桌面专业版"
        );

        service.logout().await.unwrap();
        assert!(service.require_authenticated().await.is_err());
    }

    #[tokio::test]
    async fn paired_mobile_auth_requires_a_valid_signed_license_bits_ut() {
        let signing_key = SigningKey::from_bytes(&[11_u8; 32]);
        let root = std::env::temp_dir().join(format!("tuning-auth-{}", uuid::Uuid::new_v4()));
        let service = AuthService::with_key(root.clone(), signing_key.verifying_key());
        let token = signed_token(&signing_key, AccountPlan::Free, None);

        let status = service
            .accept_paired_auth("a".repeat(43), token)
            .await
            .unwrap();
        assert!(status.signed_in);
        assert!(!status.is_guest);
        assert!(service.require_authenticated().await.is_ok());

        service.logout().await.unwrap();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn expired_or_tampered_license_is_rejected_bits_ut() {
        let signing_key = SigningKey::from_bytes(&[9_u8; 32]);
        let expired = signed_token(
            &signing_key,
            AccountPlan::Pro,
            Some(now_unix().saturating_sub(1)),
        );
        assert!(verify_license_token(&expired, &signing_key.verifying_key()).is_err());

        let mut tampered = signed_token(&signing_key, AccountPlan::Pro, None);
        tampered.replace_range(0..1, "A");
        assert!(verify_license_token(&tampered, &signing_key.verifying_key()).is_err());
    }
}
