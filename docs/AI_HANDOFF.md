# AI Handoff：调音专家

> 最后更新：2026-07-23
>
> 当前平台：Windows 开发与构建
>
> 状态：Windows 工程闭环已实现并通过自动测试；生产 HTTPS、真实手机声学验收和 macOS 原生音频仍待完成

## 0. 商业模式与授权

- 桌面端必须登录。
- 免费版：摆位引导、测量、结果预览；不保存或应用配置。
- 桌面专业版：一次性购买，解锁混合相位 FIR、系统 EQ、A/B，以及当前系统校正的保存与应用。
- 不采用订阅或大版本升级费。
- 支付只支持微信支付和支付宝。
- 手机网页与伴侣 App 免费、不要求登录。
- Ed25519 签名许可证支持离线使用；桌面包只持有公钥。
- Cloudflare D1 授权服务位于 `cloudflare/auth/`。

实现细节和商户接入见 `docs/COMMERCIAL_AUTH.md`。

## 1. 产品边界

目标是同一应用完成测量、计算、试听和系统 EQ：

- Windows 本地桌面端：Tauri 2 + Rust DSP + Equalizer APO。
- macOS 本地桌面端：最低 14.2，目标为 Core Audio Process Tap + Rust DSP。
- 手机测量端：HTTPS 网页优先，Flutter App 为受限或硬件连接场景补充。
- 调音策略：硬件摆位优先，DSP 处理剩余误差。
- 不宣传“Dirac Live 级”。混合相位 FIR 只按已有数值基准描述。

## 2. 当前已实现

### 2.1 桌面与测量

- Vue 生产构建已修复，状态迁移到 `src/stores/tuning.ts`。
- Tauri 2 托盘 API、命令和受限 CSP 已接通。
- CPAL 枚举 Windows 输出设备，UI 选择结果会传入每次扫频。
- Windows 输出设备使用 MMDevice endpoint GUID 稳定标识，并显示采样率、声道数和 APO 状态。
- 桌面生成 5 秒、20 Hz–20 kHz ESS，并分别播放左右声道。
- 输出设备断开、流错误或超时会终止扫频，不再无限等待。
- 五个空间位置，每点左右独立测量，共 10 个后端记录。
- 手机 PCM 与桌面命令经有序 WebRTC DataChannel 传输。
- 停止录音使用确认握手：手机先刷新 AudioWorklet 尾帧，再发送 `measurement-stopped`，防止左右串音。
- 反卷积包含扫频后 0.5 秒尾响。

### 2.2 HTTPS + WebRTC

- `mobile-web/index.html`：
  - 强制安全上下文。
  - `getUserMedia` 关闭回声消除、降噪和自动增益。
  - AudioWorklet 采集 Float32 PCM。
  - 10 秒麦克风启动超时。
  - 真实输入电平和测量点位。
- `src/services/webrtc.ts`：
  - 24 字节 base64url 一次性配对码。
  - 非 trickle offer/answer。
  - ICE 最多等待 5 秒；局域网 host candidate 不被公网 STUN 阻塞。
  - DataChannel 和麦克风就绪分开判断。
- `cloudflare/signaling/`：
  - 静态 HTTPS 页面。
  - Durable Object 保存 offer/answer 十分钟。
  - CORS、CSP、无缓存和自动过期。
  - 音频不经过 Worker。
- 本机双浏览器验证结果：
  - OPTIONS、PUT offer、GET offer、PUT answer 成功。
  - DataChannel 成功打开。
  - 桌面状态正确变为“已连接，请在手机上允许麦克风”。
  - 自动化浏览器的系统 `getUserMedia` 挂起，未完成硬件 PCM 验收。

### 2.3 Rust DSP

生产运行时位于 `crates/dsp-core/`，不依赖 Python：

