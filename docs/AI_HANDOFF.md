# AI Handoff：调音专家

> 最后更新：2026-07-30
>
> 当前平台：Windows APO 与 macOS Core Audio Process Tap 共享同一测量、校正和真实复测流程
>
> 状态：`0.2.0` 已接入 `samluo.top` 自有域名、游客/邮箱账户与人工会员、完整测量/校正/真实复测、命名方案、Windows VST2、macOS Process Tap PCM 上混，以及 Windows/macOS Dolby Digital Plus/AC-3/DTS Core IEC 61937 实时上混原型；真实 30 分钟源码流、热插拔/睡眠、精确声道映射、授权生产编码器和正式签名发布仍待验收

> Git 整合基线：`origin/main@b4faadb`；当前分支继续包含 LPCM/DD+/AC-3/DTS 输出策略、Windows 源码桥和全功能测试 Release 特性。

## 0. 商业模式与授权

- 桌面端开屏不强制登录，所有功能入口可浏览；首页和向导右上角常驻账户入口。
- 手机配对后可邮箱登录/注册并通过 DataChannel 同步桌面，也可选择本次运行有效的游客身份。
- 游客与免费邮箱账户：摆位引导、测量、结果预览；不保存或应用配置。
- 桌面专业版：一次性购买，解锁混合相位 FIR、系统 EQ、A/B，以及命名方案的保存与应用。
- 不采用订阅或大版本升级费。
- 当前采用站外个人收款码人工核款，管理员按注册邮箱和唯一付款参考号开通 `pro`。
- 微信、支付宝、QQ 登录及自动支付代码保留但不配置凭据、不在主流程启用。
- 手机网页与伴侣 App 免费，邮箱密码只提交给认证 Worker。
- Ed25519 签名许可证支持离线使用；桌面包只持有公钥。
- Cloudflare D1 授权服务位于 `cloudflare/auth/`。

实现细节和商户接入见 `docs/COMMERCIAL_AUTH.md`。

## 1. 产品边界

目标是同一应用完成测量、计算、试听和系统 EQ：

- Windows 本地桌面端：Tauri 2 + Rust DSP + Equalizer APO。
- macOS 本地桌面端：最低 14.2，目标为 Core Audio Process Tap + Rust DSP。
- 手机测量端：HTTPS 网页优先，Flutter App 为受限或硬件连接场景补充。
- 调音策略：硬件摆位优先，DSP 处理剩余误差。
- 默认校准对象是“音箱 + 摆位 + 房间 + 听音区域”的系统响应；听音位测量不等于、也不能反推出音箱裸机频响。
- 固定听音位以主位、前、后、左、右、上、下七点幅度和主位相位为核心，不强制普通用户先把麦克风贴近单元测量。
- 声学近场只作为校准 USB 测量麦高级模式的可选单元/低频/故障诊断。完整音箱本体表征需要合并低频近场与带时间窗的中高频测量，手机模式不得生成独立的全频音箱裸机校正。
- “桌面短距离聆听”只表示音箱离听者较近，麦克风仍位于耳位；后续界面和文档避免用“桌面近场”指代该场景。
- 不宣传“Dirac Live 级”。混合相位 FIR 只按已有数值基准描述。

## 2. 当前已实现

### 2.1 桌面与测量

