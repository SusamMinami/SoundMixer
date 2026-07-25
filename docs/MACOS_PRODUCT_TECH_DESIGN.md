# 调音专家：项目审计与 macOS 产品技术设计

> 日期：2026-07-22
> 状态：设计基线；Windows 阶段已推进，最新实施状态以 `AI_HANDOFF.md` 为准
> 目标：把当前演示原型收敛为可测量、可验证、可在 macOS 系统级生效的音响校准产品

> 实施更新：本文第 2–3 节记录的是改造前审计。Vue/Tauri、Rust DSP、内置 LAN HTTPS、真实扫频、Windows APO、校正后复测和 macOS Process Tap + AUHAL 原生桥已实现；macOS 15.7.7 已验证签名应用非零 PCM、定向 AUHAL 回放和退出恢复，长时间播放与设备异常仍待验收。
>
> 2026-07-23：已新增 Mac 实时 PCM 波形、主听音位录音余量校准，以及基于左右 ESS 电平差和频响形状差的自动摆位检查。
>
> 2026-07-24：已新增环境噪声画像、2.0/2.1/5.1 程序化 3D 布局、六声道测量与逐声道校正、真实脉冲响应结果图和签名自动更新；5.1 实机声道顺序及 macOS 系统级校正仍未验收。

## 1. 结论摘要

当前仓库适合作为交互原型和算法试验场，但还不是“核心架构已完成”的可运行产品。主要原因是：

1. 桌面端测量、DSP 和系统 EQ 尚未连通，多个页面仍使用计时器和随机曲线模拟结果。
2. 手机网页链路目前无法可靠工作：WebSocket 地址缺少 `/ws`，局域网 HTTP 页面通常也无法获得麦克风权限。
3. Python DSP 中存在需要通过基准测试确认的实现错误，暂时不能宣传“Dirac Live 级”。
4. 前端当前无法生产构建，Rust 后端也存在 Tauri 1/2 API 混用风险。
5. Equalizer APO 只适用于 Windows，macOS 必须使用独立的 Core Audio 输出链路。

macOS 首发推荐：

- 最低系统：**macOS 14.2**
- 桌面壳：继续使用 **Tauri 2 + Vue 3**
- 系统级处理：使用 **Core Audio Process Tap + AUHAL/Core Audio 输出**
- DSP：生产链路迁移为无 Python 运行时依赖的 **Rust DSP Core**
- 手机测量：网页端改为 **HTTPS 页面 + WebRTC DataChannel + AudioWorklet**
- 高精度测量：优先支持 USB 校准麦克风，手机麦克风定位为消费级快速测量

该方案不需要安装虚拟音频驱动，但首次启用系统级校正时需要用户授予“系统音频录制”权限。

## 2. 当前项目成熟度

| 模块 | 当前状态 | 可复用程度 |
|---|---|---|
| Vue 向导 UI | 页面齐全，但大量模拟行为 | 中 |
| Tauri 后端 | HTTP/WebSocket 骨架，未接 DSP | 中低 |
| 手机网页 | 有采音和电平 UI，通信与安全上下文有阻断 | 中低 |
| Flutter App | 项目骨架 | 低 |
| 测量算法 | 有 ESS、反卷积和平均的初版 | 中低 |
| PEQ 设计 | 有基本 Biquad 设计 | 中 |
| 混合相位 FIR | 概念代码，未通过数值和声学验证 | 低 |
| Windows EQ | 只有配置文件生成器，未接桌面流程 | 中低 |
| macOS EQ | 尚无实现 | 无 |
| 测试与发布 | 无测试、无 CI、无锁文件 | 无 |

## 3. 优先修复项

### P0：阻断真实使用

#### 3.1 前端无法构建

- `src/App.vue` 在 `<script setup>` 中导出状态，Vue 编译器不允许这种写法。
- `package.json` 使用宽泛版本范围且没有 `package-lock.json`。
- 当前安装结果为 `vue-tsc 1.8.27 + TypeScript 5.9.3`，类型检查会直接崩溃。

建议：

- 把全局状态迁移到 `src/stores/tuning.ts`，使用 Pinia 或普通 composable。
- 固定依赖版本并提交 lockfile。
- 增加 `typecheck`、`lint`、`test`、`build` 四个独立 CI 步骤。

#### 3.2 测量和应用流程仍是模拟

- `src/views/ConnectPhone.vue` 三秒后自动标记手机已连接。
- `src/views/PlacementGuide.vue` 返回固定检测结果。
- `src/views/Measure.vue` 用定时器推进进度，并绘制随机频响。
- `src/views/CurveEdit.vue` 的 A/B 按钮没有切换真实音频。
- `src/views/Complete.vue` 直接提示“已应用到系统”，但没有调用后端。

