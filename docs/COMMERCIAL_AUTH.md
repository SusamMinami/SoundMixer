# 商业授权与支付设计

> 更新时间：2026-07-26

## 1. 产品模型

桌面端启动后直接进入首页，所有人都能浏览功能和进入手机配对。手机配对成功后可使用邮箱登录/注册，登录结果通过本次 WebRTC DataChannel 同步给桌面；也可选择只在本次运行有效的游客身份。微信、支付宝和 QQ 登录代码保留，但因个人主体和域名备案成本暂不配置、不作为产品入口。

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

专业版为一次性购买，不使用订阅或大版本升级费。当前采用人工核款：用户通过站外真实个人收款码付款并备注会员邮箱，管理员核对到账后在 D1 中把该邮箱升级为 `pro`。桌面端不展示占位收款码，也不自动相信付款截图。

桌面端已支持多命名方案、测量中断恢复和本地原始 WAV 归档。按设备插拔自动切换尚未实现。

## 2. 信任边界

- Vue 只负责显示权限，不是安全边界。
- 游客是本次运行内的本地免费身份，没有许可证，不能通过 `require_pro()`。
- Tauri 后端对专业功能再次调用 `require_pro()`。
- 权益来源是授权服务签发的 Ed25519 许可证。
- 桌面包只包含 Ed25519 公钥，不能自行签发专业版许可证。
- 私钥只保存在 Cloudflare Worker Secret。
- 人工开通只允许管理员脚本修改 D1；客户端不能把自己升级为专业版。
- 每次人工开通写入 `membership_grants`，付款参考号全局唯一，避免重复用于不同邮箱。
- 微信、支付宝和 QQ 登录使用独立的开放平台应用凭据，不能复用支付商户号冒充 OAuth 登录。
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

默认离线有效期由 `OFFLINE_LICENSE_DAYS` 控制，建议 90 天。离线期间可以使用已有权益；人工升级后需要退出并重新登录，取得新的专业版许可证。

退出登录会删除本机许可证并清空内存中的测量会话和当前校正结果。按账户保存的本地测量归档不会自动删除，重新登录同一账户后仍可恢复。

## 4. 授权服务

实现位于：

```text
cloudflare/auth/
```

使用 Cloudflare Worker + D1：

- `GET /v1/auth/config`
- `POST /v1/auth/register`
- `POST /v1/auth/login`
- `POST /v1/auth/social/start`
- `POST /v1/auth/social/status`
- `GET /v1/auth/social/callback/:provider`
- `POST /v1/payments/orders`
- `GET /v1/payments/orders/:id`

当前正式授权域名：

第三方登录和自动支付 API 作为以后恢复平台接入时的保留实现，当前桌面 UI 不调用自动支付接口。

```text
https://api.samluo.top
```

密码使用 PBKDF2-SHA256、随机 salt 和 Cloudflare Web Crypto 允许的 100,000 次迭代保存。访问令牌在 D1 中只保存加 pepper 的 SHA-256。生产上线前仍应评估迁移到专用身份服务或支持内存困难算法的密码服务。

`GET /v1/auth/config` 只返回邮箱、微信、支付宝、QQ 登录是否已配置，不返回任何 App Secret 或私钥。桌面登录页使用它分别启用登录按钮，避免授权服务在线但开放平台 Secret 缺失时仍展示不可用入口。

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

### 配置 Owner 专业版账户

项目不在客户端内置管理员密码或绕过许可证。Owner 账户仍走正常邮箱登录和 Ed25519 专业版许可证，只是在 D1 中直接设置为 `pro`。先登录 Wrangler 或在当前终端设置 `CLOUDFLARE_API_TOKEN`，应用迁移后执行：

```sh
cd cloudflare/auth
export OWNER_EMAIL='owner@example.com'
read -s OWNER_PASSWORD
export OWNER_PASSWORD
export OWNER_DISPLAY_NAME='SoundMixer Owner'
npm run provision-owner
unset OWNER_PASSWORD
```

脚本要求至少 12 位密码，使用与 Worker 相同的 PBKDF2-SHA256 参数生成随机 salt 和哈希，只把哈希写入临时 SQL，并在执行后删除临时目录。重复执行会重设该邮箱密码、升级为 `pro` 并使旧在线会话失效。不要把真实密码写入仓库、命令参数或聊天记录。

### 人工核款后开通专业版

用户必须先用目标邮箱完成注册。管理员核对真实到账记录后，在本机终端执行：

```sh
cd cloudflare/auth
export MEMBER_EMAIL='member@example.com'
export PAYMENT_REFERENCE='平台交易号或唯一核款编号'
export GRANTED_BY='SoundMixer Owner'
export GRANT_NOTE='可选备注'
npm run grant-pro
unset MEMBER_EMAIL PAYMENT_REFERENCE GRANTED_BY GRANT_NOTE
```

`grant-pro` 不读取或重设用户密码。它会：

1. 拒绝尚未注册的邮箱。
2. 拒绝已绑定其他邮箱的付款参考号。
3. 把用户 `plan` 更新为 `pro`。
4. 写入 `membership_grants` 审计记录。
5. 清除旧在线会话，要求用户重新登录并领取新的签名许可证。

个人收款码的商用范围、备注能力、退款和对账规则受收款平台条款约束。正式公开销售前应确认平台允许该用途，并在独立购买页说明价格、交付时效、退款方式和联系方式。

## 5. 微信、支付宝与 QQ 登录

本节为保留实现，当前不配置对应 Secrets，`/v1/auth/config` 会持续返回三项 `false`，登录页仅显示“暂未开放”。以后完成主体资质与备案后可恢复接入。