- Vue 生产构建已修复，状态迁移到 `src/stores/tuning.ts`。
- Tauri 2 动态状态栏已接通：工作中与旁路/未配置使用不同波形图标；右键菜单显示当前状态、校正勾选开关和全部本地方案，前端应用/保存/删除/旁路与托盘切换后都会重建菜单和 tooltip。
- 首页改为紧凑双栏控制台：左侧集中输出/校正选择和测量入口，右侧由 `UpmixControlPanel.vue` 独占并作为主要操作；响应式断点从 800/900px 下调到约 660px，标准 800–900px Tauri 窗口不会再纵向堆叠。“先浏览，再决定是否注册”横幅已移除，账户入口仍固定在右上角。上混面板提供自动、多声道 LPCM、Dolby Digital Plus、DTS Core 和 AC-3 五档方案；自动模式按 `LPCM → Dolby Digital Plus → DTS Core → AC-3` 选择，手动锁定不可用格式时不会静默回退。Windows 压缩源码要求选择不同的 48 kHz loopback 源，首版只支持纯上混。
- `PageBackButton.vue` 统一所有非首页页面的左下角返回入口；向导第一页显示“返回首页”，其余步骤显示“上一步”，登录、账户和完成页复用同一组件。
- `buttonFeedback.ts` 通过事件委托为全部桌面按钮提供按压缩放、亮度变化和低音量双音反馈；手机控制台同步实现相同反馈，减少动态效果模式只保留颜色反馈。
- Rust 平台能力表统一隔离 Windows/macOS 文案、按钮和后端能力，不再用浏览器 UA 决定生产功能。
- CPAL 枚举 Windows 输出设备，UI 选择结果会传入每次扫频。
- Windows 输出设备使用 MMDevice endpoint GUID 稳定标识，并显示采样率、声道数和 APO 状态。
- Windows 额外读取 endpoint form factor、共享模式扬声器掩码和位置；HDMI/DisplayPort 会明确标记，UI 不把驱动回报的声道数表述为已识别实体音箱。
- HDMI 电视可能透传 DD+/AC-3/DTS/Atmos 压缩码流，但系统若只协商双声道 PCM，应用不能直接写入第 3–6 声道。日常上混与逐声道测量已在 UI 中明确拆开：端点公开 4/6 声道时首页优先走无损 LPCM，双声道 HDMI 再按能力走压缩源码；测量向导仍要求 4/6 声道 PCM。macOS 自动探测 encoded physical format；Windows 用 Endpoint GUID 打开 `IAudioClient`，分别探测 DD+/Dolby Digital/DTS IEC 61937 独占格式，驱动未报告支持时不会仅凭 HDMI 名称启用方案。
- 桌面生成 5 秒、20 Hz–20 kHz ESS；立体声播放左右声道，4.0 按 `FL/FR/RL/RR` 播放四个离散声道，5.1 按 `L/R/C/LFE/SL/SR` 播放六个离散声道。
- 输出设备断开、流错误或超时会终止扫频，不再无限等待。
- 七个三维空间位置；2.0/2.1 共 14 个后端记录，4.0 共 28 个，5.1 共 42 个。点位的 `x/y/z` 偏移与权重随会话持久化，旧清单缺少点位字段时恢复为原五点。
- 听音用途分为“固定听音位”和“全屋背景音乐”。全屋模式跳过甜点位摆位检查，每声道播放 12 秒确定性粉红噪声，用户在常用区域从头部到腰部缓慢移动手机。
- 全屋模式使用 Hann 窗、50% overlap 的 Welch 功率谱平均，并减去同源粉红噪声参考频谱；稳定环境噪声仍先做保相位抑制。该模式没有固定相位参考，后端强制只生成 PEQ。
- 固定听音位新增独立距离补偿环节：一次连续录音内完成三轮“左前置锚点 → 各被测声道 → 左前置锚点”，避免为每个声道重启音频流所引入的随机启动延迟。
- 多个左前置锚点拟合 `录音采样位置 = 固定启动偏移 + 时钟比例 × 输出时间`；只使用拟合残差计算各音箱相对到达时间，不把手机与电脑的原始时钟偏移当作绝对距离。
- 距离结果以三轮中值计算，对较近声道增加 Delay 以对齐最晚到达声道；单声道三轮离散度超过 `0.75 ms` 或拟合漂移异常时拒绝结果。5.1 LFE 不参与几何距离测量，继续交给功放 bass management。
- 手机 PCM 与桌面命令经有序 WebRTC DataChannel 传输。
- 配对成功后 Mac 显示实时 PCM 波形、RMS、峰值、采样率和信号状态。
- 正式测量前新增 3 秒环境声录制步骤；后端保存噪声摘要并以噪声功率谱抑制后续录音中的稳定背景噪声。
- 主听音位音量步骤现在是手机相对校准：复用上一步 3 秒环境声作为当前手机/增益链路的底噪基线，通过阈值为 RMS `-48` 至 `-10 dBFS`、峰值低于 `-1 dBFS`、相对底噪至少 `10 dB`。专用粉噪不再沿用空间测量的峰值归一化，而是目标 `-18 dBFS RMS` 并限制在 `-6 dBFS peak`；当前确定性信号实测约 `-18.7 dBFS RMS`，接近正式 ESS 的平均能量，减少切换节目时的响度突变。
- 音量校准页将 `45–55 dBA` 作为外部声级计下的桌面短距离聆听参考，不把手机 dBFS 冒充绝对声压级；位置提示与结果复用同一区域，按钮位于右侧，3D 模型与紧凑波形并排显示。
- 正式 5 秒 ESS、低音炮辅助 ESS、距离短探测和全屋空间扫描粉红噪声继续使用约 `-14 dBFS`（数字峰值 `0.2`）的安全参考；只有 3 秒音量测试粉噪使用上述 RMS 节目参考。所有录音仍由手机端峰值低于 `-1 dBFS` 和相对底噪至少 `10 dB` 共同保护，这些数字都不是绝对声压级校准。
- 摆位检查改为左右独立 ESS 测量；当前通过阈值为 200 Hz–4 kHz 平均电平差不超过 `3 dB`、归一化频响形状差不超过 `5.5 dB`，并预览只衰减较响一侧的软件配平建议。正式生成校正时按主位 200–1000 Hz 重新计算，`0.5 dB` 以下不处理，最大衰减 `6 dB`。
- `SpeakerLayout3D.vue` 使用 Three.js 程序化构建 2.0、2.1、4.0、5.1 音响布局；支持拖动视角、方位角/内倾角提示。场景提高环境光、基础材质亮度和轮廓对比；当前发声音箱除柜体/单元/地面光环外，还显示 `depthTest=false`、始终朝向镜头的定位环，不旋转到正面也能看到。
- 音响选择页改为左侧紧凑类型列表、右侧空间布局模型；输出设备和附加功能在下方并排显示，减少 900×750 窗口中的纵向滚动。
- 手机连接页的长配对 URL 改为多行换行，桌面卡片和手机网页均限制横向溢出，不再依赖底部滚动条。
- USB 测量麦准备界面已接入 CPAL 输入设备枚举，以及 `.cal`、`.txt`、`.csv` 文件导入；Rust 解析器限制 2 MB/20000 点、校验频率与增益，并支持 REW 风格 `Sens Factor`。
- 麦克风校准增益会按对数频率插值并加入测量响应；USB 实时 PCM 采集尚未接入，因此 USB 模式仍不会开放下一步。
- 模拟 2.1 仍不能把低音炮作为独立输出声道寻址，但已增加专用整合步骤：先要求分频/音量回到中点、相位为 0°，再关闭低音炮测量左右音箱下潜，以相同双声道 ESS 比较相位 0°/180°；按建议实际调整硬件后必须完整复测三轮，最后恢复并确认最终相位和音量，才进入后续校正。固定听音位顺序为音量 → 摆位 → 距离 → 低音炮 → 正式测量，全屋模式保持低音炮在测量前。
- 每轮 2.1 的三次辅助录音复用环境噪声抑制和麦克风校准，但不写入正式七点测量记录；只允许在首轮尚未开始时跳过。固定听音位当前路由为“音量 → 摆位 → 距离 → 低音炮 → 七点三维测量”，避免摆位变化使低音炮整合结果失效；全屋模式仍在正式扫描前完成低音炮整合，后续应改用区域低频平均，不以单一主位代表全屋。
- 所有向导页面的总步骤、当前步骤和返回路由已集中到 `src/models/workflow.ts`，2.0/4.0/5.1 保持原流程，2.1 自动增加一个步骤。
- 4.0/5.1 只在输出设备当前混音格式精确报告四/六个声道时开放；已实现 28/42 次采集、逐声道 PEQ/FIR 和 Equalizer APO 通道映射。APO 使用数字通道 `1–4`/`1–6`，避免驱动将后置/侧环绕名称解释不一致时错绑；应用时后端再次检查方案与端点声道数一致，设备实际声道顺序和 bass management 仍需实机验证。
- 正式连接手机前新增自动声道核对：逐声道播放三段安全短音、3D 高亮预期音箱并要求用户逐个确认；越界通道直接报错，不再静默映射到最后一个声道。
- 校正应用后可执行真实复测。固定听音位逐声道重放 ESS，全屋模式逐声道重新移动扫描；后端将新录音与主听音位原始记录按同一频率网格和目标曲线计算 RMS 误差，明确显示真实改善或变差。复测必须调用 `play_verification_sweep` / `play_verification_room_scan_signal`，正式测量使用的未校正命令不能复用。
- 测量会话按账户保存到 `app_data_dir/measurements/`。清单和结果原子替换，应用重启后恢复有效声道、环境画像、距离结果和失败清单。
- 环境声、辅助测量、距离、正式测量、全屋扫描和校正后验证均先写入单声道 Float32 WAV；分析失败保留原始文件。正式测量失败会移除旧结果并阻止生成校正，UI 可只重测该声道。
- macOS 原生桥使用 `CATapMutedWhenTapped`、排除本应用输出的 Process Tap、预分配 SPSC 环形缓冲和 AUHAL 物理输出。macOS 14/15 使用带物理输出时钟的 Aggregate Device，macOS 26 优先使用 Tap-only Aggregate；Rust 实时链提供逐声道 Biquad、分区 FIR、Delay、预衰减、等响度旁路和 4.0/5.1 上混。由于 Tap 排除当前进程，复测信号不能依赖系统 Tap 处理；`render_verification_channel` 会在应用内复用相同 `ChannelProcessor` 离线渲染 PEQ/FIR/Delay，再按所有声道共同峰值归一到安全数字峰值后直出，Windows 则继续由 APO 处理未渲染信号。
- macOS 包含 `NSAudioCaptureUsageDescription`、`NSMicrophoneUsageDescription` 和 Hardened Runtime 音频输入 entitlement；首次应用必须由用户授予系统权限。
- Windows 外观按 Metro 原则使用 Segoe UI、排版优先、平面信息块、Windows 蓝和快速动效；平台选择器保证 macOS 保留现有外观。
- `AcousticResultChart.vue` 提供频率响应和时间衰减双视图；瀑布图由主听音位保存的 0.5 秒脉冲响应计算 16 个时间切片，不使用随机或装饰数据。
- 结果图支持非 LFE 汇总和六个声道独立查看；LFE 使用 40–100 Hz 参考，并限制在 20–160 Hz 校正。
- `measurementSummary.ts` 将每个位置按 300–1000 Hz 归一化，再汇总低/中/高频和 200 Hz–8 kHz 跨位置差异；这些文字只作为听感假设。测量页每完成一个位置就在顶部加入一条真实曲线，并同步更新主位加权空间平均；完成后保留该图并显示总结。完成页不再折叠主要模块，按概览、32 段 EQ、预测/实测图、上混、方案保存和真实复测连续滚动，并用 `CalibrationResult.session_id` 阻止历史方案读取无关测量会话。
- `GraphicEqualizer.vue` 使用 32 个 1/3 倍频程附近频点同时显示基础校正和用户偏移；用户层限制每段 `±6 dB`、Q `4.32`，只叠加到非 LFE 声道。PEQ 模式按合并后整段响应重新计算 Preamp，FIR 模式在原 FIR 余量上追加用户提升余量，防止自定义音色导致削波。
- `CalibrationResult.level_trim_channels_db` 保存逐声道宽带配平。当前只比较左右前置主位 200–1000 Hz 参考电平，使用 `0.5 dB` 死区，只衰减较响侧且最大 `6 dB`；Windows 写入声道作用域 `Preamp`，macOS/encoded capture 在逐声道滤波前乘增益。A/B 旁路不应用配平，以便与原始左右差异比较。旧方案缺少字段时按全零兼容。
- `AcousticResultChart.vue` 在收到复测结果后提供“设计预测 / 真实复测”切换；真实视图按声道叠加主位校正前、目标和实际校正后曲线。`VerificationChannelResult` 额外返回校正前后的 200–1000 Hz 未归一化参考电平，以及 100–300 Hz、300 Hz–2 kHz 两段 RMS 误差；复测面板用前者显示左右前置真实电平差，用后两者直接检查中低频和中频保护，不能把左右全频 RMS 误差直接解释为偏响。
- 音响本体高低音旋钮先在音量页归中。创建新测量会话或按曲线页建议调整硬件时，后端会调用 `SystemEqBackend.prepare_measurement`：Windows 写入不含 Preamp 的 0 dB APO 旁路，macOS 停止旧 Process Tap。随后 `clear_formal_measurements` 原子清除恢复清单中的正式结果和失败记录；2.1 还会返回低音炮步骤重新整合，防止重启后混入调整前数据。
- ESS `MeasurementResult.residual_db` 是截断脉冲响应线性重建与录音的残差估计，前端标记为“失真 + 噪声残差估计”，不能当作实验室 THD；全屋移动粉红噪声结果为 `null`。校正后验证会返回 `before_residual_db` / `verified_residual_db`，越低表示残差更小。
- PEQ 已从“独立计算所有候选后一次性叠加”改为迭代设计：每次加入滤波器后重算当前响应，并只接受能继续降低全校正频段 RMS 残差的候选，降低相邻中低频滤波器叠加后过度削弱 100–2000 Hz 的风险。
- 手机麦克风 MediaStream 在校准会话中持续打开，用于实时电平并避免 iOS/Android 每个声道重复授权；系统麦克风指示灯不等于当前 PCM 正在计入测量。手机页明确显示“录音 / 收尾 / 分析 / 待命”。停止录音时先刷新 AudioWorklet 尾帧、同步切换为“本段录音已结束”，再发送 `measurement-stopped`；桌面只有收到相同 `captureId` 的确认后才提交分析，并立即发布“录音已结束 · 正在分析”阶段，防止状态误导和左右串音。
- 反卷积包含扫频后 0.5 秒尾响。
- 专业版支持最多 50 个命名方案；方案保存 endpoint GUID/名称、听音用途、逐声道距离 Delay、电平配平、PEQ/FIR、32 段用户 EQ、上混参数和时间戳。同名保存更新原方案，旧 schema 1 JSON 缺少 `user_eq` 或电平配平时分别按空数组/全零兼容。首页可按输出设备选择并启用方案，完整系数的读取与应用仍由后端要求专业授权。

