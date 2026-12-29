# 调音专家

[macOS 本机 CLI 和 IPC 使用说明](docs/LOCAL_CONTROL.md) · 手机测量、录音分析和 HDMI 上混试听

Tauri 2 + Vue 3 桌面端音响校准工具。Windows 使用 Equalizer APO，macOS 14.2+ 使用 Core Audio Process Tap + AUHAL；两端共享真实扫频、WebRTC PCM、Rust DSP、声道核对、等响度 A/B 和校正后真实复测。

项目不使用“Dirac Live 级”宣传。混合相位 FIR 通过合成系统基准验证，但真实房间、手机型号和听感仍需继续积累验证数据。

## 版本与授权

- 桌面端开屏直接进入首页，允许游客浏览全部功能；手机配对后可用邮箱登录/注册并同步到电脑，也可选择本次运行有效的游客测量。
- 游客和免费邮箱账户支持摆位引导、完整测量与结果预览，不保存或应用配置。
- 桌面专业版一次性购买，解锁混合相位 FIR、系统 EQ、A/B，以及命名方案的保存与应用。
- 手机网页与伴侣 App 免费，通过点对点配对使用；邮箱密码只提交给认证 Worker。
- 当前专业版采用站外个人收款码人工核款，管理员按付款参考号和邮箱升级会员；微信、支付宝、QQ 第三方登录与自动支付代码保留但不启用。
- 签名许可证支持离线使用，默认离线有效期由授权服务配置。

专业版支持最多 50 个命名方案，保存设备 GUID、听音用途、逐声道距离延迟、基础校正、32 段用户音色和上混参数；测量原始 PCM 会自动保存为本地 Float32 WAV，设备插拔自动切换仍属于后续版本。

授权与支付部署见 [商业授权说明](docs/COMMERCIAL_AUTH.md)。

## 许可协议

本项目采用 PolyForm Noncommercial License 1.0.0（个人非商业免费 + 商业付费双轨授权）：

- 个人与非商业用途免费：个人自用、学习研究、无偿交流修改，以及教育、学术、公益等非商业用途，按 [LICENSE](LICENSE) 条款免费开放。
- 商业用途须事先付费授权：未经 SusamMinami 事先书面付费授权，严禁将本软件（含源码、安装包、更新包、衍生修改版或文档）用于任何商业或营利目的，包括付费安装/配置/调试服务、预装或捆绑硬件销售、直接或变相出售副本及衍生包等。
- 商业授权联系：`1015619910@qq.com`。
- 应用内专业版付费购买属于软件自身的商业授权销售，与本仓库源码许可无关；第三方不得据此转售或分发商业授权。

第三方组件仍保留其各自许可证，详见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

## 测量原则

- 默认目标是校正音箱、摆位、房间与听音区域共同形成的系统响应，不把听音位结果表述为音箱裸机频响。
- 固定听音位使用主位、前、后、左、右、上、下七点逐声道测量，将听音区域建模为三维体积；幅度采用主位加权空间平均，固定相位参考只取主听音位。
- 麦克风贴近单元或倒相孔的声学近场测量只适合单元、低频延伸和故障诊断，不能单独代表整只音箱或最终听感，不作为普通用户的必经步骤。
- 完整音箱本体表征需要校准 USB 测量麦、受控几何以及低频近场与带时间窗的中高频测量合并；手机模式不生成独立的“音箱裸机校正”。
- 文档中的“桌面短距离聆听”指音箱与听者距离较近，麦克风仍放在耳位，不等同于把麦克风贴近喇叭单元。

## 当前能力

