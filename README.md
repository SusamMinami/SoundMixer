# 调音专家

Tauri 2 + Vue 3 桌面端音响校准工具。Windows 端已接通真实扫频、手机 WebRTC PCM、Rust DSP、Equalizer APO 配置和等响度 A/B；macOS 目标为 14.2+ Core Audio Process Tap，目前保留平台接口，原生桥仍待在 Mac 上实现和验证。

项目不使用“Dirac Live 级”宣传。混合相位 FIR 通过合成系统基准验证，但真实房间、手机型号和听感仍需继续积累验证数据。

## 版本与授权

- 桌面端要求登录。
- 免费版支持摆位引导、完整测量与结果预览，不保存或应用配置。
- 桌面专业版一次性购买，解锁混合相位 FIR、系统 EQ、A/B，以及当前系统校正的保存与应用。
- 手机网页与伴侣 App 免费，通过配对会话使用，不要求登录。
- 支付方式仅为微信支付与支付宝。
- 签名许可证支持离线使用，默认离线有效期由授权服务配置。

首版“配置保存”是把当前校正持久化为 Equalizer APO 活跃配置。多命名配置、历史测量和设备自动切换仍属于后续版本。

授权与支付部署见 [商业授权说明](docs/COMMERCIAL_AUTH.md)。

## 当前能力

- Windows 使用 MMDevice endpoint GUID 绑定 CPAL 输出设备，macOS 使用 CPAL 设备标识；均支持 2.0/2.1 和离散 5.1 输出的 5 秒 ESS 扫频。
- Mac 端显示手机 PCM 实时波形、RMS、峰值、采样率和信号状态。
- 正式测量前录制 3 秒环境声，建立稳定噪声功率谱，并以保相位、带最低增益保护的 STFT 抑制降低背景噪声影响。
- 主听音位先用 3 秒安全粉红噪声校准手机录音余量；安静住宅可从正常交谈或日常电视音量开始。
- 摆位页分别测量左右声道，自动比较 200 Hz–4 kHz 电平差与频响形状差。
- 提供可拖动检查的 2.0、2.1、5.1 程序化 3D 布局模型；音量校准和扫频时高亮当前发声单元，并显示推荐方位角与内倾角。
- 2.0/2.1 执行五个位置、左右声道共 10 次测量；5.1 按 `L/R/C/LFE/SL/SR` 执行五点共 30 次测量。
- HTTPS 手机网页 + WebRTC DataChannel 点对点 PCM。
- 已部署 Cloudflare Worker + Durable Object 一次性信令，云端不转发音频。
- Rust ESS 相关定位、反卷积、0.5 秒尾响、空间平均和目标曲线。
- 两种互斥校正模式：
  - 混合相位 FIR：幅度使用五点相对误差，相位使用主听音位左右 IR。
  - 低延迟 PEQ：只应用 Biquad，不与全量 FIR 重复叠加。
- 300 Hz 以下较强校正，300–600 Hz 平滑过渡，高频限制校正。
- 5.1 为每个离散声道生成独立 PEQ/FIR；LFE 使用 40–100 Hz 参考和 20–160 Hz 校正范围。
- 单频提升上限 `+6 dB`，总预衰减限制在 `-3` 至 `-6 dB`。
- 结果页提供 REW 风格频率响应对比、校正误差指标，以及由主听音位真实脉冲响应计算的 16 层时间衰减瀑布图。
- Equalizer APO endpoint 启用检测、设备限定配置、逐声道 FIR WAV/PEQ、配置备份及等响度 A/B。
- 启动后自动检查 GitHub Releases 签名更新，支持下载进度、安装和应用重启。
- Windows NSIS 安装包构建。

## 项目结构

```text
src/                         Vue 3 桌面界面
src/components/              实时波形、3D 音响布局和声学结果图
src/models/                  2.0、2.1、5.1 布局与声道元数据
src/services/                Tauri 命令与 WebRTC 桌面 Peer
src/stores/                  校准会话共享状态
src-tauri/src/               Tauri 命令、CPAL、校准会话、系统 EQ
crates/dsp-core/             跨平台 Rust DSP
dsp/                         Python 算法参考与数值基准
mobile-web/                  HTTPS 手机测量网页
cloudflare/signaling/        Worker + Durable Object 信令
cloudflare/auth/             账户、离线许可证、微信/支付宝支付
mobile-app/                  Flutter App 源码骨架
docs/AI_HANDOFF.md           当前工程状态和后续任务
docs/AUTO_UPDATE_RELEASE.md  macOS 签名、Updater 和 GitHub Release 流程
docs/MACOS_PRODUCT_TECH_DESIGN.md
docs/WINDOWS_DESKTOP_ROADMAP.md
scripts/cargo-local.ps1      当前 Windows 机器的隔离 Rust 构建
scripts/tauri-local.ps1      当前 Windows 机器的安装包构建
scripts/local-signaling.mjs  不经过云端的局域网 HTTPS 配对服务
```

## 环境

- Node.js `>= 20.19`，推荐 22.12+。
- Rust stable。
- Windows 构建需要 MSVC C++ Build Tools 和 Windows SDK。
- macOS 构建需要 macOS 14.2+、Apple Command Line Tools；原生音频桥开发和发布签名需要完整 Xcode。
- Python 3.10+ 仅用于算法基准，桌面运行时不依赖 Python。
- Windows 系统级应用需要 Equalizer APO，并为目标输出设备启用 APO。

## 安装与验证