### 2.2 HTTPS + WebRTC

- `mobile-web/index.html`：
  - 强制安全上下文。
  - `getUserMedia` 关闭回声消除、降噪和自动增益。
  - AudioWorklet 采集 Float32 PCM。
  - 10 秒麦克风启动超时。
  - 真实输入电平和测量点位。
  - `start-monitor` / `stop-monitor` 支持非测量阶段的桌面实时波形调试。
  - 显示环境底噪或测试信号的 dBFS 余量判断，不将未校准手机读数表述为绝对 dBA。
  - 显示音量、摆位、距离补偿、固定七点三维位置和全屋移动提示，可远程开始、继续和返回测试。
  - 远程动作携带工作流修订号；桌面只接受当前页面声明的受限动作，拒绝旧页面延迟消息。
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
- 手机 Worker 已部署到 `https://mobile.samluo.top`，当前版本
  `488afef1-d7c1-4840-bd8f-d20525bb174a`；原
  `workers.dev` 地址只保留为 Cloudflare 部署底层入口：
  - HTTPS 静态页返回 200。
  - Durable Object 配对 PUT/GET 冒烟测试通过。
  - `0.2.0` 新手机控制台已通过 Worker dry-run，但当前环境缺少 `CLOUDFLARE_API_TOKEN`，线上仍是旧录音页，尚未部署本轮静态资源。