- ESS 生成、FFT 相关定位和正则化反卷积。
- 384 个对数频率点、五点线性幅值平均。
- Harman、B&K、Flat 目标曲线。
- PEQ 设计及完整级联峰值预衰减。
- 混合相位 FIR：
  - 直接构造幅度和群延迟校正复频谱。
  - 施罗德频率 300–600 Hz 使用 smoothstep 过渡。
  - 深零点按频率相关可靠度抑制提升。
  - 64–150 ms FIR，默认 15 ms 预延迟。
  - 单频提升不超过 `+6 dB`。
- 总预衰减限制为 `-3` 至 `-6 dB`。

关键修复：

1. 原代码群延迟单位缺少采样率换算。
2. 原反卷积截取方式导致直通系统约 34 dB 误差。
3. 原 300 Hz 硬切换产生约 3.8 dB/bin 不连续，有限长 FIR 群延迟恶化。
4. 改为 300–600 Hz 连续权重后，合成测试群延迟标准差约从 `0.169 ms` 降到 `0.085 ms`。
5. 混合模式不再叠加“全量 PEQ + 全量 FIR”，避免重复校正。
6. FIR 幅度基于五点相对误差，主位左右 IR 只承担相位信息，避免把手机麦克风绝对灵敏度当成房间误差。
7. 预测曲线现在来自真实 PEQ/FIR 频响，不是目标差值模拟。

Python `dsp/` 保留为算法参考和交叉验证，不打包进桌面应用。

### 2.4 Windows Equalizer APO

`src-tauri/src/system_eq.rs` 已实现：

- 检测 `C:\Program Files\EqualizerAPO\config`。
- 优先从注册表读取自定义 `ConfigPath`。
- 检查所选活动 endpoint 是否已启用 APO；未启用时后端拒绝应用。
- 配置使用 `Device: {endpoint-guid}`，只作用于测量时选择的输出设备。
- 写入独立 `tuning-expert.txt`，根 `config.txt` 只追加：

```text
Include: tuning-expert.txt
```

- 首次修改根配置前保存 `config.tuning-expert.backup.txt`。
- 左右声道使用 `Channel: L` / `Channel: R`。
- FIR 为 32-bit float mono WAV，相对路径位于 `tuning-expert/`。
- PEQ 使用 APO `PK` 指令。
- A/B 旁路保留相同 Preamp，减少“更响更好”的偏差。
- A/B 旁路同时保留 endpoint 范围，避免影响其他 APO 设备。
- 区分 `configured` 和 `enabled`，旁路后可直接切回 B。
- UI 可直接打开 Equalizer APO Device Selector。

本机已检测到 Equalizer APO，原配置为 `Include: peace.txt`。自动测试只使用临时目录，没有覆盖真实 APO 配置。

### 2.5 Windows 产物

已生成：

```text
src-tauri/target/release/tuning-expert.exe
src-tauri/target/release/bundle/nsis/调音专家_0.1.0_x64-setup.exe
```

当前源码开发构建 SHA-256：

```text
tuning-expert.exe
63DD20247AB8AB4710A80AB00FAF424821DB7FAF885E3E2E9AB2E7AC3F685F47

调音专家_0.1.0_x64-setup.exe
8E7C5AE36ED98D5E18CC88A9935AD0EF043D5F93DF703BCE5651A2D4E823D13F
```

该构建未写入生产授权服务地址和许可证公钥，只用于验证当前源码可完成 release/NSIS 打包。生产发布前必须配置授权环境变量后重新构建并重算哈希。

### 2.6 账户与授权

- 新增登录、注册、退出、账户状态命令。
- 路由守卫要求桌面端登录后才能进入校准流程。
- 免费账户可调用测量和低延迟 PEQ 预览。
- 免费账户只收到频响和预测曲线，不返回或缓存可保存的 PEQ/FIR 系数。
- 混合相位生成、APO 应用、A/B 和托盘开关由 Rust 后端强制要求专业许可证。
- 专业版可把当前校正保存并应用为 APO 活跃配置；多命名 profile store 尚未实现。
- 本地许可证使用 Ed25519 验签，篡改或离线过期会被拒绝。
- 新增微信/支付宝购买页，二维码和金额来自授权服务。
- 授权 Worker 使用 D1 保存用户、会话和订单。
- 微信使用 API v3 Native Pay；支付宝使用当面付预下单和订单查询。