```powershell
npm install
npm run build

python -m pip install -r requirements-dev.txt
python -m pytest dsp\test_dsp_baseline.py -q

cargo test --manifest-path crates\dsp-core\Cargo.toml
cargo test --manifest-path src-tauri\Cargo.toml
```

当前 Windows 开发机使用项目内隔离工具链：

```powershell
scripts\cargo-local.ps1 test --manifest-path crates\dsp-core\Cargo.toml
scripts\cargo-local.ps1 test --manifest-path src-tauri\Cargo.toml
scripts\tauri-local.ps1 --bundles nsis
```

已重新生成当前源码对应的开发构建：

```text
src-tauri/target/release/tuning-expert.exe
src-tauri/target/release/bundle/nsis/调音专家_0.1.0_x64-setup.exe
```

该开发构建未写入生产授权服务地址和许可证公钥，只用于构建验证。发布包必须按商业授权说明设置编译环境变量后重新构建。

macOS 首轮测量链路测试使用：

```sh
TUNING_EXPERT_MOBILE_URL='https://tuning-expert-mobile.soundmixer-lab.workers.dev' \
  scripts/build-macos-test.sh
```

该脚本只生成带本地测试授权的 arm64 debug 包，不用于分发。测试范围和通过标准见 [macOS 首轮实机测试](docs/MACOS_FIRST_DEVICE_TEST.md)。

当前本机产物：

```text
src-tauri/target/debug/bundle/macos/调音专家.app
src-tauri/target/release/bundle/macos/调音专家.app
src-tauri/target/release/bundle/macos/调音专家_0.1.0_aarch64-test.zip
```

release 基线已写入 Cloudflare 授权地址、许可证公钥和手机页面地址，但仍为 ad-hoc 签名，未做 Developer ID 签名与公证。

直接运行最新本地测试包：

```sh
open "src-tauri/target/debug/bundle/macos/调音专家.app"
```

应用启动 3 秒后会静默检查 GitHub Releases，账户页也可手动检查。当前仓库尚未发布带 `latest.json` 的新版本，因此本地包会保持当前版本；正式签名、GitHub Secrets 和发版步骤见 [自动更新与发布](docs/AUTO_UPDATE_RELEASE.md)。

## 部署手机 HTTPS 页面

手机浏览器必须使用 HTTPS；局域网 `http://192.168.x.x` 不能可靠获取麦克风权限。

```powershell
cd cloudflare\signaling
npm install
npx wrangler login
npm run check
npm run deploy
```

当前测试部署：

```text
https://tuning-expert-mobile.soundmixer-lab.workers.dev
```

正式发布前可把 Worker 绑定到 `mobile.tuning-expert.app`。覆盖默认地址时，在构建或启动桌面端前设置：

```powershell
$env:TUNING_EXPERT_MOBILE_URL = 'https://tuning-expert-mobile.soundmixer-lab.workers.dev'
```

桌面二维码只携带 24 字节随机配对码。Worker 保存 offer/answer 十分钟；PCM 通过 WebRTC DataChannel 在手机和桌面之间传输。

如果当前网络无法访问 `workers.dev`，可改用完全本地的 HTTPS 配对：

```sh
npm run local:signaling -- --host 192.168.1.10
npm run build:macos:local-test -- 192.168.1.10
```

手机需要安装并信任本地测试 CA。完整步骤见 [本地局域网配对](docs/LOCAL_PAIRING.md)。

## 使用流程

1. 选择电脑实际连接的音响类型和输出设备，在 3D 模型中检查推荐布局与角度。
2. 扫描 HTTPS 二维码并在手机上允许麦克风。
3. 在 Mac 实时波形中确认手机 PCM、采样率和输入电平持续更新。
4. 保持音响静音，在主听音位录制 3 秒环境声；突发说话或移动噪声出现时重新录制。
5. 用粉红噪声校准录音余量。
6. 观察 3D 模型高亮的当前音箱，自动测量左右声道对称性，根据电平差和频响差调整摆位。
7. 在主位、前、后、左、右五个位置测量；立体声每点 2 次，5.1 每点 6 次。
8. 选择目标曲线和 FIR/PEQ 模式，在汇总及逐声道图中检查预测曲线、房间尾响与安全预衰减。
9. 应用到 Equalizer APO，并用保留相同 Preamp 的 A/B 旁路试听。

## 尚未完成

- Cloudflare Workers 已部署到 `soundmixer-lab.workers.dev`；正式品牌域名仍待绑定。
- 微信支付和支付宝尚未配置真实商户资料，授权 Worker 不能生产下单。
- 真实手机到 Windows 的完整 10 次测量验收；本地双浏览器已验证信令和 DataChannel。
- Equalizer APO 自动安装和安装器集成。
- 配置数据库、稳定设备 UID 绑定、历史测量及自动切换。
- 5.1 六声道编排、逐声道校正和 APO 映射已实现，但仍需真实 HDMI/多声道 USB 设备验证声道顺序、bass management 和 30 次测量。
- GitHub 自动更新客户端和发布工作流已接入；正式可升级 release 仍需配置 Developer ID、公证及 Actions Secrets 后发布 `latest.json`。
- USB 输入设备枚举和 `.cal/.txt/.csv` 校准文件导入已接入；实时 CPAL 输入采集、波形与测量编排尚未完成。
- 手机直连蓝牙音响的手机端扫频与时钟同步。
- Flutter Android/iOS 平台目录和实机构建。
- macOS Process Tap、Aggregate Device、AUHAL 输出和异常恢复。

详细状态见 [AI Handoff](docs/AI_HANDOFF.md)。