建议：

- UI 只消费后端状态机事件，不自行模拟成功。
- 引入明确状态：`idle -> preparing -> measuring -> processing -> verifying -> applied -> failed`。
- 所有成功页面必须来源于可追踪的测量会话和应用结果。

#### 3.3 手机网页链路当前不可用

- `mobile-web/index.html` 连接 `ws://host:8765`，服务端实际路由是 `/ws`。
- `getUserMedia()` 需要 HTTPS 安全上下文；手机访问局域网 `http://192.168.x.x` 不属于 localhost 例外。
- 音频被编码为 JSON 整数数组，体积和 CPU 成本远高于二进制 PCM。
- `ScriptProcessorNode` 已过时，应替换为 `AudioWorklet`。

建议：

- 网页部署到 HTTPS 公网域名。
- 使用 Cloudflare Worker/Durable Object 仅做短期配对和 WebRTC 信令。
- 音频默认通过局域网 WebRTC DataChannel 点对点传输，不经过云端。
- 发送带序号、采样率、声道、帧数和 CRC 的二进制 PCM 帧。
- QR 码携带一次性会话 ID 和短期令牌，禁止匿名局域网客户端接入。

参考：

- [MDN getUserMedia](https://developer.mozilla.org/en-US/docs/Web/API/MediaDevices/getUserMedia)
- [MDN Secure Contexts](https://developer.mozilla.org/en-US/docs/Web/Security/Defenses/Secure_Contexts)

#### 3.4 DSP 需要先建立可信基线

已发现的高风险点：

- ESS 逆滤波包络方向需要重新推导和用单位脉冲系统验证。
- 反卷积结果使用 `mode='same'` 后直接截取前 0.5 秒，可能丢失主脉冲。
- FIR 默认目标为 `None` 时变量赋值不一致。
- 群延迟以“样本”为单位计算后直接乘 1000，缺少除以采样率。
- 最小相位系数被 `np.roll()` 移到中间，破坏“能量集中在起点”的假设。
- 全通 FIR 从循环 IFFT 中间截取，可能得到接近零的错误窗口。
- FIR 导出归一化到 0.9 会改变设计增益，无法保证目标响应和安全余量。
- PEQ 前置增益按各提升量的经验和估计，不能保证级联滤波器不削波。

建议：

- 暂停“Dirac Live 级”表述，改为“实验性混合相位校正”。
- 先实现最小相位 PEQ/FIR，再逐步开放混合相位。
- 用合成系统、已知滤波器、公开 IR 和 REW 导出结果建立 golden tests。
- 计算完整级联响应、峰值增益和 true peak，而不是经验估计前置增益。
- 对深零点、低相干区域和低 SNR 频段禁止提升。

### P1：工程化和可靠性

#### 3.5 Tauri 后端需要升级和拆层

- Rust 代码使用旧版 `SystemTray` API，但依赖声明为 Tauri 2。
- 资源目录读取方式需要改为 Tauri `PathResolver`。
- Python DSP 没有 sidecar、IPC、打包或版本管理实现。
- `phone_connected: bool` 无法正确表达多连接、就绪状态和会话归属。

建议目录：

```text
src-tauri/
  src/
    commands/
    sessions/
    transport/
    platform/
      windows/
      macos/
crates/
  dsp-core/
  measurement-core/
  profile-store/
native/
  macos-audio-bridge/
```

#### 3.6 测量模型需要升级

真实校准至少需要：

- 左右声道分别扫频，不能只测合并后的单声道响应。
- 每次录音包含静音段、同步脉冲、扫频和尾响段。
- 基于相关结果对齐，而不是依赖手机和电脑系统时钟。
- 记录实际采样率漂移，并在反卷积前重采样校正。
- 多点幅度采用空间平均；相位校正主要参考主听音位，避免跨位置相位抵消。
- 手机麦克风使用机型校准或保守低频策略。
- USB 测量麦克风支持导入 `.cal` 文件。

2.1 系统需要单独处理：

- USB/多声道设备：可测量并校正低音炮通道、延迟、极性和分频。
- 普通模拟 2.1：Mac 只看到立体声时，无法独立控制低音炮，只能给出旋钮、摆位和整体低频建议。

#### 3.7 安全和隐私

- 服务端不能长期监听无认证的 `0.0.0.0:8765`。
- 限制帧大小、会话时长、并发连接和总录音长度。
- 原始录音默认只保存在本机，用户可一键删除。
- 云端仅保存临时信令，不保存音频。
- CSP 不能保持 `null`。

### P2：产品表达和体验

- 去掉 Emoji 作为主要图标，使用一致的 SF Symbols 风格图标。
- 不显示虚构的“78% 提升”和随机校正曲线。
- 不用“高精度”“专业级”描述未经校准的手机麦克风结果。
- A/B 试听必须做响度匹配，否则更响的一侧会被误判为更好。
- 摆位建议必须说明依据和置信度，避免输出虚假的厘米和角度精度。

## 4. macOS 系统级音频方案

### 4.1 方案比较

| 方案 | 优点 | 缺点 | 结论 |
|---|---|---|---|
| Core Audio Process Tap | 无驱动安装；跟随系统设备；应用退出后易恢复 | 需要 macOS 14.2+ 和系统音频录制权限 | 首选 |
| Audio Server Plug-in 虚拟设备 | 可兼容更老 macOS；成熟路径 | 需要管理员安装、重启 Core Audio，维护成本高 | 后备 |
| AudioDriverKit | 用户态、签名模型现代 | Apple 仍建议纯虚拟设备使用 Audio Server Plug-in | 不作为纯虚拟首选 |
| 依赖 eqMac/BlackHole | 原型快 | 第三方依赖、许可证、更新和品牌体验不可控 | 仅研究验证 |

Apple 参考：

- [AudioHardwareCreateProcessTap](https://developer.apple.com/documentation/coreaudio/audiohardwarecreateprocesstap(_:_:))
- [Capturing system audio with Core Audio taps](https://developer.apple.com/documentation/coreaudio/capturing-system-audio-with-core-audio-taps)
- [Creating an Audio Server Driver Plug-in](https://developer.apple.com/documentation/coreaudio/creating-an-audio-server-driver-plug-in)

### 4.2 推荐播放链路

```mermaid
flowchart LR
    A[系统应用音频] --> B[Core Audio Process Tap]
    B -->|静音原始输出| C[Aggregate Device Input]
    C --> D[无锁环形缓冲]
    D --> E[PEQ]
    E --> F[FIR 分区卷积]
    F --> G[前置增益与安全限制]
    G --> H[AUHAL / Core Audio Output]
    H --> I[当前音响设备]
```

关键要求：

- Tap 排除本应用输出，防止处理后的声音再次被捕获。
- macOS 14/15 使用物理输出设备为 Aggregate 提供时钟；macOS 26 优先使用 Tap-only Aggregate，避免外置设备输入污染捕获链。
- 创建 IOProc 前等待 Aggregate 暴露完整 Tap 输入流；设备绑定 Tap 使用 Core Audio 实际返回的 UID。
- 实时回调中禁止内存分配、文件 IO、日志和互斥锁等待。
- 输出设备断开、采样率变化或处理进程异常时立即恢复未处理音频。
- 支持 44.1/48/96 kHz，并对 Bluetooth/AirPlay 的设备变化做重新协商。
- 标准 PEQ 模式优先保证低延迟；长 FIR 模式明确显示附加延迟。

### 4.3 macOS 原生桥接

保留 Tauri 主进程，但把 Core Audio 封装为同进程原生模块：

```text
Vue UI
  -> Tauri command/event
  -> Rust Audio Orchestrator
  -> Objective-C++ Core Audio bridge
  -> real-time Rust DSP Core
```

原生桥负责：

- 枚举输出设备和监听设备变化。
- 创建/销毁 Process Tap 与 Aggregate Device。
- 管理 AUHAL 输入输出和系统权限。
- 把 32-bit float PCM 交给 Rust DSP。

Rust DSP 负责：

- Biquad 级联。
- 分区 FFT 卷积。
- 平滑滤波切换，避免爆音。
- 电平、削波和 CPU 指标。

Python 继续作为算法研究和生成测试数据的工具，不进入最终应用运行时。

## 5. 不同音响的调整模型

每个配置绑定：

- Core Audio 设备 UID
- 设备名称、连接类型和声道布局
- 房间/位置名称
- 采样率
- 麦克风与校准文件
- 原始测量、主位 IR、多点平均响应
- 目标曲线、PEQ、FIR、前置增益
- 创建时间、验证结果和置信度

设备策略：

| 场景 | 能否系统级应用 | 产品行为 |
|---|---|---|
| Mac 内置/3.5mm/USB/HDMI | 是 | 自动绑定并应用配置 |
| Mac 连接蓝牙音响 | 是 | 监听编解码和采样率变化，必要时切换配置 |
| AirPlay | 后续验证 | 先标记实验支持，重点处理大延迟和设备切换 |
| 手机直接连接蓝牙音响 | 否 | 输出官方 App EQ、旋钮和摆位建议 |
| 带硬件 DSP 的音响 | 视设备能力 | 导出 PEQ/卷积参数或设备专用配置 |

## 6. macOS 桌面端产品结构

首次使用保留向导，日常使用改为紧凑的侧边栏应用。

```text
┌─────────────────────────────────────────────────────────┐
│ 调音专家                         当前输出：USB DAC  ● 已校正 │
├──────────────┬──────────────────────────────────────────┤
│ 状态          │ USB DAC / 客厅音响                         │
│ 开始校准      │ [ 校正开启 ]  配置：客厅主听音位             │
│ 音响配置      │                                          │
│ 曲线与滤波器   │  校正前 / 目标 / 预测 / 验证曲线             │
│ 高级          │                                          │
│ 设置          │ [A/B 响度匹配试听] [重新验证]                │
└──────────────┴──────────────────────────────────────────┘
```

### 6.1 信息架构

1. **状态**
   - 当前输出设备、当前配置、校正开关、延迟、峰值和 CPU。
   - 输出设备改变时显示非侵入式提示。

2. **开始校准**
   - 输出设备
   - 测量麦克风
   - 音量与噪声检查
   - 摆位检查
   - 左/右/低音炮多点测量
   - 目标曲线
   - 生成与验证

3. **音响配置**
   - 按房间和设备组织。
   - 自动设备绑定、复制、导入、导出和历史版本。

4. **曲线与滤波器**
   - 默认只显示“自然度”和“低频量感”两个控制。
   - 高级模式显示 PEQ、Q、FIR 长度、相位策略和安全余量。

5. **设置**
   - 系统音频权限、手机配对、数据保留、启动项和诊断导出。

### 6.2 视觉规范

采用 macOS 原生感和紧凑布局，不沿用当前紫色渐变玻璃风格：

- 字体：SF Pro / 系统字体。
- 主背景：`#f5f5f7`。
- 卡片：`#ffffff`，1px 轻分隔线。
- 主文字：`#1d1d1f`。
- 唯一主交互色：`#0066cc`。
- 成功、警告、错误只用于状态反馈。
- 圆角以 8/11/18px 三档为主。
- 不使用装饰性渐变，不用大面积阴影。
- 图表使用颜色加线型区分，确保色觉辅助可读。
- 支持浅色、深色和 Reduce Motion。

菜单栏提供：

- 启用/旁路校正
- 当前音响配置
- A/B 试听
- 打开主窗口
- 音频异常时的“恢复系统原始输出”

## 7. 建议实施顺序

### 阶段 0：让现有项目可构建、可验证

- 修复 Vue 状态组织和 Tauri 2 API。
- 固定依赖并加入 lockfile、CI 和基础测试。
- 删除所有模拟成功路径，接入统一状态机。
- 为 DSP 建立合成信号 golden tests。

### 阶段 1：macOS 测量闭环

- 先支持 Mac 本机/USB 麦克风。
- 实现真实扫频播放、录音、反卷积、左右声道测量。
- 先生成安全的 PEQ，不启用混合相位。
- 保存设备配置并完成验证测量。

### 阶段 2：macOS 系统级实时处理

- 接入 Process Tap、AUHAL 和 Rust DSP。
- 实现设备切换、旁路、崩溃恢复和菜单栏。
- 加入响度匹配 A/B。

### 阶段 3：手机网页测量

- HTTPS 托管、短期配对、WebRTC DataChannel、AudioWorklet。
- 建立手机机型质量分级和测量置信度。
- 原生 App 仅用于网页受限或硬件连接场景。

### 阶段 4：高级校正

- 2.1 分频、极性、延迟和低音炮对齐。
- 经过盲测和回归验证后开放混合相位 FIR。
- 增加硬件 DSP 导出和设备厂商适配。

## 8. 首发验收标准

- 从干净环境可重复构建 Universal macOS 安装包并完成公证。
- 真实测量数据贯穿 UI、DSP、配置和验证，不存在随机结果。
- USB 校准麦克风重复测量结果满足预设的一致性阈值。
- A/B 切换响度差不超过 0.2 dB。
- 任意滤波配置均不允许数字削波。
- 输出设备断开或处理模块失败时自动恢复系统原始音频。
- 44.1/48 kHz 连续播放无爆音、卡顿和缓冲下溢。
- 原始音频默认不上传，配对令牌过期后不可复用。
- 每个配置都能追溯原始测量、算法版本和验证结果。

## 9. 需要确认的产品决策

1. 是否接受 macOS 14.2 作为最低版本，以换取免驱动的 Process Tap 方案。
2. 首发是否只覆盖“音响连接到 Mac”的系统级校正；手机直连蓝牙音响先输出调节建议。
3. 是否同意把手机麦克风标为“快速测量”，USB 校准麦克风标为“高精度测量”。
4. 首发优先直接下载并公证，暂不把 Mac App Store 上架作为阻断条件。