- Windows 使用 MMDevice endpoint GUID 绑定 CPAL 输出设备，macOS 使用 CPAL 设备标识；均支持 2.0/2.1、离散 4.0 和 5.1 输出的 5 秒 ESS 扫频。
- 首页为紧凑的双栏日常控制台：左侧集中输出设备、房间校正和测量入口，右侧由更重要的实时上混面板独占；桌面窗口降至约 `660px` 前保持双栏，避免 800–900px 测试窗口被错误堆叠成长页面。未登录提示不再占用首页内容区，账户入口仍固定在右上角。
- 所有非首页页面在左下角复用统一返回按钮；向导第一页显示“返回首页”，后续步骤显示“上一步”。桌面与手机端所有按钮都有按压缩放、变色和低音量双音点击反馈，并尊重系统“减少动态效果”设置。
- 系统状态栏使用不同波形图标区分“校正工作中 / 已旁路或未配置”；右键可快速开关校正并切换任一本地方案，菜单与前端操作同步刷新。
- Mac 端显示手机 PCM 实时波形、RMS、峰值、采样率和信号状态。
- 正式测量前录制 3 秒环境声，建立稳定噪声功率谱，并以保相位、带最低增益保护的 STFT 抑制降低背景噪声影响。
- 主听音位先用 3 秒节目响度参考粉红噪声完成手机相对校准：目标约 `-18 dBFS RMS`，峰值限制 `-6 dBFS`，实际确定性信号约为 `-18.7 dBFS RMS`。它比旧版 `-26.7 dBFS RMS` 更接近正式 ESS 和常见节目，复用环境底噪基线并要求信号高至少 `10 dB`。
- 模拟 2.1 增加低音炮整合步骤：先要求分频/音量回到中点、相位为 0°，再测量低音炮关闭、相位 0° 和相位 180°；按建议调整硬件后必须完整复测一次，并将相位恢复到最终建议值，才允许进入后续校正。
- 摆位页分别测量左右声道，自动比较 200 Hz–4 kHz 电平差与频响形状差，并预览只衰减较响一侧的软件配平建议。
- 提供可拖动检查的 2.0、2.1、4.0、5.1 程序化 3D 布局模型；音量校准和扫频时提高当前发声单元亮度，并在其上方显示关闭深度遮挡的镜头朝向定位环，即使音箱位于模型背面也能识别。
- 2.0/2.1 执行七个三维位置、左右声道共 14 次测量；4.0 共 28 次，5.1 共 42 次逐声道测量。旧五点会话仍按原点位和权重恢复。
- 测量页在每个位置完成后立即在顶部加入该位置曲线并更新加权空间平均，全部完成后保留曲线并显示总结。
- 测量会话按账户原子保存；应用重启后可恢复已完成声道，分析失败或中断声道进入独立重测清单，不重复播放同一位置的其他有效声道。
- 环境声、低音炮辅助、距离、正式测量、全屋扫描和校正后验证的原始单声道 PCM 均先保存为 Float32 WAV，再进入 DSP 分析。目录位于 `app_data_dir/measurements/sessions/<session-id>/raw/`。
- 可选择固定听音位或全屋背景音乐。全屋模式每声道播放 12 秒粉红噪声，用户缓慢走动覆盖常用区域，Rust 使用 Welch 功率谱空间平均并强制只生成 PEQ。
- 固定听音位提供独立距离补偿：一次连续播放/录音内完成三轮锚点探测，以左前置首尾锚点拟合固定启动偏移和采样时钟斜率，只将拟合残差换算为相对到达时间；重复性不合格时拒绝应用，5.1 LFE 继续交给功放 bass management。2.1 顺序固定为摆位、距离、低音炮、正式测量。
- HTTPS 手机网页 + WebRTC DataChannel 点对点 PCM；手机显示 dBFS 余量、音量/摆位/点位提示，并可远程开始、继续或返回测试。
- 手机浏览器的麦克风 MediaStream 在校准会话中保持就绪，以维持实时电平并避免每个声道重复授权；系统麦克风指示灯持续点亮不代表仍在写入测量。页面会明确区分“录音、收尾、分析、待命”，只有录音阶段的 PCM 会计入当前结果。
- 应用内置 LAN HTTP/HTTPS、动态 IP/端口、持久本地 CA 和证书/配对二维码，不需要 Node 服务或固定 IP 构建。
- 正式连接手机前逐声道播放安全短提示音，要求用户确认 3D 高亮音箱与物理声道映射。
- 已部署 Cloudflare Worker + Durable Object 一次性信令，云端不转发音频。
- Rust ESS 相关定位、反卷积、0.5 秒尾响、空间平均和目标曲线。
- 两种互斥校正模式：
  - 混合相位 FIR：幅度使用七点三维相对误差，相位使用主听音位左右 IR。
  - 低延迟 PEQ：只应用 Biquad，不与全量 FIR 重复叠加。
