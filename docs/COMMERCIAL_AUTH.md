# 商业授权与支付设计

> 更新时间：2026-07-25

## 1. 产品模型

桌面端要求登录；新用户优先使用微信或支付宝开放平台扫码，不要求额外注册邮箱。旧邮箱账户继续可用；手机网页和伴侣 App 免费，不要求登录。

| 能力 | 免费版 | 桌面专业版 |
|---|---:|---:|
| 摆位引导 | 是 | 是 |
| 五点左右声道测量 | 是 | 是 |
| 频响与预测结果预览 | 是 | 是 |
| 低延迟 PEQ 结果预览 | 是 | 是 |
| 混合相位 FIR | 否 | 是 |
| 应用系统 EQ | 否 | 是 |
| 响度匹配 A/B | 否 | 是 |
| 保存并应用当前系统校正 | 否 | 是 |

专业版为一次性购买，不使用订阅或大版本升级费。首发支付方式只支持微信支付与支付宝。

桌面端已支持多命名方案、测量中断恢复和本地原始 WAV 归档。按设备插拔自动切换尚未实现。

## 2. 信任边界

- Vue 只负责显示权限，不是安全边界。
- Tauri 后端对专业功能再次调用 `require_pro()`。
- 权益来源是授权服务签发的 Ed25519 许可证。
- 桌面包只包含 Ed25519 公钥，不能自行签发专业版许可证。
- 私钥只保存在 Cloudflare Worker Secret。
- 支付价格只来自 Worker `PRO_PRICE_CNY_FEN`，桌面客户端不能指定金额。
- 微信/支付宝商户密钥只保存在 Worker Secret。
- 微信/支付宝登录使用独立的开放平台应用凭据，不能复用支付商户号冒充 OAuth 登录。
- OAuth `state` 和桌面轮询密钥在 D1 中只保存 SHA-256；第三方 access token 不返回桌面、不持久化。

## 3. 离线许可证

登录成功后，授权服务返回：

```json
{
  "access_token": "在线 API 会话",
  "license_token": "base64url(payload).base64url(ed25519_signature)"
}
```

许可证包含账户、版本和离线到期时间。桌面端验证签名后保存到：

```text
Tauri app_data_dir/auth/license.json
```

默认离线有效期由 `OFFLINE_LICENSE_DAYS` 控制，建议 90 天。离线期间可以使用已有权益；创建支付订单必须重新联网登录。

退出登录会删除本机许可证并清空内存中的测量会话和当前校正结果。按账户保存的本地测量归档不会自动删除，重新登录同一账户后仍可恢复。

## 4. 授权服务

实现位于：

```text
cloudflare/auth/
```

使用 Cloudflare Worker + D1：

- `POST /v1/auth/register`
- `POST /v1/auth/login`
- `POST /v1/auth/social/start`
- `POST /v1/auth/social/status`
- `GET /v1/auth/social/callback/:provider`
- `POST /v1/payments/orders`
- `GET /v1/payments/orders/:id`

当前授权基线部署在：

```text
https://tuning-expert-auth.soundmixer-lab.workers.dev
```

密码使用 PBKDF2-SHA256、随机 salt 和 Cloudflare Web Crypto 允许的 100,000 次迭代保存。访问令牌在 D1 中只保存加 pepper 的 SHA-256。生产上线前仍应评估迁移到专用身份服务或支持内存困难算法的密码服务。

### 创建 D1

```powershell
cd cloudflare\auth
npm install
npx wrangler login
npx wrangler d1 create tuning-expert-auth
```

把输出的 `database_id` 写入 `wrangler.toml`，然后：

```powershell
npx wrangler d1 migrations apply tuning-expert-auth --remote
```

### 生成许可证密钥

跨平台生成：

```sh
node scripts/generate-license-key.mjs
```

Windows PowerShell 也可使用：

```powershell
scripts\generate-license-key.ps1
```

输出：

- `LICENSE_PRIVATE_KEY_PKCS8`：写入 Worker Secret。
- `TUNING_EXPERT_LICENSE_PUBLIC_KEY`：桌面构建环境变量。

私钥文件位于 `.tooling/license-keys`，该目录被 Git 忽略，不得上传。

### Worker Secret

```powershell
npx wrangler secret put LICENSE_PRIVATE_KEY_PKCS8
npx wrangler secret put SESSION_PEPPER
```

## 5. 微信与支付宝扫码登录

登录与支付是两套独立能力。桌面端请求一次性登录 ID、OAuth 授权 URL 和轮询密钥；系统浏览器完成授权后，Worker 绑定开放平台身份，桌面使用轮询密钥领取一次 access token 与 Ed25519 许可证。

