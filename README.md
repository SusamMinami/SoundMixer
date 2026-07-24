# 调音专家

Tauri 2 + Vue 3 桌面端音响校准工具。Windows 端已接通真实扫频、手机 WebRTC PCM、Rust DSP、Equalizer APO 配置和等响度 A/B；macOS 目标为 14.2+ Core Audio Process Tap，目前保留平台接口，原生桥仍待在 Mac 上实现和验证。

项目不使用“Dirac Live 级”宣传。混合相位 FIR 通过合成系统基准验证，但真实房间、手机型号和听感仍需继续积累验证数据。

## 版本与授权

- 桌面端要求登录。
- 免费版支持摆位引导、完整测量与结果预览，不保存或应用配置。
- 桌面专业版一次性购买，解锁混合相位 FIR、系统 EQ、A/B，以及命名方案的保存与应用。
- 手机网页与伴侣 App 免费，通过配对会话使用，不要求登录。
- 支付方式仅为微信支付与支付宝。
- 签名许可证支持离线使用，默认离线有效期由授权服务配置。

专业版支持最多 50 个命名方案，保存设备 GUID、听音用途、逐声道距离延迟、校正和上混参数；完整原始 PCM 归档和设备插拔自动切换仍属于后续版本。

授权与支付部署见 [商业授权说明](docs/COMMERCIAL_AUTH.md)。

## 当前能力

- Windows 使用 MMDevice endpoint GUID 绑定 CPAL 输出设备，macOS 使用 CPAL 设备标识；均支持 2.0/2.1、离散 4.0 和 5.1 输出的 5 秒 ESS 扫频。
- Mac 端显示手机 PCM 实时波形、RMS、峰值、采样率和信号状态。
- 正式测量前录制 3 秒环境声，建立稳定噪声功率谱，并以保相位、带最低增益保护的 STFT 抑制降低背景噪声影响。
- 主听音位先用 3 秒安全粉红噪声完成手机相对校准：复用环境底噪基线，要求信号高至少 `10 dB`；桌面近场可从轻声交谈音量开始。
- 模拟 2.1 增加低音炮整合步骤：依次测量低音炮关闭、相位 0° 和相位 180°，根据左右音箱下潜与分频区响应给出分频、相位及音量旋钮建议；三次辅助测量不会占用正式五点记录。
- 摆位页分别测量左右声道，自动比较 200 Hz–4 kHz 电平差与频响形状差。
- 提供可拖动检查的 2.0、2.1、4.0、5.1 程序化 3D 布局模型；音量校准和扫频时高亮当前发声单元，并显示推荐方位角与内倾角。
- 2.0/2.1 执行五个位置、左右声道共 10 次测量；4.0 共 20 次，5.1 共 30 次逐声道测量。
- 可选择固定听音位或全屋背景音乐。全屋模式每声道播放 12 秒粉红噪声，用户缓慢走动覆盖常用区域，Rust 使用 Welch 功率谱空间平均并强制只生成 PEQ。
- 固定听音位提供独立距离补偿：一次连续播放/录音内完成三轮锚点探测，以左前置首尾锚点拟合固定启动偏移和采样时钟斜率，只将拟合残差换算为相对到达时间；重复性不合格时拒绝应用，5.1 LFE 继续交给功放 bass management。
- HTTPS 手机网页 + WebRTC DataChannel 点对点 PCM；手机显示 dBFS 余量、音量/摆位/点位提示，并可远程开始、继续或返回测试。
- 已部署 Cloudflare Worker + Durable Object 一次性信令，云端不转发音频。
- Rust ESS 相关定位、反卷积、0.5 秒尾响、空间平均和目标曲线。
- 两种互斥校正模式：
  - 混合相位 FIR：幅度使用五点相对误差，相位使用主听音位左右 IR。
  - 低延迟 PEQ：只应用 Biquad，不与全量 FIR 重复叠加。
- 300 Hz 以下较强校正，300–600 Hz 平滑过渡，高频限制校正。
- 4.0/5.1 为每个离散声道生成独立 PEQ/FIR；5.1 LFE 使用 40–100 Hz 参考和 20–160 Hz 校正范围。
- 单频提升上限 `+6 dB`，总预衰减限制在 `-3` 至 `-6 dB`。
- 结果页提供 REW 风格频率响应对比、校正误差指标，以及由主听音位真实脉冲响应计算的 16 层时间衰减瀑布图。
- Equalizer APO endpoint 启用检测、设备限定配置、逐声道 Delay/FIR WAV/PEQ、配置备份及等响度 A/B；4.0/5.1 分别使用数字通道 1–4/1–6，兼容 Windows 对后置/侧环绕的命名差异。
- Windows 界面遵循 Metro 的排版优先和平面信息层级；macOS 保留独立平台外观。
- 原创 Rust 流式 2.0→4.0/5.1 上混：STFT 相关度/能量分析、中心与环境分离、steering 平滑、可选 LFE 和 ITU 回落兼容；分别封装为 Equalizer APO 4 入 4 出和 6 入 6 出 VST2，检测到原生多声道时自动旁路。
- 完成页可命名保存方案；首页可查看、启用和删除以前的方案，恢复时继续使用原 endpoint GUID、距离延迟和数字声道映射。
- 启动后自动检查 GitHub Releases 签名更新，支持下载进度、安装和应用重启。
- Windows NSIS 安装包构建。

