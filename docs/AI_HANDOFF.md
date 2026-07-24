# AI Handoff：调音专家

> 最后更新：2026-07-24
>
> 当前平台：Windows 闭环已完成；Apple Silicon macOS 构建与测量首测准备中
>
> 状态：环境噪声画像、2/6 声道校正与签名自动更新已接入；真实手机/5.1 声学验收、正式签名发布和 macOS 原生音频仍待完成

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
- 桌面生成 5 秒、20 Hz–20 kHz ESS；立体声播放左右声道，5.1 按 `L/R/C/LFE/SL/SR` 播放六个离散声道。
- 输出设备断开、流错误或超时会终止扫频，不再无限等待。
- 五个空间位置；2.0/2.1 每点左右独立测量，共 10 个后端记录；5.1 每点六声道，共 30 个后端记录。
- 手机 PCM 与桌面命令经有序 WebRTC DataChannel 传输。
- 配对成功后 Mac 显示实时 PCM 波形、RMS、峰值、采样率和信号状态。
- 正式测量前新增 3 秒环境声录制步骤；后端保存噪声摘要并以噪声功率谱抑制后续录音中的稳定背景噪声。
- 新增主听音位录音余量校准：播放 3 秒、峰值约 `-20 dBFS` 的双声道粉红噪声；当前通过阈值为 RMS `-36` 至 `-10 dBFS`、峰值低于 `-1 dBFS`、相对底噪至少 `10 dB`。
- 音量校准页将 `55–65 dBA` 作为安静住宅的起步参考，不作为通过条件；位置提示与测试结果复用同一区域，按钮位于右侧，3D 模型与紧凑波形并排显示。
- 摆位检查改为左右独立 ESS 测量；当前通过阈值为 200 Hz–4 kHz 平均电平差不超过 `3 dB`、归一化频响形状差不超过 `5.5 dB`。
- `SpeakerLayout3D.vue` 使用 Three.js 程序化构建 2.0、2.1、5.1 音响布局；支持拖动视角、方位角/内倾角提示，以及在音量校准、摆位检查和正式扫频时高亮当前发声单元。
- 音响选择页改为左侧紧凑类型列表、右侧空间布局模型；输出设备和附加功能在下方并排显示，减少 900×750 窗口中的纵向滚动。
- 手机连接页的长配对 URL 改为多行换行，桌面卡片和手机网页均限制横向溢出，不再依赖底部滚动条。
- USB 测量麦准备界面已接入 CPAL 输入设备枚举，以及 `.cal`、`.txt`、`.csv` 文件导入；Rust 解析器限制 2 MB/20000 点、校验频率与增益，并支持 REW 风格 `Sens Factor`。
- 麦克风校准增益会按对数频率插值并加入测量响应；USB 实时 PCM 采集尚未接入，因此 USB 模式仍不会开放下一步。
- 2.1 扫频会同时标记低音炮随左右声道分频联动；普通立体声输出仍不能单独控制或测量低音炮。
- 5.1 只有在输出设备报告至少六个声道时开放；已实现 30 次采集、逐声道 PEQ/FIR 和 Equalizer APO 通道映射。设备实际声道顺序和 bass management 仍需实机验证。
- `AcousticResultChart.vue` 提供频率响应和时间衰减双视图；瀑布图由主听音位保存的 0.5 秒脉冲响应计算 16 个时间切片，不使用随机或装饰数据。
- 结果图支持非 LFE 汇总和六个声道独立查看；LFE 使用 40–100 Hz 参考，并限制在 20–160 Hz 校正。
- 停止录音使用确认握手：手机先刷新 AudioWorklet 尾帧，再发送 `measurement-stopped`，防止左右串音。
- 反卷积包含扫频后 0.5 秒尾响。

### 2.2 HTTPS + WebRTC

- `mobile-web/index.html`：
  - 强制安全上下文。
  - `getUserMedia` 关闭回声消除、降噪和自动增益。
  - AudioWorklet 采集 Float32 PCM。
  - 10 秒麦克风启动超时。
  - 真实输入电平和测量点位。
  - `start-monitor` / `stop-monitor` 支持非测量阶段的桌面实时波形调试。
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
- 测试部署 `https://tuning-expert-mobile.soundmixer-lab.workers.dev` 已上线：
  - HTTPS 静态页返回 200。
  - Durable Object 配对 PUT/GET 冒烟测试通过。
- 网络无法访问 `workers.dev` 时可使用 `scripts/local-signaling.mjs`：
  - 手机通过本地 CA 访问局域网 HTTPS 页面。
  - 桌面通过 HTTP 回环地址读写同一份内存配对记录。
  - 本地模式不使用 STUN，offer/answer 与 PCM 均不经过云端。