## 3. 当前架构

```text
Phone HTTPS page / Flutter
  -> Cloudflare Worker + Durable Object (offer/answer only)
  -> WebRTC DataChannel (control + Float32 PCM)
  -> Vue measurement workflow
  -> Tauri commands
  -> CalibrationSession
  -> dsp-core
  -> Equalizer APO / future macOS Process Tap
```

主要文件：

```text
src/services/backend.ts              Tauri 命令类型
src/services/webrtc.ts               桌面 WebRTC Peer
src/views/Measure.vue                左右声道采集编排
src-tauri/src/auth.rs                桌面账户与离线许可证
src-tauri/src/audio_output.rs        CPAL 输出
src-tauri/src/calibration.rs         10 次测量和校正生成
src-tauri/src/system_eq.rs           平台 EQ 接口与 APO
crates/dsp-core/src/measurement.rs   ESS 与反卷积
crates/dsp-core/src/peq.rs           PEQ
crates/dsp-core/src/fir.rs           混合相位 FIR
mobile-web/index.html                手机网页
cloudflare/signaling/src/index.ts    信令 Worker
cloudflare/auth/src/index.ts         授权与微信/支付宝订单
```

## 4. PCM 与控制协议

DataChannel 名称：`measurement`，ordered/reliable。

二进制 PCM 帧：

```text
uint32 LE magic       0x544d5043
uint32 LE sequence
uint32 LE sampleRate
uint32 LE sampleCount
Float32 LE[sampleCount]
```

控制消息：

```json
{"type":"microphone-ready","sampleRate":48000}
{"type":"measurement-point","point":1,"total":5,"name":"主听音位"}
{"type":"start-measurement","captureId":1}
{"type":"stop-measurement","captureId":1}
{"type":"measurement-stopped","captureId":1}
```

## 5. Tauri 命令

```text
get_server_info
get_output_devices
get_auth_status
login
register
logout
create_payment_order
check_payment_order
create_measurement_session
play_measurement_sweep(channel, deviceId)
submit_measurement_recording(point, sampleRate, samples)
generate_correction(request)
get_eq_status(outputDeviceId)
apply_correction(profileName, outputDeviceId)
set_correction_enabled(enabled)
open_apo_device_selector
```

测量 key：

```text
位置 1：左 1，右 2
位置 2：左 3，右 4
...
位置 5：左 9，右 10
```

## 6. 已执行验证

```text
Python DSP              5 passed
Rust dsp-core           5 passed
Tauri backend           9 passed
Vue typecheck/build     passed, Vite 8.1.5
Auth Worker check       passed
Signaling Worker check  passed
Root npm audit          0 vulnerabilities
Auth npm audit          0 vulnerabilities
Signaling npm audit     0 vulnerabilities
Rust format check       passed
Rust Clippy             passed
git diff --check        passed
NSIS build              generated successfully
Local WebRTC signaling  DataChannel connected
```

关键命令：

```powershell
$env:PYTHONPATH = (Resolve-Path 'node_modules\.python-test-deps').Path
$env:PYTHONDONTWRITEBYTECODE = '1'
python -B -m pytest dsp\test_dsp_baseline.py -q -p no:cacheprovider

scripts\cargo-local.ps1 test --manifest-path crates\dsp-core\Cargo.toml
scripts\cargo-local.ps1 test --manifest-path src-tauri\Cargo.toml
npm run build

cd cloudflare\signaling
$env:XDG_CONFIG_HOME = Join-Path (Resolve-Path 'node_modules').Path '.wrangler-config'
npm run check

cd ..\auth
$env:XDG_CONFIG_HOME = Join-Path (Resolve-Path 'node_modules').Path '.wrangler-config'
npm run check

cd ..\..
scripts\tauri-local.ps1 --bundles nsis
```

Windows SDK NuGet 内容位于忽略目录 `.tooling/windows-sdk`。不要再放回 `node_modules`，否则 `npm install` 会清理它。