- PEQ 逐个选择滤波器并在每次加入后重新计算整段残差；只有继续降低整体 RMS 误差的候选才会保留，避免相邻中低频削减叠加造成主体和人声厚度过度衰减。
- 300 Hz 以下较强校正，300–600 Hz 平滑过渡，高频限制校正。
- 4.0/5.1 为每个离散声道生成独立 PEQ/FIR；5.1 LFE 使用 40–100 Hz 参考和 20–160 Hz 校正范围。
- 单频提升上限 `+6 dB`，总预衰减限制在 `-3` 至 `-6 dB`。
- 曲线页先展示 20–200 Hz、200 Hz–2 kHz、2–8 kHz 和跨位置差异；目标曲线名称明确标为 Harman/B&K 风格或 Flat 参考，不声称精确复刻标准。带高低音旋钮的设备会优先给出宽带硬件建议，调整后先切换到 0 dB 测量旁路，再同时清除内存和会话恢复中的旧正式测量。
- 结果页取消主要模块折叠，按概览、32 段 EQ、频响/时间衰减、上混、方案保存和真实复测连续向下排列；历史方案只有在 `session_id` 与当前测量会话一致时才显示空间概览和复测入口。
- 32 段图示 EQ 同时显示自动校正量与用户音色偏移。用户层限制为每段 `±6 dB`、Q `4.32`，应用到所有非 LFE 声道；新增提升会重新计算安全预衰减，旧方案缺少该字段时按零偏移兼容读取。
- 校正应用后逐声道重新录音；结果图可在“设计预测”和“真实复测”之间切换，真实视图叠加主听音位校正前、目标和实际校正后三条曲线，并保留逐声道选择。复测面板独立显示 100–300 Hz 与 300 Hz–2 kHz 前后误差，直接检查中低频和中频保护。
- 正式校正使用主听音位左右前置的 200–1000 Hz 参考电平做宽带配平：差值低于 `0.5 dB` 不处理，超过时只衰减较响声道、最多 `6 dB`，不提升较弱声道。配平写入 Windows APO、macOS 实时 DSP、HDMI 编码前处理、方案保存和真实复测；复测继续保留未归一化参考电平用于核验。
- ESS 结果同时保存线性重建的“失真 + 噪声残差估计”；它反映录音相对线性模型的残差，不等同实验室 THD，且全屋移动粉红噪声不提供该值。
- Equalizer APO endpoint 启用检测、设备限定配置、逐声道 Delay/FIR WAV/PEQ、配置备份及等响度 A/B；4.0/5.1 分别使用数字通道 1–4/1–6，兼容 Windows 对后置/侧环绕的命名差异。
- 电视能透传压缩音轨不代表系统开放了 4/6 声道线性 PCM。首页允许选择自动、多声道 LPCM、Dolby Digital Plus、DTS Core 或 AC-3；自动模式按 `LPCM → Dolby Digital Plus → DTS Core → AC-3` 选择，手动模式不可用时明确报错且不会静默切换。DD+ 原型使用 1024 kbps、48 kHz 5.1 编码和 192 kHz IEC 61937 载波。macOS 使用 Process Tap 和 Core Audio physical format，Windows 使用独立 48 kHz 输出端点的 WASAPI loopback、常驻编码器和目标 HDMI 独占输出；Windows 的采集源不能与独占 HDMI 相同，推荐虚拟声卡，压缩源码首版只支持纯上混。源码模式要求功放低音量确认并完成 burst 预填充，停止或连续欠载时恢复共享 PCM。`LG TV SSCR2 -> 功放` 已完成 macOS AC-3/DTS 实测；DD+ 与 Windows 全部源码格式仍需真实电视/功放验收格式锁定、声道映射、长时间运行和异常恢复。
- macOS Process Tap 排除本应用输出；macOS 14/15 使用物理输出时钟 Aggregate，macOS 26 优先使用 Tap-only Aggregate，经无锁环形缓冲送入 AUHAL；Rust 实时处理逐声道 Biquad、分区 FIR、Delay、预衰减、响度匹配旁路和 4.0/5.1 上混。为避免应用自身扫频绕过 Tap，校正后复测会先用同一逐声道处理器离线渲染测试信号，再以所有声道统一安全增益直出。
- Windows 界面遵循 Metro 的排版优先和平面信息层级；macOS 保留独立平台外观。
- 原创 Rust 流式 2.0→4.0/5.1 上混：STFT 相关度/能量分析、中心与环境分离、steering 平滑、可选 LFE 和 ITU 回落兼容；Windows 使用 Equalizer APO 4 入 4 出/6 入 6 出 VST2，macOS 在 Process Tap 回调内实时路由到 AUHAL。两端检测到原生多声道时都会保持两秒自动旁路。macOS 必须先在“音频 MIDI 设置”中让目标设备暴露精确的 4/6 声道布局。
- 上混面板提供「启用码率提升（高频修复）」开关（默认关闭）：在上混前用自训的 north-star 风格神经网络模型（`models/north-star-hf-44k.onnx`，见 `models/README.md`）预测并补回低码率音源缺失的高频，开关随方案保存，并同步到 Windows VST2 的 `HF` 参数；模型缺失时回退到移植自 paradoxfist-audio-player 的 HF Restore 谐波激励（MIT，见 `THIRD_PARTY_NOTICES.md`）。
- 完成页可命名保存方案；首页可按输出设备选择并启用以前的方案，恢复时继续使用原 endpoint GUID、距离延迟、数字声道映射、用户 EQ 与上混参数。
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
src-tauri/native/            macOS Process Tap、Aggregate Device 与 AUHAL 桥
crates/dsp-core/             跨平台 Rust DSP
crates/encoded-audio/        DD+/AC-3/DTS Core FFmpeg 原型、帧解析与 IEC 61937 自检
crates/upmix-vst-common/     共享 VST2 实时处理适配层
crates/upmix-vst/            Windows 6 入 6 出 VST2 与独立 host smoke
crates/upmix-vst40/          Windows 4 入 4 出 VST2
dsp/                         Python 算法参考与数值基准
mobile-web/                  HTTPS 手机测量网页
cloudflare/signaling/        Worker + Durable Object 信令
cloudflare/auth/             邮箱账户、游客同步、离线许可证与人工会员开通
mobile-app/                  Flutter App 源码骨架
docs/AI_HANDOFF.md           当前工程状态和后续任务
docs/AUTO_UPDATE_RELEASE.md  macOS 签名、Updater 和 GitHub Release 流程
docs/MACOS_PRODUCT_TECH_DESIGN.md
docs/REALTIME_DTS_ENCODING_DESIGN.md
docs/WINDOWS_DESKTOP_ROADMAP.md
scripts/cargo-local.ps1      当前 Windows 机器的隔离 Rust 构建
scripts/tauri-local.ps1      当前 Windows 机器的安装包构建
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
scripts\tauri-local.ps1 --bundles nsis --no-sign --features test-entitlement
```

`test-entitlement` 只用于本地测试 Release：它在 Rust 后端直接提供 Pro 权限并在账户页标记“全功能测试构建”。不带该特性的普通 Release 仍要求有效的 Ed25519 许可证。

已重新生成当前源码对应的全功能测试构建：

```text
src-tauri/target/release/tuning-expert.exe
src-tauri/target/release/bundle/nsis/调音专家_0.1.0_x64-setup.exe
```

NSIS SHA-256：

```text
9CE335C9BBD95AB963E651D9E907D729B2A7948DF1F4A5791BC17C08A052AC1F
```

当前自动验证覆盖 Python DSP、Rust DSP、DD+/AC-3/DTS 编码与 IEC 61937、macOS/Windows Tauri 后端、严格 Clippy、4×4/6×6 VST2 host smoke、Vue 生产构建、Worker dry-run 和手机脚本语法检查。最终精确计数见 [AI Handoff](docs/AI_HANDOFF.md)。

该测试构建已写入 `samluo.top` 默认服务地址，但未写入生产许可证公钥，并通过 `test-entitlement` 开放全部专业版功能，只用于构建和实机验证。正式发布包必须移除该特性，按商业授权说明注入公钥、签名并重新构建。

macOS 首轮测量链路测试使用：

```sh
TUNING_EXPERT_MOBILE_URL='https://mobile.samluo.top' \
  scripts/build-macos-test.sh