- 本机双浏览器验证结果：
  - OPTIONS、PUT offer、GET offer、PUT answer 成功。
  - DataChannel 成功打开。
  - 桌面状态正确变为“已连接，请在手机上允许麦克风”。
  - 自动化浏览器的系统 `getUserMedia` 挂起，未完成硬件 PCM 验收。

### 2.3 Rust DSP

生产运行时位于 `crates/dsp-core/`，不依赖 Python：

- ESS 生成、FFT 相关定位和正则化反卷积。
- Hann STFT 环境噪声功率谱估计、Wiener 风格保相位增益、最低增益保护和 50% overlap-add。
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
6. FIR 幅度基于五点相对误差，主位各声道 IR 只承担相位信息，避免把手机麦克风绝对灵敏度当成房间误差。
7. 预测曲线现在来自真实 PEQ/FIR 频响，不是目标差值模拟。
8. 不做环境录音逐样本相减；稳定噪声使用功率谱抑制，避免未知时延和相位造成伪影。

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
- 逐声道使用 `Channel: L/R/C/LFE/SL/SR`，配置末尾恢复 `Channel: all`。
- 每个有效声道的 FIR 均为 32-bit float mono WAV，相对路径位于 `tuning-expert/`。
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
- debug 构建可通过 `TUNING_EXPERT_DEV_AUTH=free|pro` 启用本地实机测试授权；该路径由 `debug_assertions` 隔离，不会进入 release 构建。
- 授权 Worker 已部署到 `https://tuning-expert-auth.soundmixer-lab.workers.dev`。
- D1 位于 APAC，初始迁移、Ed25519/会话 Secret、注册和许可证验签冒烟测试已完成。
- Cloudflare Web Crypto 的 PBKDF2 单次上限为 100,000，代码已按该平台限制修正；正式商用前仍需评估专用身份服务。

### 2.7 macOS 构建基线

- 已在 Apple Silicon、macOS 15.7.7 上完成 Tauri arm64 debug `.app` 构建和启动。
- bundle 与 Mach-O 最低系统版本均已锁定为 macOS 14.2。
- 本地 ad-hoc 深度签名校验通过；Developer ID 签名与公证尚未配置。
- debug 实测 `.app` 已嵌入真实手机 Worker URL；release 基线已嵌入授权 Worker、公钥和手机 Worker，且确认不含 debug 授权。
- release `.app` 已生成保留签名的 ZIP；DMG 因当前 IDE 沙箱禁止访问 `/dev/disk*` 未生成。
- Vue 构建、Python DSP 5 项、Rust DSP 6 项和 macOS Tauri 后端 10 项测试通过。
- 手机扫码本地 HTTPS 页面已可用；真实音响的环境声、音量、摆位、10 次立体声及 30 次 5.1 测量仍需人工执行验收。
- macOS 系统 EQ 状态不再伪装为已安装；测量和结果预览可继续，应用按钮保持禁用。
- Tauri Updater 已启用强制签名校验、启动静默检查、手动检查、下载进度和重启；正式 GitHub Release 仍需 Developer ID、公证及 Actions Secrets。
- 首轮实机范围、构建脚本和通过标准见 `docs/MACOS_FIRST_DEVICE_TEST.md`。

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
src/components/AudioWaveform.vue     PCM 波形与电平诊断
src/components/SpeakerLayout3D.vue   2.0/2.1/5.1 程序化 3D 布局与声道高亮
src/components/AcousticResultChart.vue 频响对比与脉冲响应衰减瀑布图
src/models/speakerLayouts.ts          布局、角度和输出声道元数据
src/views/AmbientNoise.vue           环境声录制与噪声摘要
src/views/LevelCalibration.vue       主听音位录音余量校准
src/views/PlacementGuide.vue         左右声道自动摆位检查
src/views/Measure.vue                布局驱动的 2/6 声道采集编排
src/services/appUpdater.ts           GitHub Releases 自动更新
src-tauri/src/auth.rs                桌面账户与离线许可证
src-tauri/src/audio_output.rs        CPAL 输出
src-tauri/src/microphone.rs          CPAL 输入枚举与麦克风校准文件解析
src-tauri/src/calibration.rs         环境噪声、10/30 次测量和逐声道校正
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
{"type":"start-monitor"}
{"type":"stop-monitor"}
{"type":"measurement-point","point":1,"total":5,"name":"主听音位"}
{"type":"start-measurement","captureId":1}
{"type":"stop-measurement","captureId":1}
{"type":"measurement-stopped","captureId":1}
```

## 5. Tauri 命令

```text
get_server_info
get_output_devices
get_input_devices
import_microphone_calibration(fileName, contents)
play_level_calibration_signal(deviceId)
get_auth_status
login
register
logout
create_payment_order
check_payment_order
create_measurement_session(channelLayout, microphoneCalibration)
submit_ambient_recording(sampleRate, samples)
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
立体声位置 1：左 1，右 2
立体声位置 2：左 3，右 4
...
立体声位置 5：左 9，右 10

