# 本地局域网配对

当手机无法访问 `workers.dev` 时，可以让 Mac 直接提供手机页面和配对 API。该模式不经过 Cloudflare，手机 PCM 仍通过 WebRTC 点对点传输。

## 网络结构

```text
桌面应用
  -> http://127.0.0.1:8765        本机 offer/answer API

手机浏览器
  -> https://192.168.1.10:8443    HTTPS 页面和 offer/answer API
  -> WebRTC DataChannel           直接连接桌面应用
```

手机浏览器的麦克风要求安全上下文，因此不能直接使用普通的 `http://192.168.x.x` 页面。本地服务会生成独立 CA 和服务器证书，文件保存在被 Git 忽略的 `.tooling/local-https/`。

## 1. 启动本地服务

Mac 和手机连接同一个局域网后运行：

```sh
npm run local:signaling -- --host 192.168.1.10
```

当前默认端口：

- `8765`：本机 API、CA 下载和 HTTP 到 HTTPS 跳转。
- `8443`：手机 HTTPS 页面。

如果 Mac 的局域网 IP 改变，请替换命令中的 IP。使用 USB 网络时也可以直接传入 USB 网络接口的 IPv4 地址。

## 2. 让手机信任本地 CA

先在手机浏览器打开：

```text
http://192.168.1.10:8765/ca.crt
```

### iPhone / iPad

1. 允许下载描述文件。
2. 打开“设置”，进入“已下载描述文件”或“通用 > VPN 与设备管理”。
3. 安装 `SoundMixer Local Test CA`。
4. 进入“通用 > 关于本机 > 证书信任设置”。
5. 为 `SoundMixer Local Test CA` 开启完全信任。
6. 用 Safari 打开 `https://192.168.1.10:8443`，确认不再出现证书警告。

### Android

1. 下载 `ca.crt`。
2. 在“安全 > 加密与凭据 > 安装证书 > CA 证书”中安装。
3. 用 Chrome 打开 `https://192.168.1.10:8443`，确认连接受信任。

不同厂商的菜单名称可能略有区别。安装 CA 只用于开发测试，完成测试后可以从手机中删除。

## 3. 构建本地测试包

```sh
npm run build:macos:local-test -- 192.168.1.10
```

产物：

```text
src-tauri/target/debug/bundle/macos/调音专家.app
```

该 debug 包使用本地专业版测试授权，并固定：

```text
手机页面：https://192.168.1.10:8443
桌面 API：http://127.0.0.1:8765
```

IP 改变后需要重新运行本地服务并重新构建测试包。CA 不变，无需重复安装；服务会为新 IP 生成由同一 CA 签发的新服务器证书。

## 4. 验证

```sh
curl http://127.0.0.1:8765/health
curl --cacert .tooling/local-https/soundmixer-local-ca.crt https://192.168.1.10:8443/health
```

两条命令都应返回 `"ok":true`。然后启动应用、重新生成二维码，并在手机上扫码。

## 5. 常见问题

- 手机打不开 `192.168.1.10`：确认同一局域网、关闭蜂窝网络临时重试，并允许 macOS 防火墙接收入站连接。
- 页面能打开但不能使用麦克风：CA 尚未完全信任，或仍在访问 HTTP 页面。
- Mac IP 改变：用新 IP 重启服务并重建测试包。
- 端口冲突：可为服务器传入 `--http-port` / `--https-port`，同时修改构建时的两个 URL。
- 测试结束：按 `Ctrl+C` 停止本地服务，并按需删除手机上的测试 CA。