```

所有 debug 构建默认使用本地专业版测试授权，可用 `TUNING_EXPERT_DEV_AUTH=free` 覆盖为免费版测试；Windows 测试 Release 则必须显式启用 `test-entitlement`。上述 macOS 脚本只生成 arm64 debug 包，不用于分发。测试范围和通过标准见 [macOS 首轮实机测试](docs/MACOS_FIRST_DEVICE_TEST.md)。

当前本机产物：

```text
src-tauri/target/debug/bundle/dmg/调音专家_0.2.0_aarch64.dmg
src-tauri/target/release/bundle/macos/调音专家.app
src-tauri/target/release/bundle/macos/调音专家_0.1.0_aarch64-test.zip
```

合并 `origin/main@3777aea` 后的最新 debug DMG 已写入 `api.samluo.top`、`mobile.samluo.top`、许可证公钥和音频输入 entitlement，并通过 ad-hoc 深度签名校验。SHA-256：

```text
62efc5bff3b638a991c15398464d373ea8f8568d6650f1912f54f6ec4478687d
```

该包尚未做 Developer ID 签名与公证，只用于当前实机测试。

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

当前正式自有域名：

```text
https://mobile.samluo.top
```

覆盖默认地址时，在构建或启动桌面端前设置：

```powershell
$env:TUNING_EXPERT_MOBILE_URL = 'https://mobile.samluo.top'
$env:TUNING_EXPERT_SIGNALING_URL = 'https://mobile.samluo.top'
```

桌面二维码只携带 24 字节随机配对码。Worker 保存 offer/answer 十分钟；PCM 通过 WebRTC DataChannel 在手机和桌面之间传输。

连接页可在自有公网域名和内置局域网 HTTPS 之间切换。公网域名无需安装证书；公网不可达时可切换到完全本地的 LAN 模式。域名接入见 [samluo.top 服务域名接入](docs/CUSTOM_DOMAIN.md)，本地证书步骤见 [内置局域网配对](docs/LOCAL_PAIRING.md)。

## 使用流程

1. 选择电脑实际连接的音响类型和输出设备，在 3D 模型中检查推荐布局与角度。
2. 逐声道播放短提示音，确认高亮模型与物理音箱一致。
3. 优先扫描 `mobile.samluo.top` 公网二维码；无法访问时切换局域网直连，首次使用需安装本地 CA。
4. 在桌面实时波形中确认手机 PCM、采样率和输入电平持续更新。
5. 保持音响静音，在主听音位录制 3 秒环境声；突发说话或移动噪声出现时重新录制。
6. 用粉红噪声校准录音余量。
7. 若音响本体带高低音旋钮，先把它们恢复到中点 / 0，再通过手机相对音量测试。
8. 固定听音位模式检查左右摆位；若实际移动了主音箱，当前版本需要返回摆位步骤重新测试。全屋背景音乐模式跳过甜点位检查，拿手机缓慢覆盖常用区域。
9. 固定听音位可执行独立距离补偿，保持手机不动完成三轮连续探测；2.1 随后按提示完成低音炮关闭、相位 0°、相位 180° 三次测试，在实际调整旋钮后完整复测，并恢复和确认最终相位；全屋 2.1 则在距离环节前完成低音炮整合。
10. 固定听音位在主位、前、后、左、右、上、下七个位置测量，立体声每点 2 次、4.0 每点 4 次、5.1 每点 6 次；每完成一个位置，顶部立即增加实测曲线并更新空间平均。全屋模式每个离散声道执行一次 12 秒移动麦克风扫描。
11. 选择目标曲线和 FIR/PEQ 模式；先查看低频、中频、高频和七点位置差异的测量概览。若按硬件建议调整高低音旋钮，应用会清除旧正式测量并引导重新测量，再生成校正。
12. 应用到 Equalizer APO 或 macOS Process Tap，并用保留相同 Preamp 的 A/B 旁路试听。
13. 保持校正开启重新测量，检查逐声道真实前后误差和改善值。
14. 命名并保存方案；下次启动可在首页直接查看或重新启用。

## 尚未完成

- Cloudflare Workers 已部署到 `mobile.samluo.top` 和 `api.samluo.top` Custom Domain；仍需从中国大陆不同运营商网络完成真实手机可达性验收。
- 当前本地手机控制台和授权 Worker 含有尚未部署到 Custom Domain 的更新，推送代码后仍需单独执行 Cloudflare 部署与线上冒烟测试。
- 邮箱 Owner 专业版账户、线上许可证签发和客户端公钥验签已验证；第三方登录保持关闭。人工核款审计表与 `grant-pro` 管理脚本已接入，但真实收款码、公开购买页、邮箱验证和退款/对账流程仍需配置。
- 微信、支付宝、QQ 登录与自动支付代码保留但不配置生产凭据，客户端不会展示为可用登录方式。
- 真实手机到 Windows 的完整 14 次测量验收；本地双浏览器已验证信令和 DataChannel。
- Equalizer APO 自动安装和安装器集成。
- 方案库已实现命名保存和稳定设备 GUID 绑定；原始测量归档已完成，算法版本迁移及设备插拔自动切换尚未完成。
- Windows 4×4/6×6 VST2 与 macOS Process Tap 4.0/5.1 上混均通过声场路由和原生多声道旁路测试；仍需真实 HDMI/USB 设备验证 Spotify、浏览器、格式切换、声道顺序和 CPU 占用。
- 4.0/5.1 逐声道编排、校正和 APO 映射已实现，但仍需真实多声道设备验证声道顺序、5.1 bass management 及 28/42 次测量。
- 距离补偿已通过固定偏移、800 ppm 漂移和早期反射合成测试；仍需在真实手机与房间中验证直接声识别、三轮重复性阈值和听感。
- 2.1 固定听音位已按“音量 → 摆位 → 距离 → 低音炮 → 七点三维测量”编排；全屋模式的低音炮整合仍以单一主位为参考，后续需改为区域低频平均。
- 七点校正使用主位 `30%`、其余六点共享 `70%` 的线性幅值平均；跨位置标准差会压低不稳定频段的校正，深窄零点禁止提升。后续仍需用真实房间数据调优阈值并增加相干性估计。
- GitHub 自动更新客户端和发布工作流已接入；正式可升级 release 仍需配置 Developer ID、公证及 Actions Secrets 后发布 `latest.json`。
- USB 输入设备枚举和 `.cal/.txt/.csv` 校准文件导入已接入；实时 CPAL 输入采集、波形与测量编排尚未完成。
- 手机直连蓝牙音响的手机端扫频与时钟同步。
- Flutter Android/iOS 平台目录和实机构建。
- macOS Process Tap/AUHAL 已在 macOS 15.7.7 完成非零 PCM、定向处理回放和退出恢复；仍需手动 A/B、长时间播放、热插拔和采样率变化验收。
- 2026-07-25 首轮新 PEQ 复测显示全频误差 `6.2 → 6.6 dB`，但后续确认当时 macOS 复测扫频来自被 Process Tap 排除的应用自身，实测变化与设计 PEQ 响应相关性为负，因此该结果无效，不能用来判断中频保护。复测专用校正信号路径和传递函数单元测试已补齐，仍需手机重新配对后完成真实房间复测。

详细状态见 [AI Handoff](docs/AI_HANDOFF.md)。

## 本地故障诊断日志

包含日志功能的版本会保留最近 5 个 UTC 自然日的本地运行与测试日志。详见 [如何查找、分享及理解诊断日志](docs/LOCAL_DIAGNOSTIC_LOGS.md)。