- 应用已内置局域网 HTTP/HTTPS 服务，不再依赖 `scripts/local-signaling.mjs` 或固定 IP 构建：
  - 启动时自动检测私有 IPv4，默认尝试 `8765/8443`，冲突时回退到动态端口。
  - Rust 原生生成并持久化本地 CA，按当前 IP 签发一年期服务器证书；连接页可切换 CA 与配对二维码。
  - 桌面只通过 HTTP 回环地址访问配对 API；LAN 普通 HTTP API 返回 `403`，手机使用同源 HTTPS。
  - 本地模式不使用 STUN，offer/answer 与 PCM 均不经过云端。
- 桌面连接页支持“公网域名 / 局域网直连”切换：公网模式使用
  `mobile.samluo.top` 且无需安装本地 CA；公网不可达时切回内置 LAN。两种模式的
  PCM 都走 WebRTC DataChannel。
- 本机双浏览器验证结果：
  - OPTIONS、PUT offer、GET offer、PUT answer 成功。
  - DataChannel 成功打开。
  - 桌面状态正确变为“已连接，请在手机上允许麦克风”。
  - 自动化浏览器的系统 `getUserMedia` 挂起，未完成硬件 PCM 验收。

### 2.3 Rust DSP

生产运行时位于 `crates/dsp-core/`，不依赖 Python：

- ESS 生成、FFT 相关定位和正则化反卷积。
- Hann STFT 环境噪声功率谱估计、Wiener 风格保相位增益、最低增益保护和 50% overlap-add。
- 384 个对数频率点、七点线性幅值加权平均；主位权重 `30%`，其余六点共享 `70%`。
- 生成校正前计算归一化响应的跨位置标准差：不稳定频段按频率相关阈值压低提升和削减，局部深窄零点禁止提升。当前仍未计算复数相干性，阈值需用真实房间数据继续调优。
- Harman、B&K、Flat 目标曲线。
- PEQ 设计及完整级联峰值预衰减。
- 混合相位 FIR：
  - 直接构造幅度和群延迟校正复频谱。
  - 施罗德频率 300–600 Hz 使用 smoothstep 过渡。
  - 深零点按频率相关可靠度抑制提升。
  - 64–150 ms FIR，默认 15 ms 预延迟。
  - 单频提升不超过 `+6 dB`。
- 总预衰减限制为 `-3` 至 `-6 dB`。
- `upmix.rs` 提供原创 Rust 流式 2.0→4.0/5.1 上混核心：
  - 2048 点 sqrt-Hann STFT、50% overlap-add。
  - 按频点估计左右相关度、能量平衡，并对 steering 使用不同 attack/release 平滑。
  - 同相且居中的信息提取到 C，低相关/反相信息分配到 SL/SR；不添加人工混响或延迟。
  - FL/FR 扣除 ITU 回落所需的 C/环绕贡献，使 `FL + 0.707C + 0.707SL` 与右声道对应公式能重建带统一安全增益的原立体声。
  - LFE 默认关闭，可选八阶频率权重的保守低频输出；Music/Cinema/Ambient 三个预设可调。
  - 「码率提升（高频修复）」默认关闭，开关保存在 `UpmixConfig.hf_restore_enabled`（旧配置缺少该字段按 `false` 兼容）。主路径为自训的 north-star 风格神经网络模型 `models/north-star-hf-44k.onnx`（`crates/dsp-core/src/hf_neural.rs`，ONNX Runtime 静态链接，44.1 kHz、62.5 ms 窗 50% 重叠相加；实时路径用固定延迟异步队列，`NeuralHfStream::delay_frames()`，VST/APO 首次推送时 `bypass_queue` 多垫 `neural_delay` 帧）：上混前对立体声输入预测并补回低码率音源缺失的高频，VST 从 DLL 同目录加载模型，APO 方案写入时把模型复制到 `tuning-expert` 目录，内置路径（预览/Windows 编码输出/macOS Process Tap）用 `dsp_core::set_default_model_path` 注册的 `models/` 资源。模型缺失、加载失败或推理失败时回退到移植自 paradoxfist-audio-player 的 HF Restore 谐波激励（MIT，见 `THIRD_PARTY_NOTICES.md`：在 `StereoUpmixer::process_interleaved_into` 上混前合成偶/奇次谐波，固定 Standard 强度、关闭 `auto_lossy_only`）。关闭时走原路径逐位一致；VST2 增加第 6 个参数 `HF`，APO 的 `VSTPlugin:` 行追加 `HF 0/1`。
  - `crates/upmix-vst-common` 复用实时处理；`upmix-vst`/`upmix-vst40` 分别输出 6×6 与 4×4 VST2，安装包按方案声道数选择资源。
  - macOS `RealtimeUpmixRouter` 在 Process Tap 回调内复用同一 `StereoUpmixer`，预分配最大回调、FFT 残留和干湿延迟队列，再把 4/6 声道结果送入逐声道校正。
  - 4.0 将 C 的 ITU 回落贡献重新并入 FL/FR，形成前方虚拟中心；SL/SR 映射到第三、第四声道，不生成中置或 LFE。
  - Windows 插件和 macOS Process Tap 都为干湿链路提供相同 2048 样本缓冲；辅助声道检测到能量后保持两秒原生多声道旁路。
  - Music/Cinema/Ambient 三个预设按中心稳定度与环境分离强度设计，不堆叠大量近似预设。
  - 独立 Rust VST host 已验证 Windows 4×4/6×6；Tauri 测试已验证 macOS 5.1 中置信号、中置路由、4.0 反相信号后环绕路由和原生辅助声道旁路。
  - macOS 上混要求 Core Audio 目标设备已经暴露精确 4/6 声道；软件不会把物理立体声设备伪装成多声道。真实 HDMI/USB endpoint 仍待验收。
- `distance.rs` 提供固定听音位距离分析：
  - 90 ms、500–8000 Hz 短 ESS 按真实输出声道交错渲染，5.1 排除 LFE。
  - 首尾锚点最小二乘拟合固定偏移和采样时钟斜率，支持在连续录音中消除网络/启动偏移与采样率漂移。
  - 只报告相对左前置的距离差和实际应用延迟，不声称获得手机到音箱的绝对距离。
  - 合成测试覆盖固定启动偏移、800 ppm 时钟漂移、不同声学延迟和 7 ms 早期反射。
- Equalizer APO 配置按数字声道输出 `Delay: x.xxx ms`；延迟数组按真实 output channel 保存，5.1 LFE 固定为零。

关键修复：