登录与支付是两套独立能力。桌面端请求一次性登录 ID、OAuth 授权 URL 和轮询密钥；系统浏览器完成授权后，Worker 绑定开放平台身份，桌面使用轮询密钥领取一次 access token 与 Ed25519 许可证。

微信使用已审核的网站应用、`qrconnect` 和 `snsapi_login`：

- [微信开放平台：网站应用授权登录](https://developers.weixin.qq.com/doc/oplatform/developers/dev/auth/web)

支付宝使用 PC 网页会员授权、`auth_user` 和 `alipay.system.oauth.token`：

- [支付宝开放平台：PC 网页内获取用户信息](https://opendocs.alipay.com/open/284/web/)

QQ 使用网站应用 OAuth 2.0 Authorization Code、`get_user_info` 和 OpenID：

- [QQ 互联：使用 Authorization Code 获取 Access Token](https://wiki.connect.qq.com/%E4%BD%BF%E7%94%A8authorization_code%E8%8E%B7%E5%8F%96access_token)
- [QQ 互联：网站应用审核规范](https://wiki.connect.qq.com/%E7%BD%91%E7%AB%99%E5%AE%A1%E6%A0%B8%E8%A7%84%E8%8C%83)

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
QQ_LOGIN_APP_ID
QQ_LOGIN_APP_KEY
```

其中 `SOCIAL_CALLBACK_BASE_URL` 必须是已在两家开放平台登记的 HTTPS 域名。配置 Secret：

```powershell
npx wrangler secret put WECHAT_LOGIN_APPID
npx wrangler secret put WECHAT_LOGIN_SECRET
npx wrangler secret put ALIPAY_LOGIN_APP_ID
npx wrangler secret put ALIPAY_LOGIN_PRIVATE_KEY
npx wrangler secret put ALIPAY_LOGIN_PUBLIC_KEY
npx wrangler secret put QQ_LOGIN_APP_ID
npx wrangler secret put QQ_LOGIN_APP_KEY
```

当前测试 Worker 的回调地址必须分别登记为：

```text
https://tuning-expert-auth.soundmixer-lab.workers.dev/v1/auth/social/callback/wechat
https://tuning-expert-auth.soundmixer-lab.workers.dev/v1/auth/social/callback/alipay
https://tuning-expert-auth.soundmixer-lab.workers.dev/v1/auth/social/callback/qq
```

微信必须使用已审核的“网站应用”并开通 `snsapi_login`，不能使用小程序 AppID、公众号 AppID 或支付 AppID 替代。支付宝必须为应用开通 PC 网页会员授权 `auth_user`，Worker 中的登录私钥必须与支付宝开放平台登记的应用公钥配对。QQ 必须创建网站应用，登记完整的 `/v1/auth/social/callback/qq` 回调 URL；未上线应用通常只允许开发者或协作者账号登录。

当前申请主体为个人、现有自有域名尚未备案。可以先尝试创建开发应用和联调开发者账号，但 QQ 网站应用正式审核明确要求网站地址与回调地址完成工信部备案；微信网站应用也需要先通过开放平台开发者资质认证。因此当前不能把任一第三方登录标记为生产可用。建议完成备案后给 Worker 绑定自定义域名，例如 `auth.example.com`，再同步修改 `SOCIAL_CALLBACK_BASE_URL` 和三家回调白名单。

社交身份存于 `social_identities`。为了兼容当前许可证的非空 email 字段，社交账户只在内部生成不可登录的 `.invalid` 标识；界面与许可证显示开放平台昵称，不要求用户提供邮箱。

## 6. 微信支付（保留、未启用）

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

## 7. 支付宝（保留、未启用）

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
$env:TUNING_EXPERT_API_URL = 'https://api.samluo.top'
$env:TUNING_EXPERT_LICENSE_PUBLIC_KEY = '<base64url raw Ed25519 public key>'
scripts\tauri-local.ps1 --bundles nsis
```

开发阶段也可在运行前设置相同环境变量。未配置时，登录页会明确显示授权服务尚未配置，不能伪造登录或专业版。

macOS 本地可生成一个不带 `TUNING_EXPERT_DEV_AUTH` 绕过、但预置测试授权服务与本地许可证公钥的登录构建：

```sh
scripts/build-macos-authenticated.sh
```

该脚本默认使用 `https://tuning-expert-auth.soundmixer-lab.workers.dev` 和 `.tooling/license-keys/license-public.base64url`。必须确认远端 Worker 的 `LICENSE_PRIVATE_KEY_PKCS8` 与该公钥配对，否则桌面会拒绝服务端许可证。GitHub Release 工作流统一使用 `TUNING_EXPERT_API_URL`；旧的 `TUNING_EXPERT_AUTH_URL` 仅作为 Secrets 迁移兼容来源。

## 9. 部署前必须完成

1. 在 `samluo.top` 部署可公开访问的产品页、隐私政策、用户协议、价格、人工交付时效与退款说明。
2. 确认个人收款码允许当前商业用途，并建立核款、退款和每日对账记录。
3. 为邮箱账户增加邮箱验证、密码重置、验证码和登录速率限制。
4. 对 `grant-pro` 的操作权限、付款参考号和 D1 审计记录做定期复核。
5. 复核 `api.samluo.top` Custom Domain、D1 `0001`–`0004` 迁移、Worker Secrets 和线上 `/health`、`/v1/auth/config`。
6. 在生产包中固定 `https://api.samluo.top`、许可证公钥及签名配置。
7. 使用真实手机验证“配对 → 手机邮箱登录/游客 → 桌面状态同步 → 麦克风授权”完整流程。
8. 若以后恢复第三方登录，再完成域名备案、平台审核、回调白名单和 Secrets 配置；未完成前保持微信、支付宝、QQ 三项能力为 `false`。
