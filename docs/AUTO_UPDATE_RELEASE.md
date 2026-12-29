# macOS 自动更新与发布

桌面端启动 3 秒后仅静默检查 GitHub Releases 的版本元数据。发现更高版本时，右下角提示；点击首页“更新”或“查看更新”，或手动检查发现新版，会弹出当前版本、新版本及发布说明。只有用户点击弹窗内的“下载并更新”才下载、验证签名、安装并在完成后重启。选择“稍后”或按 Esc 不会下载。长说明保留全部文字及换行、支持滚动；不执行 HTML、Markdown 链接或脚本。

更新地址固定为：

```text
https://github.com/SusamMinami/SoundMixer/releases/latest/download/latest.json
```

Updater 会使用 `src-tauri/tauri.conf.json` 中的公钥强制验证更新签名。签名不匹配的文件不会安装。

## 本地测试包

仓库已经生成一对本地 Updater 密钥：

```text
.tooling/updater/soundmixer.key
.tooling/updater/soundmixer.key.pub
```

`.tooling/` 已被 Git 忽略。私钥不得提交、发送给客户端或写入应用包；应离线备份，丢失后已有客户端无法信任新密钥签发的更新。

构建当前 Mac 的本地测试包：

```sh
npm install
scripts/build-macos-test.sh
```

脚本会读取本地私钥，使用 ad-hoc 代码签名，并生成：

```text
src-tauri/target/debug/bundle/macos/调音专家.app
src-tauri/target/debug/bundle/macos/调音专家.app.tar.gz
src-tauri/target/debug/bundle/macos/调音专家.app.tar.gz.sig
```

ad-hoc 包只用于本机测试。它不具备 Developer ID 信任链，不能作为面向用户的正式发布包。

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

- `TAURI_SIGNING_PRIVATE_KEY`：`.tooling/updater/soundmixer.key` 的完整内容。
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`：生成密钥时设置的密码；无密码时留空。
- `APPLE_CERTIFICATE`：Developer ID Application `.p12` 的 base64 内容。
- `APPLE_PASSWORD`：用于公证的 App Store Connect app-specific password。
- `TUNING_EXPERT_API_URL` 使用 `https://api.samluo.top`。
- `TUNING_EXPERT_MOBILE_URL` 和 `TUNING_EXPERT_SIGNALING_URL` 使用
  `https://mobile.samluo.top`。
- 这些 `TUNING_EXPERT_*` 值会在编译时写入正式包。

## 发布步骤

1. 同步修改 `src-tauri/tauri.conf.json` 和 `package.json` 的版本号。
2. 本地执行测试和本机包冒烟测试。
3. 提交版本改动并创建相同版本 tag：

```sh
git tag v0.2.0
git push origin main v0.2.0
```

4. GitHub Actions 构建 Universal macOS 包、Developer ID 签名、公证，并创建 draft release。
5. 下载并验证 draft 中的应用；确认至少包含安装包、Updater 归档、`.sig` 和 `latest.json`。
6. 确认该版本 `latest.json` 的 `notes` 是供用户确认安装前阅读的实际更新说明，通常用 2–3 条简短中文换行描述（不把签名或构建细节当作功能说明）；不得漏掉影响用户的已知行为变化。然后在 GitHub Releases 发布 draft。`/releases/latest/download/latest.json` 随即对现有客户端生效。

不要在测试完成前发布 draft，也不要删除仍被客户端使用的最新 release。回滚应发布更高版本号的新版本，不能只替换旧版本资产。