1. 原代码群延迟单位缺少采样率换算。
2. 原反卷积截取方式导致直通系统约 34 dB 误差。
3. 原 300 Hz 硬切换产生约 3.8 dB/bin 不连续，有限长 FIR 群延迟恶化。
4. 改为 300–600 Hz 连续权重后，合成测试群延迟标准差约从 `0.169 ms` 降到 `0.085 ms`。
5. 混合模式不再叠加“全量 PEQ + 全量 FIR”，避免重复校正。
6. FIR 幅度基于七点三维加权相对误差，主位各声道 IR 只承担相位信息，避免把手机麦克风绝对灵敏度当成房间误差。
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
- 立体声使用 `Channel: L/R`；4.0/5.1 使用数字 `Channel: 1–4`/`1–6`，配置末尾恢复 `Channel: all`。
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
src-tauri/target/release/bundle/nsis/调音专家_0.2.0_x64-test-setup.exe
```

当前源码开发构建 SHA-256：

```text
tuning-expert.exe
F3CED201B71081D83E0B1ECA64AF1A9AF8D1FC0BA34B3AC5BE05C66483E759EE

调音专家_0.2.0_x64-test-setup.exe
A7065FA6D68E0721F942B1C1A4D4D7C975F74B5C9145266037E5C9257EB2C7C1

tuning_expert_upmix.dll（6×6）
931F8F34AA85ED20ECA17A58BC486D47BBCA1919D41F9EDF8988BE7EF1233643

tuning_expert_upmix_40.dll（4×4）
9A6CEE212CE2621E7990D75C85C32514E8F15B7FF452F993F4834896375AA21B
```

该构建使用 `--no-sign --features test-entitlement` 完成本地 release/NSIS 打包，安装包大小为 `4,845,801` 字节，未做 Authenticode 或 Updater 签名。`test-entitlement` 会在 Rust 后端直接开放 Pro 并在账户页显示“全功能测试构建”，只允许用于本地实机验证。打包内容包含最新 `mobile-web/index.html`、内置 LAN HTTPS 服务、`mobile.samluo.top` / `api.samluo.top` 默认入口，以及 `plugins/tuning-expert-upmix-40.dll` 和 `plugins/tuning-expert-upmix-51.dll`。生产发布前必须移除测试特性，配置许可证公钥、代码签名证书和 `TAURI_SIGNING_PRIVATE_KEY` 后重新构建并重算哈希。

### 2.6 账户与授权

- 新增登录、注册、退出、游客会话、配对授权接收和账户状态命令。
- 邮箱登录/注册是主入口；第三方登录按钮收进“暂未开放”区域，Worker 对应能力保持 `false`。
- 已移除全局登录路由守卫，未登录用户可浏览首页、设备与声道页面。
- 手机配对后先显示邮箱登录/注册和游客选择；Worker 令牌与许可证只经本次 WebRTC DataChannel 发送给桌面，Rust 验签后持久化，随后才开放麦克风按钮。
- 免费账户可调用测量和低延迟 PEQ 预览。
- 免费账户只收到频响和预测曲线，不返回或缓存可保存的 PEQ/FIR 系数。
- 混合相位生成、APO 应用、A/B 和托盘开关由 Rust 后端强制要求专业许可证。
- 专业版多命名 profile store 已实现，使用独立 JSON、临时文件替换、UUID 和 active profile 标记；删除本地方案不要求专业授权。
- 本地许可证使用 Ed25519 验签，篡改或离线过期会被拒绝。
- 账户页改为人工核款说明，不显示占位二维码；用户付款备注注册邮箱，管理员核对后执行 `npm run grant-pro`。
- 授权 Worker 使用 D1 保存用户、会话和订单。
- 微信使用 API v3 Native Pay；支付宝使用当面付预下单和订单查询。
- 所有 debug 构建默认启用本地 Pro 测试授权，可通过 `TUNING_EXPERT_DEV_AUTH=free` 覆盖为免费版。Windows 测试 Release 显式使用 Cargo `test-entitlement` 特性开放全部功能；不带该特性的普通 Release 仍必须通过真实 Ed25519 许可证。
- 授权 Worker 已部署到 `https://api.samluo.top`；`workers.dev` 地址仅保留为底层服务地址。
- D1 位于 APAC，`0001`–`0004` 迁移、Ed25519/会话 Secret、Owner 专业版账户、邮箱登录、人工会员审计和许可证验签冒烟测试已完成。
- `/v1/auth/config` 当前返回邮箱登录 `true`，微信、支付宝、QQ 登录均为 `false`；只有对应 Worker Secrets 完整配置后，桌面按钮才会启用。
- Cloudflare Web Crypto 的 PBKDF2 单次上限为 100,000，代码已按该平台限制修正；正式商用前仍需评估专用身份服务。

### 2.7 macOS 构建基线

- 已在 Apple Silicon、macOS 15.7.7 上完成 Tauri arm64 debug `.app` 构建和启动。
- 已在“外置耳机”目标设备上完成签名应用 Process Tap smoke：IOProc 收到非零 Float32 PCM，`say -a` 定向音频经 -12 dB 实时链和 AUHAL 正常回放，应用退出后原始定向输出立即恢复。
- 已在 `LG TV SSCR2` 完成签名应用 Process Tap + HDMI hog mode 共存 smoke：3 秒 AC-3 独占阶段 callback 增量 102、非静音 callback 增量 11、最大停顿 208 ms，结束后 PCM physical format 与 hog mode 均恢复。
- 2026-07-29 再次只读探测 `LG TV SSCR2`：当前格式为 48 kHz 双声道 PCM，同时公开 48 kHz `cac3`（6,144 bytes/1,536 frames）候选；产品能力返回 AC-3/DTS Core transport `true`、`safe_to_stream=true`。该结果允许首页源码上混，不会解锁需要逐声道寻址的测量向导。
- bundle 与 Mach-O 最低系统版本均已锁定为 macOS 14.2。
- 本地 ad-hoc 深度签名校验通过；Developer ID 签名与公证尚未配置。
- debug 实测 `.app` 已嵌入真实手机 Worker URL；release 基线已嵌入授权 Worker、公钥和手机 Worker，且确认不含 debug 授权。
- 合并远端自有域名配置后已生成 ad-hoc 深度签名 debug DMG：
  `src-tauri/target/debug/bundle/dmg/调音专家_0.2.0_aarch64.dmg`，
  SHA-256 `62efc5bff3b638a991c15398464d373ea8f8568d6650f1912f54f6ec4478687d`；bundle 深度签名和音频输入 entitlement 校验通过，尚未 Developer ID 签名或公证。
- 当前 Vue 生产构建通过；macOS Tauri 53 项测试通过，2 项真实 HDMI live 测试保持 ignored，必须低音量人工执行。此前 `dsp-core` 16 项、`encoded-audio` 17 项和严格 Clippy 也已通过。
- 手机扫码本地 HTTPS 页面已可用；真实音响的环境声、音量、摆位、14 次立体声及 42 次 5.1 测量仍需人工执行验收。
- macOS 系统 EQ 已启用 Process Tap 能力表和应用/A-B 按钮；首次应用需要用户授予麦克风及系统音频录制权限。
- Tauri Updater 已启用强制签名校验、启动静默检查、手动检查、下载进度和重启；正式 GitHub Release 仍需 Developer ID、公证及 Actions Secrets。
- 首轮实机范围、构建脚本和通过标准见 `docs/MACOS_FIRST_DEVICE_TEST.md`。