## 项目结构

```text
src/                         Vue 3 桌面界面
src/components/              实时波形、3D 音响布局和声学结果图
src/models/                  2.0、2.1、4.0、5.1 布局与声道元数据
src/services/                Tauri 命令与 WebRTC 桌面 Peer
src/stores/                  校准会话共享状态
src-tauri/src/               Tauri 命令、CPAL、校准会话、系统 EQ
crates/dsp-core/             跨平台 Rust DSP
crates/upmix-vst-common/     共享 VST2 实时处理适配层
crates/upmix-vst/            Windows 6 入 6 出 VST2 与独立 host smoke
crates/upmix-vst40/          Windows 4 入 4 出 VST2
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
scripts\tauri-local.ps1 --bundles nsis --no-sign
```

已重新生成当前源码对应的开发构建：

```text
src-tauri/target/release/tuning-expert.exe
src-tauri/target/release/bundle/nsis/调音专家_0.2.0_x64-setup.exe
```

NSIS SHA-256：

```text
B7D9BF9EF3C59AE7254EB45E160AB9B8A7F46AD8AD415D7585EC5C22E7E1E8DB
```

本轮自动验证包括 Python DSP 5 项、Rust DSP 13 项、Tauri 后端 27 项、严格 Clippy、4×4/6×6 VST2 host smoke、Vue 生产构建、两个 Worker dry-run 和手机脚本语法检查。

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
6. 模拟 2.1 按提示完成低音炮关闭、相位 0°、相位 180° 三次测试，并固定软件建议的分频、相位和音量旋钮；其他布局跳过。
7. 固定听音位模式检查左右摆位；全屋背景音乐模式跳过甜点位检查，拿手机缓慢覆盖常用区域。
8. 固定听音位可执行独立距离补偿，保持手机不动完成三轮连续探测；全屋模式跳过该环节。
9. 固定听音位在主位、前、后、左、右五个位置测量，立体声每点 2 次、4.0 每点 4 次、5.1 每点 6 次；全屋模式每个离散声道执行一次 12 秒移动麦克风扫描。
10. 选择目标曲线和 FIR/PEQ 模式，在汇总及逐声道图中检查预测曲线、房间尾响与安全预衰减。
11. 应用到 Equalizer APO，并用保留相同 Preamp 的 A/B 旁路试听。
12. 命名并保存方案；下次启动可在首页直接查看或重新启用。

## 尚未完成

- Cloudflare Workers 已部署到 `soundmixer-lab.workers.dev`；正式品牌域名仍待绑定。
- `0.2.0` 手机控制台已通过 Worker dry-run；当前线上仍是旧录音页，需要配置 `CLOUDFLARE_API_TOKEN` 后重新部署静态资源。
- 微信支付和支付宝尚未配置真实商户资料，授权 Worker 不能生产下单。
- 真实手机到 Windows 的完整 10 次测量验收；本地双浏览器已验证信令和 DataChannel。
- Equalizer APO 自动安装和安装器集成。
- 方案库已实现命名保存和稳定设备 GUID 绑定；完整原始测量归档、版本迁移及设备插拔自动切换尚未完成。
- Rust 4×4/6×6 上混 VST2 已通过独立 host 的声场分离和原生多声道旁路测试；仍需真实 HDMI/USB 4.0/5.1 验证 Spotify、浏览器、格式切换和 CPU 占用。
- 4.0/5.1 逐声道编排、校正和 APO 映射已实现，但仍需真实多声道设备验证声道顺序、5.1 bass management 及 20/30 次测量。
- 距离补偿已通过固定偏移、800 ppm 漂移和早期反射合成测试；仍需在真实手机与房间中验证直接声识别、三轮重复性阈值和听感。
- GitHub 自动更新客户端和发布工作流已接入；正式可升级 release 仍需配置 Developer ID、公证及 Actions Secrets 后发布 `latest.json`。
- USB 输入设备枚举和 `.cal/.txt/.csv` 校准文件导入已接入；实时 CPAL 输入采集、波形与测量编排尚未完成。
- 手机直连蓝牙音响的手机端扫频与时钟同步。
- Flutter Android/iOS 平台目录和实机构建。
- macOS Process Tap、Aggregate Device、AUHAL 输出和异常恢复。

详细状态见 [AI Handoff](docs/AI_HANDOFF.md)。
