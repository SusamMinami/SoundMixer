# samluo.top 服务域名接入

> 状态：Cloudflare zone、两个 Custom Domain 和 TLS 已部署；健康检查与配对
> PUT/GET 已通过，仍需中国大陆三网实机验收。

## 服务划分

```text
mobile.samluo.top  -> tuning-expert-mobile Worker
                      手机控制台、一次性 offer/answer 配对

api.samluo.top     -> tuning-expert-auth Worker
                      登录、许可证、微信/支付宝回调与订单

update.samluo.top  -> 预留
                      当前 Updater 继续使用 GitHub Releases
```

手机 PCM 不经过 `mobile.samluo.top`。该域名只提供静态页面和十分钟有效的
WebRTC 配对记录，录音仍通过 DataChannel 点对点传输。

## 前置条件

域名可以继续注册在阿里云，但 Workers Custom Domain 需要 `samluo.top` 成为同一
Cloudflare 账户中的 zone。推荐使用 Cloudflare full DNS setup：

1. 在 Cloudflare 添加 `samluo.top`。
2. 导入并逐项核对阿里云 DNS 中现有的 `A`、`AAAA`、`CNAME`、`MX`、`TXT`、
   `CAA` 等记录。
3. 在阿里云域名控制台把权威 DNS 服务器改为 Cloudflare 分配的两条 nameserver。
4. 等待 Cloudflare 显示 zone 为 `Active`，再部署 Worker Custom Domain。

注册商仍是阿里云；这里只迁移权威 DNS。不要在核对邮件、网站和验证记录前直接改
nameserver。

Cloudflare 官方说明：

- Workers Custom Domains 必须位于 Cloudflare zone：
  <https://developers.cloudflare.com/workers/configuration/routing/custom-domains/>
- 从其他注册商接入 Cloudflare full DNS：
  <https://developers.cloudflare.com/fundamentals/manage-domains/add-site/>

仅在阿里云 DNS 添加指向 `workers.dev` 的 CNAME，不等于 Workers Custom Domain，
也不能可靠解决证书和 Host 路由。Cloudflare Pages 的纯静态子域名可以使用外部
CNAME，但本项目还需要 Durable Object 和授权 Worker，因此不采用只迁移静态页的
拆分方案。

## 部署顺序

### 1. 手机与配对 Worker

仓库已在 `cloudflare/signaling/wrangler.toml` 配置：

```toml
routes = [
  { pattern = "mobile.samluo.top", custom_domain = true }
]
```

部署：

```powershell
cd cloudflare\signaling
npm ci
npm run check
npm run deploy
```

验证：

```powershell
curl.exe -I https://mobile.samluo.top/
curl.exe https://mobile.samluo.top/health
```

### 2. 授权 Worker

仓库已在 `cloudflare/auth/wrangler.toml` 配置 `api.samluo.top`，并将第三方登录
回调基址设置为该域名。先应用 D1 迁移，再配置生产 secret：

```powershell
cd cloudflare\auth
npm ci
npx wrangler d1 migrations apply tuning-expert-auth --remote
npx wrangler secret put LICENSE_PRIVATE_KEY_PKCS8
npx wrangler secret put SESSION_PEPPER
npm run check
npm run deploy
```

微信和支付宝开放平台的回调白名单应分别包含：

```text
https://api.samluo.top/v1/auth/social/callback/wechat
https://api.samluo.top/v1/auth/social/callback/alipay
```

部署后验证：

```powershell
curl.exe https://api.samluo.top/health
```

支付回调 URL 也应使用 `api.samluo.top`，具体 secret 见
`docs/COMMERCIAL_AUTH.md`。

### 3. 桌面正式包

代码默认使用：

```text
TUNING_EXPERT_MOBILE_URL=https://mobile.samluo.top
TUNING_EXPERT_SIGNALING_URL=https://mobile.samluo.top
TUNING_EXPERT_API_URL=https://api.samluo.top
```

构建环境变量仍可覆盖默认值。许可证公钥必须通过
`TUNING_EXPERT_LICENSE_PUBLIC_KEY` 注入正式包。

## 中国大陆访问边界

自有域名可以避开部分网络对 `workers.dev` 公共后缀的直接限制，但免费 Cloudflare
仍使用境外全球网络，不等于中国大陆节点，也不能保证所有运营商稳定可达。
Cloudflare China Network 是 Enterprise 的独立付费能力，并要求 ICP 备案。

因此应用保留两条路径：

1. `mobile.samluo.top`：无需安装本地 CA，操作最简单。
2. 内置 LAN HTTPS：公网不可达时使用，页面、信令和 PCM 均留在局域网。

正式发布前应分别用移动、联通、电信的蜂窝网络和常见家庭宽带验证
`mobile.samluo.top` 与 `api.samluo.top`。