## 3. 当前架构

```text
Phone HTTPS page / Flutter
  -> Embedded LAN HTTPS or Cloudflare Worker (offer/answer only)
  -> WebRTC DataChannel (control + Float32 PCM)
  -> Vue measurement workflow
  -> Tauri commands
  -> CalibrationSession
  -> dsp-core
  -> Equalizer APO / macOS Process Tap + AUHAL
```

主要文件：

```text
src/services/backend.ts              Tauri 命令类型
src/services/webrtc.ts               桌面 WebRTC Peer
src/components/AudioWaveform.vue     PCM 波形与电平诊断
src/components/SpeakerLayout3D.vue   2.0/2.1/4.0/5.1 程序化 3D 布局与声道高亮
src/components/AcousticResultChart.vue 频响对比与脉冲响应衰减瀑布图
src/components/VerificationPanel.vue 校正后真实复测
src/models/measurementSummary.ts       低/中/高频与跨位置差异摘要
src/models/speakerLayouts.ts          布局、角度和输出声道元数据
src/models/workflow.ts                固定/全屋与 2.1 动态步骤、前进和返回路由
src/views/AmbientNoise.vue           环境声录制与噪声摘要
src/views/LevelCalibration.vue       主听音位录音余量校准
src/views/SubwooferCalibration.vue   模拟 2.1 分频、相位和音量两轮实测
src/views/ChannelVerification.vue    逐声道物理映射确认
src/views/PlacementGuide.vue         左右声道自动摆位检查
src/views/Measure.vue                布局驱动的 2/6 声道采集编排
src/views/Welcome.vue                输出设备/方案/开关为主的日常调音控制台
src/components/UpmixControlPanel.vue LPCM/DD+/AC-3/DTS 策略、启停、预填充和故障状态
src/components/GraphicEqualizer.vue  自动校正 + 用户音色的 32 段 EQ
src/services/appUpdater.ts           GitHub Releases 自动更新
src-tauri/src/auth.rs                桌面账户与离线许可证
src-tauri/src/audio_output.rs        CPAL 输出
src-tauri/src/microphone.rs          CPAL 输入枚举与麦克风校准文件解析
src-tauri/src/calibration.rs         环境噪声、14/42 次测量和逐声道校正
src-tauri/src/profile_store.rs       命名方案 JSON、active 标记、设备绑定和用户 EQ
src-tauri/src/system_eq.rs           平台 EQ 接口与 APO
src-tauri/src/local_pairing.rs       内置 LAN HTTP/HTTPS、CA 与配对记录
src-tauri/src/macos_process_tap.rs   Rust 实时 DSP 与 macOS 后端状态
src-tauri/native/macos_process_tap.mm Process Tap、Aggregate、环形缓冲与 AUHAL
crates/dsp-core/src/measurement.rs   ESS 与反卷积
crates/dsp-core/src/peq.rs           PEQ
crates/dsp-core/src/fir.rs           混合相位 FIR
crates/dsp-core/src/upmix.rs         流式 2.0→4.0/5.1 中心/环境上混
crates/encoded-audio/                DD+/AC-3/DTS Core FFmpeg 原型、帧解析与 IEC 61937 自检
crates/upmix-vst-common/             共享 VST2 实时处理适配层
crates/upmix-vst/                    Equalizer APO 6 入 6 出 VST2 与 host smoke
crates/upmix-vst40/                  Equalizer APO 4 入 4 出 VST2
docs/REALTIME_DTS_ENCODING_DESIGN.md DTS Core、IEC 61937、独占输出与虚拟设备设计
mobile-web/index.html                手机测量、提示与远程控制网页
cloudflare/signaling/src/index.ts    信令 Worker
cloudflare/auth/src/index.ts         扫码授权、许可证与微信/支付宝订单
src-tauri/src/measurement_store.rs   会话恢复、原始 WAV、失败声道清单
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
get_platform_capabilities
get_output_devices
get_input_devices
import_microphone_calibration(fileName, contents)
play_level_calibration_signal(deviceId)
play_channel_verification_signal(channel, deviceId)
play_subwoofer_test_signal(deviceId)
submit_auxiliary_measurement_recording(sampleRate, samples)
estimate_subwoofer_crossover_hz(baseline)
analyze_subwoofer_integration(baseline, phaseZero, phaseInverted)
get_auth_status
login
register
logout
create_payment_order
check_payment_order
create_measurement_session(channelLayout, listeningMode, microphoneCalibration)
clear_formal_measurements
play_room_scan_signal(channel, durationSeconds, deviceId)
submit_room_scan_recording(channelIndex, sampleRate, samples)
submit_ambient_recording(sampleRate, samples)
play_measurement_sweep(channel, deviceId)
play_verification_sweep(channel, deviceId)
play_verification_room_scan_signal(channel, durationSeconds, deviceId)
submit_measurement_recording(point, sampleRate, samples)
submit_verification_recording(channelIndex, sampleRate, samples)
generate_correction(request)
get_eq_status(outputDeviceId)
apply_correction(profileName, outputDeviceId)
list_saved_profiles
save_current_profile(request)
load_saved_profile(profileId)
apply_saved_profile(profileId)
delete_saved_profile(profileId)
preview_upmix(config, stereoSamples)
set_correction_enabled(enabled)
open_apo_device_selector
```

测量 key：

```text
立体声位置 1：左 1，右 2
立体声位置 2：左 3，右 4
...
立体声位置 5：左 9，右 10

4.0 位置 N：key = (N - 1) * 4 + 声道索引 + 1
声道索引：0 FL、1 FR、2 RL、3 RR

5.1 位置 N：key = (N - 1) * 6 + 声道索引 + 1
声道索引：0 L、1 R、2 C、3 LFE、4 SL、5 SR
```

## 6. 已执行验证

```text
Python DSP              5 passed
Rust dsp-core           16 passed
Rust encoded-audio      19 passed
Rust VST2 host smoke    passed (4x4/6x6 center, ambience, native bypass)
Tauri backend macOS     47 passed, 2 ignored live tests
Tauri backend Windows   50 passed; test-entitlement 51 passed
Windows-only APO        5 tests
Vue typecheck/build     passed, Vite 8.1.5
Auth Worker check       passed
Signaling Worker check  passed (typecheck + deploy dry-run)
Auth register/signature passed
Signaling production API passed
Root npm audit          0 vulnerabilities
Auth npm audit          0 vulnerabilities
Signaling npm audit     0 vulnerabilities
Rust format check       passed
Rust Clippy             passed
git diff --check        passed
Mobile Web syntax       passed
NSIS 0.2.0 build        generated, mobile page + 4x4/6x6 VST2 included
Local WebRTC signaling  DataChannel connected
Browser 3D/result UI     2.1/5.1 + 3D multi-point/response/waterfall passed
macOS debug DMG          generated, deep ad-hoc signature verified
```