`bits-unit-test-gen` 要求的 `utree flush` 已尝试，但当前 Windows 环境没有 `C:\Users\Admin\.local\bin\utree`，无法执行；不影响仓库测试。

## 7. 尚未完成与风险

### P0

1. Cloudflare 尚未生产部署。本机 `wrangler whoami` 显示未登录。
2. 默认 `https://mobile.tuning-expert.app` 只是目标域名，当前不能视为可用服务。
3. 授权 Worker 的 D1、生产域名、许可证密钥及微信/支付宝商户资料尚未配置。
4. 微信/支付宝生产支付需补回调验签、退款、对账与风控。
5. 需要一台真实手机完成 10 次测量，检查 PCM、采样率、声道、尾响和重测。
6. 需要在真实音响上应用 APO，验证左右 FIR、自动重载、无削波和 A/B 响度差。
7. macOS `MacProcessTapBackend` 仍是接口占位，不能应用校正。
8. 本机当前活动的 `AB13X USB Audio` 与 `Realtek(R) Audio` endpoint 均未启用 APO，已能被新诊断正确识别，仍需启用并重启后验收。

### P1

- Equalizer APO 安装器未捆绑。
- 专业版当前只保存 APO 活跃配置，没有多命名 profile 数据库、历史测量和设备自动绑定。
- 未实现验证测量和 true peak。
- USB 麦克风、`.cal`、2.1 独立低音炮和采样率漂移估计未完成。
- WebRTC 只有 STUN，没有 TURN；设计目标仍是同一局域网。

### P2

- Flutter 目录只有 Dart 源码，没有 Android/iOS 平台工程，本机也没有 Flutter SDK。
- 手机直连蓝牙音响已在 UI 禁止进入桌面测量，需要手机端播放和时钟同步后再开放。
- UI 已改为干净浅色，但仍需在真实 Tauri 900×750、125%/150% 缩放下手工验收。

## 8. macOS 接口与实施要求

公共抽象已经存在：

```rust
#[async_trait]
pub trait SystemEqBackend: Send + Sync {
    async fn status(&self) -> EqBackendStatus;
    async fn apply(&self, profile: &EqProfile) -> Result<(), String>;
    async fn set_enabled(&self, enabled: bool) -> Result<(), String>;
}
```

`EqProfile`、Rust FIR、PEQ 和测量代码可复用。下一步必须在 Mac 上实现：

1. Core Audio 输出设备 UID 和设备变化监听。
2. `AudioHardwareCreateProcessTap`，排除本应用输出。
3. Aggregate Device，把 Tap 输入交给处理链。
4. 静音原系统流，避免原声与处理声叠加。
5. AUHAL 输出到当前设备。
6. 实时线程无锁环形缓冲和 Rust 分区卷积。
7. 旁路、崩溃、设备断开和采样率变化时恢复原始系统音频。
8. 系统音频录制权限 UI。

不要在 Windows 上提交未经 Mac 编译的 Objective-C++ 桥并声称完成。详细方案见 `docs/MACOS_PRODUCT_TECH_DESIGN.md`。

## 9. 下一步建议顺序

1. 登录 Cloudflare，部署 Worker，绑定真实 HTTPS 域名。
2. 用真实手机和 Windows 音响完成一轮五点左右测量。
3. 先验证低延迟 PEQ，再验证 FIR；记录校正前后测量而不是只看预测。
4. 在临时 APO 配置验证通过后，再允许应用到用户真实 endpoint。
5. 增加 profile store 和稳定设备绑定。
6. 转到 Mac 实现 Process Tap 原生桥和实时 Rust DSP。
7. 补齐 Flutter 平台工程。

## 10. 不要回退的决策

- 不恢复局域网 HTTP + WebSocket 麦克风方案。
- 不恢复 JSON PCM 或 `ScriptProcessorNode`。
- 不恢复随机曲线、定时器模拟成功和虚构提升百分比。
- 不把 Python 放回桌面生产运行时。
- 不在混合模式重复应用全量 PEQ 与全量 FIR。
- 不用更响的旁路做 A/B。
- 不宣传“Dirac Live 级”。