5.1 位置 N：key = (N - 1) * 6 + 声道索引 + 1
声道索引：0 L、1 R、2 C、3 LFE、4 SL、5 SR
```

## 6. 已执行验证

```text
Python DSP              5 passed
Rust dsp-core           6 passed
Tauri backend macOS     13 passed
Windows-only APO        2 tests (not run on Mac)
Vue typecheck/build     passed, Vite 8.1.5
Auth Worker check       passed
Signaling Worker check  passed
Auth register/signature passed
Signaling production API passed
Root npm audit          0 vulnerabilities
Auth npm audit          0 vulnerabilities
Signaling npm audit     0 vulnerabilities
Rust format check       passed
Rust Clippy             passed
git diff --check        passed
NSIS build              generated successfully
Local WebRTC signaling  DataChannel connected
Browser 3D/result UI     2.1/5.1 + five-point/response/waterfall passed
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

1. 手机扫码已可用；需要在真实音响上验收环境声画像、实时波形、音量校准、自动摆位检查和完整 10/30 次测量。
2. macOS `MacProcessTapBackend` 仍是接口占位，不能应用系统级校正。
3. 微信/支付宝商户资料尚未配置，授权 Worker 不能生产下单。
4. 微信/支付宝生产支付需补回调验签、退款、对账与风控。
5. 需要在真实音响上应用 APO，验证左右 FIR、自动重载、无削波和 A/B 响度差。
6. Windows 实测机当前活动的 `AB13X USB Audio` 与 `Realtek(R) Audio` endpoint 均未启用 APO；诊断已能识别，仍需启用并重启后验收。

### P1

- Equalizer APO 安装器未捆绑。
- 专业版当前只保存 APO 活跃配置，没有多命名 profile 数据库、历史测量和设备自动绑定。
- 未实现验证测量和 true peak。
- USB 输入设备枚举和校准文件导入已完成；CPAL 实时输入流、USB 波形/采集编排、2.1 独立低音炮和采样率漂移估计未完成。
- 5.1 六声道录音编排、各声道 FIR/PEQ 和 APO 映射已实现，但真实 HDMI/USB 输出的声道顺序、LFE bass management 和 30 次流程尚未验收。
- Updater 客户端和 draft release 工作流已实现；尚未配置 GitHub Actions 的 Developer ID、公证、授权服务和 Updater 私钥 Secrets。
- WebRTC 只有 STUN，没有 TURN；设计目标仍是同一局域网。
- Workers 当前使用 `soundmixer-lab.workers.dev` 测试域名，正式品牌域名尚未绑定。
- 授权服务缺少邮箱验证、密码重置、验证码和登录速率限制。

### P2

- Flutter 目录只有 Dart 源码，没有 Android/iOS 平台工程，本机也没有 Flutter SDK。
- 手机直连蓝牙音响已在 UI 禁止进入桌面测量，需要手机端播放和时钟同步后再开放。
- Three.js 布局和结果图已在浏览器完成渲染、切换与控制台检查，仍需在真实 Tauri 900×750、125%/150% 缩放及低端 GPU 上验收。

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

1. 用真实手机完成环境声、音量校准和左右摆位检查，记录阈值是否适合不同手机。
2. 在 Mac 音响完成一轮五点左右测量，先验证低延迟 PEQ，再验证 FIR。
3. 以真实 5.1 输出设备确认 CPAL 声道顺序、LFE bass management 和 30 次测量，再把六声道流程标记为实测稳定。
4. 配置 GitHub Actions 的 Updater、Developer ID、公证和生产服务 Secrets，发布首个带 `latest.json` 的 draft 并做升级测试。
5. 实现 Mac Process Tap 原生桥和实时 Rust DSP，再做校正前后验证测量。
6. 配置微信/支付宝沙箱与生产商户资料，补齐支付回调和风控。
7. 为 Workers 绑定正式品牌域名。
8. 在临时 APO 配置验证通过后，再允许应用到 Windows 用户真实 endpoint。
9. 增加 profile store、稳定设备绑定并补齐 Flutter 平台工程。

## 10. 不要回退的决策

- 不恢复局域网 HTTP + WebSocket 麦克风方案。
- 不恢复 JSON PCM 或 `ScriptProcessorNode`。
- 不恢复随机曲线、定时器模拟成功和虚构提升百分比。
- 不把 Python 放回桌面生产运行时。
- 不在混合模式重复应用全量 PEQ 与全量 FIR。
- 不用更响的旁路做 A/B。
- 不宣传“Dirac Live 级”。