2026-07-25 中频保护实测审计：

- 新迭代 PEQ 在当时五点数据上只生成左 9、右 6 个滤波器，替代旧版邻近候选一次性叠加；合成宽带中低频峰值测试确认 80 Hz–2 kHz 最低校正值高于 `-4 dB`，且校正后 RMS 更低。
- 首轮房间复测显示全频平均 `6.2 → 6.6 dB`。分段重算显示 300 Hz–2 kHz 左声道 `5.95 → 5.71 dB`、右声道 `6.54 → 7.20 dB`，100–300 Hz 两声道均恶化。
- 该轮录音不能作为算法验收：实际前后差值与设计 PEQ 响应的相关性为左 `-0.06`、右 `-0.21`。根因是 macOS Process Tap 为避免回授而排除本应用，旧复测错误调用 `play_measurement_sweep`，测试信号从未进入 PEQ/FIR。
- 已新增复测专用校正信号渲染和传递函数测试；单元测试中 1 kHz/4 kHz 实测增益差与设计 Biquad 偏差小于 `0.2 dB`，且峰值不超过 `SAFE_MEASUREMENT_PEAK`。真实手机房间复测仍待重新配对后执行。

关键命令：

```powershell
.\.venv\Scripts\python.exe -B -m pytest dsp\test_dsp_baseline.py -q -p no:cacheprovider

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
scripts\tauri-local.ps1 --bundles nsis --no-sign
```

Windows SDK NuGet 内容位于忽略目录 `.tooling/windows-sdk`。不要再放回 `node_modules`，否则 `npm install` 会清理它。

`bits-unit-test-gen` 要求的 `utree flush` 已尝试，但当前 Windows 环境没有 `C:\Users\Admin\.local\bin\utree`，无法执行；不影响仓库测试。

## 7. 尚未完成与风险

### P0

1. 手机扫码已可用；需要在真实音响上验收环境声画像、远程控制、实时波形、音量校准、自动摆位检查和完整 14/28/42 次测量。
2. macOS Process Tap/AUHAL 已在 macOS 15.7.7 完成非零 PCM、定向处理回放和退出恢复；等响度旁路与复测专用校正渲染由单元测试覆盖。修复后的真实手机 PEQ/FIR 复测、手动 A/B、长时间播放、输出设备断开和采样率变化仍待验收。
3. `samluo.top` 的公开购买页、真实收款码、价格、人工交付时效、退款政策和联系方式尚未接入；个人收款码的商业用途需先确认平台条款。
4. 邮箱账户仍缺邮箱验证、密码重置、验证码和登录速率限制；公开推广前必须补齐。
5. 需要在真实音响上应用 APO，验证左右 FIR、自动重载、无削波和 A/B 响度差。
6. Windows 实测机当前活动的 `AB13X USB Audio` 与 `Realtek(R) Audio` endpoint 均未启用 APO；诊断已能识别，仍需启用并重启后验收。
7. `0.2.0` 手机 Web 源码已完成，但线上 Worker 仍是旧页；需要配置 `CLOUDFLARE_API_TOKEN` 后执行 `cloudflare/signaling` 的 `npm run deploy`。

### P1

- Equalizer APO 安装器未捆绑。
- 命名方案库已保存校正结果和设备绑定，测量原始 PCM 已按会话归档；仍缺算法版本迁移和 endpoint 插拔后自动切换方案。
- Windows 4×4/6×6 VST2 与 macOS Process Tap 4.0/5.1 上混、原生多声道自动旁路和固定延迟队列已实现；仍需真实 HDMI/USB 验收 Spotify、浏览器、格式切换、声道顺序、CPU 占用和驱动异常恢复。
- Windows 双声道 HDMI 源码链已实现：CPAL 从用户选择的不同 48 kHz 输出端点做 WASAPI loopback，Rust 上混后进入常驻 DD+/AC-3/DTS 编码器，原生桥以独占 `IAudioClient` 写入 IEC 61937；启动前按 codec 探测驱动格式，停止和故障会释放独占。DD+ 使用 1024 kbps、48 kHz 5.1 编码和 192 kHz 载波，每个完整 1536-sample syncframe 对应 24576-byte burst。当前 Windows 源码只支持纯上混，不叠加 PEQ/FIR/Delay；开发机没有活动 HDMI，真实电视/功放锁定仍未验收。
- AC-3/DTS Phase 0B 已在 `LG TV SSCR2 -> 功放` 链路实测：AC-3 640 kbps 与 DTS Core 1411.2 kbps 均完成 60 秒独占 HDMI 输出，功放能稳定解码并产生不同方向的声音；每次停止后 PCM physical format 与 hog mode 都成功恢复。稳定签名应用下的 3 秒 Process Tap + HDMI hog mode 共存 smoke 已通过，外部 PCM 在独占阶段保持非静音捕获，最大 callback 停顿 208 ms。实时原型默认继续复用 Process Tap；精确 `FL/FR/C/LFE/SL/SR` 映射、直连 AVR、30 分钟运行及崩溃/热插拔/睡眠恢复仍未测试。DTS 1509.75 kbps 已通过本机 FFmpeg 编码和 IEC 61937 封装验证，但未实机播放。商业实现仍需要 Dolby 与 Xperi/DTS 书面授权。
- 压缩源码 Phase 1 工程链已贯通：`FfmpegPersistentEncoder` 在单次会话内保持一个 DD+/AC-3/DTS 进程，以独立 PCM submit 和 stdout 帧解析避免交叉背压。统一 `EncodedStreamingController` 按真实 ring 水位预填充 DD+/AC-3 2 burst、DTS 6 burst，8 秒超时后才允许切换 HDMI；每 20 ms 监控 PCM 丢帧、编码器、provider 与 pause bytes，连续欠载超过 100 ms 自动停止输出、恢复 PCM、停止 capture/encoder 并进入 `Faulted`。首页控制台已接入能力探测、安全确认、预填充、自动优先级和手动方案锁定；无校正方案时使用中性 5.1 上混 profile。单元测试覆盖三种编码的帧解析、IEC 61937、常驻编码预填充与 99/101 ms 欠载边界。尚缺 DD+ 真实接收器锁定、完整 controller 的连续硬件流、热插拔/睡眠/崩溃验收和获得授权的生产编码器；当前 FFmpeg/DCA 仍是 experimental/GPL 工程原型，不得随闭源商业包分发。
- 校正后真实验证测量已实现；true peak 仍未实现。
- USB 输入设备枚举和校准文件导入已完成；CPAL 实时输入流、USB 波形/采集编排、可独立寻址的 USB/多声道 2.1 低音炮校正和正式 ESS 反卷积的采样率漂移校正未完成。普通模拟 2.1 已通过手动切换电源/相位的三次整合测量覆盖。
- 2.1 固定听音位路由和两轮硬件验证已完成；全屋模式仍需要区域低频平均方案。
- 七点三维幅度使用主位加权平均，跨位置标准差与深窄零点保护已接入；仍需真实房间数据调优阈值，并增加复数相干性估计和“只给摆位建议”的诊断分支。
- 4.0/5.1 录音编排、各声道 FIR/PEQ 和 APO 映射已实现，但真实 HDMI/USB 输出的声道顺序、5.1 LFE bass management 和 28/42 次流程尚未验收。
- 距离补偿已通过合成时钟漂移和反射测试，但仍需真实手机/房间验证直接声峰识别、三轮重复性阈值和 APO 延迟听感。
- Updater 客户端和 draft release 工作流已实现；尚未配置 GitHub Actions 的 Developer ID、公证、授权服务和 Updater 私钥 Secrets。
- WebRTC 只有 STUN，没有 TURN；设计目标仍是同一局域网。
- Workers 已部署到 `mobile.samluo.top` / `api.samluo.top` Custom Domain，健康
  检查、TLS、静态页、CORS 和 Durable Object 配对 PUT/GET 已通过。免费全球网络不
  保证中国大陆各运营商稳定，仍需真实三网验收，内置 LAN 继续作为兜底。
