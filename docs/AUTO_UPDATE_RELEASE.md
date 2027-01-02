# macOS 自动更新与发布

桌面端启动 3 秒后仅静默检查 GitHub Releases 的版本元数据。发现更高版本时，右下角提示；点击通知中的“查看更新”，或从首页版本/账户入口进入账户页并手动检查发现新版，会弹出当前版本、新版本及发布说明。只有用户点击弹窗内的“下载并更新”才下载、验证签名、安装并在完成后重启。选择“稍后”或按 Esc 不会下载。长说明保留全部文字及换行、支持滚动；不执行 HTML、Markdown 链接或脚本。

更新地址固定为：

```text
https://github.com/SusamMinami/SoundMixer/releases/latest/download/latest.json
```

Updater 会使用 `src-tauri/tauri.conf.json` 中的公钥强制验证更新签名。签名不匹配的文件不会安装。

## 本地测试包

本地手动测试与正式自动更新签名严格分离。当前正式客户端信任的 Updater 公钥 ID 是
`19BC6C94B70C8CE1`（固定于 `src-tauri/tauri.conf.json`）；不得未经迁移流程修改此公钥。

旧本地 `.tooling/updater/soundmixer.key.pub` 的公钥 ID 为
`491AA7713357E2DC`，不属于现有正式客户端的信任链。旧密钥保留，不读取、不删除，也不得拿来签装正式更新。

构建当前 Mac 的本地测试包：

```sh
npm install
scripts/build-macos-test.sh
```

需要真实授权服务而非本地测试身份时可使用 `scripts/build-macos-authenticated.sh`。
两个入口均只进行 macOS 应用代码签名并验证，不读取 Updater 密钥；显式关闭本地
`createUpdaterArtifacts`，仅生成用于手动安装的应用：

```text
src-tauri/target/debug/bundle/macos/调音专家.app
```

如果同一调试目录还残留历史 `.app.tar.gz` 或 `.sig`，本地脚本将这些固定名称的旧产物移至
`src-tauri/target/debug/legacy-updater.*` 留存，以免误认为本轮发布产物；不删除它们。
当前本地包默认 ad-hoc 代码签名，不具备 Developer ID 信任链，不作为正式发布包。
平台代码签名和 Updater 更新签名是不同的机制。

## GitHub Secrets

正式发布工作流位于 `.github/workflows/release-macos.yml`。在仓库的 `Settings > Secrets and variables > Actions` 配置：

```text
TAURI_SIGNING_PRIVATE_KEY
TAURI_SIGNING_PRIVATE_KEY_PASSWORD
APPLE_CERTIFICATE
APPLE_CERTIFICATE_PASSWORD
APPLE_SIGNING_IDENTITY
APPLE_ID
APPLE_PASSWORD
APPLE_TEAM_ID
TUNING_EXPERT_API_URL
TUNING_EXPERT_LICENSE_PUBLIC_KEY
TUNING_EXPERT_MOBILE_URL
TUNING_EXPERT_SIGNALING_URL
```

- `TAURI_SIGNING_PRIVATE_KEY`：现有正式发布私钥，必须与公钥 ID `19BC6C94B70C8CE1` 配对。通过受信任的原发布 Secret 或离线备份保持此信任根；不要使用旧本地密钥或随意重新生成。
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`：对应正式发布私钥的密码；无密码时留空。
  仅通过 CI Secrets 提供，不打印、不提交、不放入客户端。若原正式私钥已无法取得，必须另行设计并确认手动换装信任根的迁移，不能关掉验证。
- `APPLE_CERTIFICATE`：Developer ID Application `.p12` 的 base64 内容。
- `APPLE_PASSWORD`：用于公证的 App Store Connect app-specific password。
- `TUNING_EXPERT_API_URL` 使用 `https://api.samluo.top`。
- `TUNING_EXPERT_MOBILE_URL` 和 `TUNING_EXPERT_SIGNALING_URL` 使用
  `https://mobile.samluo.top`。
- 这些 `TUNING_EXPERT_*` 值会在编译时写入正式包。

## 发布步骤

1. 同步修改 `src-tauri/tauri.conf.json` 和 `package.json` 的版本号。
2. 本地执行 `node --test scripts/test-updater-signing.mjs` 和本机包冒烟测试。
3. 提交版本改动并创建相同版本 tag：

```sh
git tag v0.2.0
git push origin main v0.2.0
```

4. GitHub Actions 构建 Universal macOS 包、Developer ID 签名、公证。工作流通过 `scripts/verified-tauri-release.mjs` 包装 Tauri CLI，在 tauri-action 查找/上传产物并生成 `latest.json` **之前**验证新归档的签名：同时匹配固定公钥完整 SHA256、公钥 ID、归档内容和受信任注释的 Ed25519 签名；缺失、陈旧、错配或被篡改的产物均阻止上传。通过后才创建 draft release。已有同版本 GitHub release（含 draft）时流程主动停止，避免覆盖旧资产。
5. 下载并验证 draft 中的应用；确认至少包含安装包、Updater 归档、`.sig` 和 `latest.json`。可用 `node scripts/verify-updater-artifact.mjs <归档路径>` 对归档和同名相邻 `.sig` 再次验签，无需私钥。真实 CI 签名和正式发布仍需单独验收。
6. 确认该版本 `latest.json` 的 `notes` 是供用户确认安装前阅读的实际更新说明，通常用 2–3 条简短中文换行描述（不把签名或构建细节当作功能说明）；不得漏掉影响用户的已知行为变化。然后在 GitHub Releases 发布 draft。`/releases/latest/download/latest.json` 随即对现有客户端生效。

不要在测试完成前发布 draft，也不要删除仍被客户端使用的最新 release。回滚应发布更高版本号的新版本，不能只替换旧版本资产。