微信使用已审核的网站应用、`qrconnect` 和 `snsapi_login`：

- [微信开放平台：网站应用授权登录](https://developers.weixin.qq.com/doc/oplatform/developers/dev/auth/web)

支付宝使用 PC 网页会员授权、`auth_user` 和 `alipay.system.oauth.token`：

- [支付宝开放平台：PC 网页内获取用户信息](https://opendocs.alipay.com/open/284/web/)

D1 迁移：

```powershell
cd cloudflare\auth
npx wrangler d1 migrations apply tuning-expert-auth --remote
```

Worker 配置：

```text
SOCIAL_CALLBACK_BASE_URL
WECHAT_LOGIN_APPID
WECHAT_LOGIN_SECRET
ALIPAY_LOGIN_APP_ID
ALIPAY_LOGIN_PRIVATE_KEY
ALIPAY_LOGIN_PUBLIC_KEY
```

其中 `SOCIAL_CALLBACK_BASE_URL` 必须是已在两家开放平台登记的 HTTPS 域名。配置 Secret：

```powershell
npx wrangler secret put WECHAT_LOGIN_APPID
npx wrangler secret put WECHAT_LOGIN_SECRET
npx wrangler secret put ALIPAY_LOGIN_APP_ID
npx wrangler secret put ALIPAY_LOGIN_PRIVATE_KEY
npx wrangler secret put ALIPAY_LOGIN_PUBLIC_KEY
```

社交身份存于 `social_identities`。为了兼容当前许可证的非空 email 字段，社交账户只在内部生成不可登录的 `.invalid` 标识；界面与许可证显示开放平台昵称，不要求用户提供邮箱。

## 6. 微信支付

使用微信支付 API v3 Native 支付。需要：

```text
WECHAT_MCHID
WECHAT_APPID
WECHAT_MERCHANT_CERT_SERIAL
WECHAT_MERCHANT_PRIVATE_KEY
WECHAT_PLATFORM_PUBLIC_KEY
WECHAT_NOTIFY_URL
```

当前首版通过官方订单查询接口确认支付成功。回调地址仍需配置，后续可增加平台证书验签和回调解密以降低轮询延迟。

商户私钥使用 PKCS#8 PEM，通过：

```powershell
npx wrangler secret put WECHAT_MCHID
npx wrangler secret put WECHAT_APPID
npx wrangler secret put WECHAT_MERCHANT_CERT_SERIAL
npx wrangler secret put WECHAT_MERCHANT_PRIVATE_KEY
npx wrangler secret put WECHAT_PLATFORM_PUBLIC_KEY
npx wrangler secret put WECHAT_NOTIFY_URL
```

## 7. 支付宝

使用支付宝当面付 `alipay.trade.precreate` 和 `alipay.trade.query`。需要：

```text
ALIPAY_APP_ID
ALIPAY_PRIVATE_KEY
ALIPAY_PUBLIC_KEY
ALIPAY_NOTIFY_URL
```

```powershell
npx wrangler secret put ALIPAY_APP_ID
npx wrangler secret put ALIPAY_PRIVATE_KEY
npx wrangler secret put ALIPAY_PUBLIC_KEY
npx wrangler secret put ALIPAY_NOTIFY_URL
```

## 8. 桌面构建配置

授权地址和公钥必须在 Rust 编译时提供，生产包不应依赖用户自行设置环境变量：

```powershell
$env:TUNING_EXPERT_API_URL = 'https://api.example.com'
$env:TUNING_EXPERT_LICENSE_PUBLIC_KEY = '<base64url raw Ed25519 public key>'
scripts\tauri-local.ps1 --bundles nsis
```

开发阶段也可在运行前设置相同环境变量。未配置时，登录页会明确显示授权服务尚未配置，不能伪造登录或专业版。

## 9. 部署前必须完成

1. 在微信开放平台创建并审核网站应用，申请微信登录并登记正式回调域名。
2. 在支付宝开放平台开通会员授权能力并登记正式 HTTPS 回调地址。
3. 注册并认证微信支付与支付宝商户，申请 Native/当面付产品权限。
4. 将当前 Workers 测试域名切换为正式品牌域名，并复核 D1、迁移和 Secret。
5. 将专业版最终价格写入 `PRO_PRICE_CNY_FEN`，单位为人民币分。
6. 增加支付回调验签、幂等处理、退款和对账。
7. 为旧邮箱账户增加邮箱验证、密码重置、验证码和速率限制。
8. 完成隐私政策、用户协议、退款政策、第三方登录说明和中国大陆合规备案评估。
9. 在生产包中固定 API 地址和许可证公钥。