- 当前本地 Worker、手机控制台和认证流程包含未部署更新，代码推送后仍需部署到上述 Custom Domain 并重跑线上冒烟。
- 第三方登录代码保留但明确不接入；恢复前需要域名备案、主体资质、平台审核和回调白名单。
- 邮箱入口仍缺邮箱验证、密码重置、验证码和登录速率限制。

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

`EqProfile`、Rust FIR、PEQ 和测量代码已接入 macOS：

1. Core Audio 名称解析为设备 UID，并读取实际采样率和输出声道数。
2. `AudioHardwareCreateProcessTap` 排除本应用输出，使用 `CATapMutedWhenTapped`。
3. macOS 14/15 使用物理输出设备提供 Aggregate 时钟，macOS 26 优先使用 Tap-only Aggregate；兼容拓扑从输入缓冲尾部提取 Tap 声道，避免把物理输入误当成系统音频。
4. Objective-C++ IOProc 将 Float32 PCM 交给 Rust 实时处理器。
5. 32768 帧预分配 SPSC 环形缓冲连接捕获线程与 AUHAL 输出线程。
6. Rust 提供逐声道 Biquad、256 样本分区 FIR、Delay、预衰减和等响度旁路。
7. 停止顺序先销毁 Tap 读端恢复原始系统音频，再停止 AUHAL。
8. 包内包含 Audio Capture/Microphone 用途文案和音频输入 entitlement。

已在 macOS 15.7.7 验证非零 PCM、定向 AUHAL 回放和退出恢复。尚需补强输出设备热插拔自动重建、欠载/溢出诊断、手动 A/B 与长时间硬件验收。详细方案见 `docs/MACOS_PRODUCT_TECH_DESIGN.md`。

## 9. 下一步建议顺序

1. 先用公开 4/6 声道的 HDMI/USB 端点验收自动模式确实选择多声道 LPCM，并确认手动 LPCM 不会回退到压缩源码。
2. 将功放音量调低，在真实 `PC -> TV -> eARC/ARC -> AVR` 链路依次手动测试 Dolby Digital Plus、DTS Core 和 AC-3，记录功放格式、是否失锁、停止恢复、主观方向变化和 `output_pause_bytes`；不要从测量向导启动，该向导仍要求离散 4/6 声道 PCM。
3. 三种压缩格式短测后分别执行 30 分钟 CPU、欠载、A/V 延迟、停止恢复测试，再测试热插拔和睡眠；同时验证自动模式在 DD+ 不可用时按 DTS Core、AC-3 顺序回退。
4. 手机重新配对当前 debug 包，用新的复测专用播放命令验证低延迟 PEQ；必须同时记录全频、100–300 Hz、300 Hz–2 kHz 和左右参考电平，再验证 FIR。
5. 用真实房间七点数据调优跨位置稳定性和深窄零点阈值，增加复数相干性估计；同时为全屋 2.1 设计区域低频平均。
6. 用真实手机完成环境声、音量校准、左右摆位和两轮低音炮验证，记录阈值是否适合不同手机。
7. 以真实 4.0/5.1 PCM 输出设备确认声道顺序、LFE bass management、独立距离补偿和 28/42 次测量；源码 HDMI 上混不能替代逐声道测量。
8. 从中国大陆移动、联通、电信网络验证 `mobile.samluo.top` /
   `api.samluo.top`，记录 DNS、TLS 和首屏耗时。
9. 配置 GitHub Actions 的 Updater、Developer ID、公证和生产服务 Secrets，发布首个带 `latest.json` 的 draft 并做升级测试。
10. 在临时 APO 配置验证通过后，再允许应用到 Windows 用户真实 endpoint，并验证 Windows VST2 的 Spotify/浏览器立体声、原生多声道旁路、参数重载和 CPU 占用。
11. 为 profile store 增加算法版本迁移和 endpoint 插拔监听，并补齐 Flutter 平台工程。

## 10. 不要回退的决策

- 不恢复局域网 HTTP + WebSocket 麦克风方案。
- 不恢复 JSON PCM 或 `ScriptProcessorNode`。
- 不恢复随机曲线、定时器模拟成功和虚构提升百分比。
- 不把 Python 放回桌面生产运行时。
- 不在混合模式重复应用全量 PEQ 与全量 FIR。
- 不用更响的旁路做 A/B。
- 不宣传“Dirac Live 级”。
- 不用简单声道复制冒充频域上混；Windows VST2 与 macOS Process Tap 都必须在检测到原生多声道内容时自动旁路。
- 全屋移动测量不生成 FIR 或相位校正。
- 不把未经锚点拟合的手机录音时间戳换算为绝对音箱距离；全屋模式和 LFE 不应用几何距离补偿。
- 不把听音位测量描述成音箱裸机校准，也不强制普通用户先做贴近单元的声学近场测量。
- 不使用手机贴近单元的一次扫频生成全频音箱校正；高级音箱本体表征必须使用校准 USB 测量麦并合并低频近场与带时间窗的中高频结果。
- 不用未校正的 `play_measurement_sweep` 或 `play_room_scan_signal` 执行校正后复测；macOS 应用自身输出不会经过排除当前进程的 Process Tap。
