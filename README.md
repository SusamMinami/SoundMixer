# SoundMixer · 调音专家

<img src="assets/app-icon.svg" width="80" alt="SoundMixer 图标">

面向电脑音响、桌面聆听与家庭影院的跨平台调音工具。用手机完成声学测量，在电脑上生成并试听房间校正，也可以独立开启立体声到多声道的实时上混。

**[下载测试版](https://github.com/SusamMinami/SoundMixer/releases/latest)** · [快速开始](#快速开始) · [平台支持](#平台支持) · [故障排查](#故障排查) · [开发与构建](#开发与构建)

## 下载与版本

截至 2026-12-30：

| 平台 / 分支 | 当前状态 |
| --- | --- |
| Windows x64 | [v0.1.0 全功能测试版（NSIS）](https://github.com/SusamMinami/SoundMixer/releases/tag/v0.1.0) |
| macOS 14.2+ | 支持源码构建和本机测试；目前没有公开 macOS Release 安装包 |
| 开发分支 `main` | v0.1.1 开发源码，包含最新场景策略、按需 AI 修复、声道试听保护及更新确认 |

Windows 公开包为全功能测试构建（`test-entitlement`），并非普通正式授权版。v0.1.1 的新功能目前仅在源码中，尚未作为新的公开安装包发布。安装包及更新以后以上方 Releases 页面为准。

## 核心功能

### 房间测量与校正

- **手机测量**：通过 HTTPS 二维码配对，使用 WebRTC DataChannel 传输 PCM，实时查看电平、波形、采样率和测量状态。公网信令与局域网 HTTPS 两种方式可选。
- **音响布局与声道核对**：支持 2.0、2.1、4.0 和 5.1 的逐声道 PCM 测量、3D 音箱示意与独立测试；5.0 布局用于特定 HDMI 测量/试听场景，不当作通用 5.1 测量。
- **固定听音位**：在耳位及前、后、左、右、上、下七点测量，以主听音位作为相位参考，进行空间平均。提供摆位建议、距离补偿、2.1 低音炮整合与左右电平配平。
- **全屋聆听**：移动手机覆盖主要听音区域，使用每声道粉红噪声采集和空间功率谱平均，只生成 PEQ。
- **两种校正方案**：混合相位 FIR 或低延迟 PEQ，二者互斥；支持目标曲线、逐声道延迟、32 段用户音色调节与安全预衰减。
- **验证与保存**：支持等响度 A/B、校正前后真实复测、命名方案、按输出设备选择方案、测量中断恢复和本地原始 PCM 归档。

默认校正的是音箱、摆位、房间和听音区域共同形成的系统响应，并非音箱裸机频响。手机没有经过独立声学校准时，结果应视为相对测量。混合相位 FIR 已通过合成数值基准，不宣称等同商业实验室级校正产品；真实房间、设备和听感仍需验证。

### 实时多声道上混

以 Rust DSP 将立体声转换为 4.0 / 5.1，基于频域相关性、能量与空间分离保留声像，支持原生多声道自动旁路、可选 LFE，以及可折回立体声的混音设计。上混可独立使用，也可按平台和输出方案叠加房间校正。

| 场景 | 处理取向 | 高频修复（当前开发源码） |
| --- | --- | --- |
| 音乐 | 保留左右声像，平衡中置与环绕 | 可选、按需启用 |
| 电影 | 稳定对白中置、优先音画同步 | 强制关闭 |
| 氛围 | 增强空间包围感 | 可选、按需启用 |

输出方案支持自动、多声道 LPCM、Dolby Digital Plus（DD+）、DTS Core 和 AC-3。自动优先使用 LPCM，然后依次探测 DD+、DTS Core、AC-3；手动指定格式不可用时明确提示，不静默替换。不支持的编码格式、声道数量或硬件能力不会仅凭设备名称自动认定。

**音质优先**：保留 FFT 2048 的上混核心。短 FFT 及因果多尺度方案经过合成质量对照仍未通过非退化门，因此没有替换生产算法。详见 [上混低延迟质量验证](docs/UPMIX_LOW_LATENCY_QUALITY_GATE.md)。

### AI 音频修复

当前已集成可选的本地神经网络高频修复（自训 north-star 风格模型），针对输入中检测到的高频截止特征尝试补回高频，而非无差别提亮音色。

在 v0.1.1 开发源码中：

- 音乐、氛围场景保留用户的修复开关；电影场景强制旁路神经网络与谐波激励，正常重新建链时不预留额外 AI 延迟。
- 开启修复并不意味着模型一直运行：检测到连续缺失后才后台加载模型，健康输入或持续空闲约 5 秒后释放模型 Session；加载和推理未就绪时输出对齐的干声。
- Windows 支持 DirectML 与 CPU 回退。模型文件缺失时允许使用内置谐波激励（仅限允许修复的场景）；实时推理故障保持对齐旁路，不突然改变音频时序。
- **高频截止并不一定意味着音质受损**，自动识别不保证每一种音源都适合修复，也不承诺还原已经丢失的原始录音信息。

短窗口因果模型、高频/低频/瞬态的联合修复仍是实验研究，已验证部分模型接口、条件隔离及性能，**尚未加入产品的正式音频修复功能**。

[模型说明](models/README.md) · [场景策略](docs/HF_UPMIX_SCENE_POLICY.md) · [短窗实验](docs/HF512_REALTIME_PROTOTYPE.md) · [多任务修复研究](docs/SONICMASTER_ADAPTATION.md)

## 平台支持

| 能力 | Windows | macOS 14.2+ |
| --- | --- | --- |
| 输出设备与 PCM 测量 | CPAL / WASAPI，MMDevice endpoint GUID | CPAL / Core Audio |
| 系统校正 | Equalizer APO（需为目标输出启用） | Core Audio Process Tap + AUHAL |
| 4.0 / 5.1 LPCM 上混 | APO VST2（4 入 4 出 / 6 入 6 出） | Process Tap 实时 Rust DSP |
| HDMI 压缩码流上混 | WASAPI loopback + HDMI 独占输出、编码原型 | Process Tap + Core Audio physical format、编码原型 |
| 本机控制 | 桌面 UI | 桌面 UI、[CLI / MCP 控制](docs/LOCAL_CONTROL.md) |

实际支持由系统协商的输出声道、驱动和功放决定：

- 电视或功放能够透传压缩格式，不代表系统能够直接输出 4/6 声道 PCM。普通逐声道 PCM 测量要求相应的离散声道；模拟 2.1 的低音炮通常由硬件分频联动。
- Windows 压缩码流需要不同于目标独占 HDMI 的独立 48 kHz 立体声采集端点（例如虚拟声卡）；该路径当前以纯上混为主。
- macOS LPCM 需在「音频 MIDI 设置」确认目标 4/6 声道布局。macOS 下 AC-3/DTS 已有特定电视/功放实测记录，其他组合和 Windows 编码输出仍需真实硬件验收。
- HDMI 测试、切换格式及独占输出前须调低功放音量。编码和帧解析测试通过不等于实际功放声道映射已经验证。

## 快速开始

1. 安装对应平台版本，打开首页，选择实际连接的输出设备和音箱布局。
2. 先降低播放音量，逐声道核对物理音箱与 3D 高亮是否一致。测量前停止实时上混，避免测试音被重新分配到其他声道。
3. 新建测量，扫码配对手机。优先使用 [mobile.samluo.top](https://mobile.samluo.top)；公网不可达时可选择内置局域网 HTTPS 配对（首次使用可能需要安装本地 CA）。
4. 按向导录制环境噪声、校准音量，并检查摆位、距离或低音炮。测量过程中保持环境安静，按提示移动手机。
5. 生成 PEQ 或混合相位 FIR 校正，查看预测结果；需要时应用校正并使用等响度 A/B、真实复测比较，而不只看预测曲线。
6. 命名保存方案，之后可在首页或系统状态栏切换、启用及旁路。仅想上混时，无需先做测量，可直接在首页选择输出方案和场景，确认安全音量后启动。

详细指引：[局域网手机配对](docs/LOCAL_PAIRING.md) · [独立音箱与 HDMI 声道核对](docs/DISCRETE_SPEAKER_TEST.md) · [手机房间扫描（实验）](docs/ROOM_SCAN.md)

## 账户、授权与软件更新

桌面普通版本支持游客及免费邮箱账户浏览功能、测量和结果预览。一次性购买的专业版解锁混合相位 FIR、系统校正、实时上混、等响度 A/B 和配置的保存与应用；以应用实际权限为准。手机网页配对免费，邮箱密码只提交认证服务。当前账户及人工开通方式见 [商业授权说明](docs/COMMERCIAL_AUTH.md)。

包含新更新流程的开发版本会先检查 GitHub Releases，列出当前/目标版本与简明发布说明，由用户决定是否下载和安装；安装前验证更新签名。正式包与测试包必须明确区分，参见 [签名及发布流程](docs/AUTO_UPDATE_RELEASE.md)。

## 故障排查

如果软件逐声道测试出现多只音箱同时发声，先停止实时上混，核对当前选中的端点、系统声道配置及功放的额外环绕处理；不要在正在输出的 HDMI 独占码流中直接进行 PCM 测试。详见 [独立声道测试与 AC-3 排查](docs/DISCRETE_SPEAKER_TEST.md)。

包含诊断日志的新版会在本地保留最近 5 个 UTC 自然日的运行和测试记录：

- Windows：`%APPDATA%\com.tuningexpert.desktop\diagnostic-logs`
- macOS：`~/Library/Application Support/com.tuningexpert.desktop/diagnostic-logs`

日志不保存音频、账户或真实设备标识，不自动上传。反馈问题时请提供版本、系统、输出方式、音箱布局、复现步骤以及对应日志。不要打包整个应用数据目录。[日志说明](docs/LOCAL_DIAGNOSTIC_LOGS.md) · [报告问题](https://github.com/SusamMinami/SoundMixer/issues)

## 开发与构建

项目采用 Tauri 2 + Vue 3 + TypeScript，实时 DSP 与桌面后端使用 Rust。

| 目录 | 用途 |
| --- | --- |
| `src/` | 桌面 UI、3D 音响布局、测量工作流 |
| `src-tauri/` | Tauri 后端、系统音频、授权、手机配对、平台原生桥 |
| `crates/dsp-core/` | 测量分析、PEQ/FIR、上混与 AI 修复 |
| `crates/upmix-vst-common/`、`crates/upmix-vst/`、`crates/upmix-vst40/` | Windows VST2 适配 |
| `crates/encoded-audio/` | HDMI 编码原型、IEC 61937 与实时队列 |
| `models/` | 本地高频修复模型及说明 |
| `mobile-web/`、`mobile-app/` | 手机测量网页、Flutter 伴侣 App 源码骨架 |
| `cloudflare/` | 信令与账户授权服务 |
| `scripts/`、`dsp/`、`docs/` | 构建、测试、算法参考和技术文档 |

构建依赖 Node.js 20.19+（推荐 22.12+）、Rust stable、平台 SDK（Windows MSVC Build Tools / Windows SDK，macOS Xcode / Command Line Tools）。Python 3.10+ 用于算法基准，不是桌面运行时必需依赖。

```sh
npm ci
npm run build
npm run tauri -- dev

# DSP 与桌面后端测试
cargo test --manifest-path crates/dsp-core/Cargo.toml --features neural-hf
cargo test --manifest-path crates/upmix-vst-common/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml --features test-entitlement

# 构建本机全功能测试包；不用于正式授权发布
npm run tauri -- build --features test-entitlement
```

macOS 本机测试脚本为 `scripts/build-macos-test.sh`，Windows 使用自备 Rust/MSVC 工具链或项目内 `scripts/tauri-local.ps1` 隔离脚本（需先准备对应工具链）。`test-entitlement` 是本地/明确标注的测试构建特性，不等同正式许可证，不应混入普通正式版。发布前需准备生产授权公钥、平台签名、公证（macOS）和 updater 签名。

### 技术文档及当前边界

- [开发交接及历史技术记录](docs/AI_HANDOFF.md)（旧版本基线，仅作历史参考）
- [macOS 技术设计](docs/MACOS_PRODUCT_TECH_DESIGN.md) / [Windows 路线](docs/WINDOWS_DESKTOP_ROADMAP.md)
- [HDMI 实时编码](docs/REALTIME_DTS_ENCODING_DESIGN.md) / [本地 CLI 与 MCP](docs/LOCAL_CONTROL.md)
- [上混质量验证](docs/UPMIX_LOW_LATENCY_QUALITY_GATE.md) / [AI 修复策略](docs/HF_UPMIX_SCENE_POLICY.md) / [多退化联合修复](docs/MULTI_RESTORATION_RESEARCH.md)
- [手机 HTTPS 配对与部署](docs/LOCAL_PAIRING.md) / [域名配置](docs/CUSTOM_DOMAIN.md)
- [Gitee 镜像同步工具](docs/GITEE_MIRROR.md)

尚待真实设备验证的重点：多声道实际输出及功放格式锁定、手机测量精度与校正后听感、真实音画同步和长时间资源占用；自动设备热插拔切换、原生手机 AR 扫描、完整 USB 校准麦测量路径仍在规划或开发。不要将代码合并、合成测试或本机测试包视为上述功能已正式发布。

## 许可协议

本项目采用 PolyForm Noncommercial License 1.0.0（个人非商业免费 + 商业付费双轨授权）：

- 个人与非商业用途免费：个人自用、学习研究、无偿交流修改，以及教育、学术、公益等非商业用途，按 [LICENSE](LICENSE) 条款免费开放。
- 商业用途须事先付费授权：未经 SusamMinami 事先书面付费授权，严禁将本软件（含源码、安装包、更新包、衍生修改版或文档）用于任何商业或营利目的，包括付费安装/配置/调试服务、预装或捆绑硬件销售、直接或变相出售副本及衍生包等。
- 商业授权联系：`1015619910@qq.com`。
- 应用内专业版付费购买属于软件自身的商业授权销售，与本仓库源码许可无关；第三方不得据此转售或分发商业授权。

第三方组件仍保留其各自许可证，详见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
