# 内置局域网配对

桌面应用启动时会直接提供手机页面和配对 API，不再需要 Node 服务、构建时固定 IP 或 Cloudflare。offer/answer 留在本机内存中，手机 PCM 通过 WebRTC DataChannel 点对点传输。

## 网络结构

```text
桌面 WebView
  -> http://127.0.0.1:<HTTP_PORT>   offer/answer API

手机浏览器
  -> https://<自动检测的局域网 IP>:<HTTPS_PORT>
  -> 同源 /api/pair/:code
  -> WebRTC DataChannel             直接连接桌面应用
```

默认尝试 `8765` 和 `8443`。端口被占用时自动选择空闲端口，二维码和 CA 地址会使用实际端口。应用启动时自动选择 Wi-Fi、以太网、USB 网络或私有桥接接口，忽略常见 VPN 接口。

## 首次连接

连接页提供两个二维码：

1. “首次使用：安装证书”下载当前电脑持久化的 `SoundMixer Local CA`。
2. 安装并信任 CA 后，切回配对二维码打开 HTTPS 手机控制台。

CA 私钥和按当前 IP 签发的服务器证书保存在应用数据目录：

```text
macOS:
~/Library/Application Support/com.tuningexpert.desktop/local-pairing/

Windows:
%APPDATA%\com.tuningexpert.desktop\local-pairing\
```

macOS 私钥权限为 `0600`；Windows 文件继承当前用户的 AppData ACL。局域网 IP 改变时应用会使用同一 CA 签发新服务器证书，无需重新构建应用。

### iPhone / iPad

1. 扫描 CA 二维码并允许下载描述文件。
2. 在“设置 > 通用 > VPN 与设备管理”安装证书。
3. 在“设置 > 通用 > 关于本机 > 证书信任设置”开启完全信任。
4. 返回应用，切回配对二维码并用 Safari 打开。

### Android

1. 扫描 CA 二维码并下载证书。
2. 在“安全 > 加密与凭据 > 安装证书 > CA 证书”中安装。
3. 返回应用，切回配对二维码并用 Chrome 打开。

## 构建

普通测试包已经包含服务和手机页：

```sh
# macOS
scripts/build-macos-test.sh

# Windows
scripts\tauri-local.ps1 --bundles nsis --no-sign
```

不再存在 `npm run local:signaling` 或 `build:macos:local-test`。IP 改变不需要重新打包。

## 验证

应用运行后先读取回环健康检查：

```sh
curl http://127.0.0.1:8765/health
```

若默认端口被占用，以连接页显示的地址为准。macOS CA 验证示例：

```sh
curl \
  --cacert "$HOME/Library/Application Support/com.tuningexpert.desktop/local-pairing/soundmixer-local-ca.crt" \
  https://<LAN_IP>:<HTTPS_PORT>/health
```

Windows 回环验证：

```powershell
curl.exe http://127.0.0.1:8765/health
```

两端均应返回 `"ok":true`。LAN 上的普通 HTTP `/api/pair/` 会返回 `403`；只有桌面回环 HTTP 和手机 HTTPS 可以访问配对记录。

## 常见问题

- 未显示二维码：确认电脑已连接带私有 IPv4 的 Wi-Fi、以太网或 USB 网络，然后重启应用。
- 手机打不开地址：确认手机与电脑在同一网络，并允许系统防火墙接收入站连接。Windows 首次启动若出现防火墙提示，只允许“专用网络”，不要开放“公用网络”。
- Windows 没有出现防火墙提示：在“Windows 安全中心 > 防火墙和网络保护 > 允许应用通过防火墙”中允许“调音专家”访问专用网络，然后重启应用。
- 页面能打开但无法使用麦克风：确认 CA 已完全信任，且浏览器地址为 HTTPS。
- IP 变化：重启应用即可重新检测并签发证书。
- 端口冲突：应用会自动回退到动态端口，不需要修改构建参数。
