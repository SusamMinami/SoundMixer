# AI Handoff 文档 - SoundMixer (调音专家)

> **项目名称**: 调音专家 / SoundMixer
> **最后更新**: 2026-07-22
> **项目状态**: 原型阶段，核心架构已完成

## 一、项目概述

调音专家是一款自动房间声学校准软件，核心创新点是**手机网页扫码即用，无需下载App**。用户用手机扫描电脑端二维码，在浏览器打开即可充当测量麦克风，自动完成音响频响校正，获得Dirac Live级别的混合相位校正效果。

### 核心理念
- **网页优先**：90%用户不需要下载App，扫码即用
- **App可选**：Flutter原生App用于有线连接/蓝牙调音等进阶场景
- **傻瓜化向导**：分步向导式UI，用户只需要点"下一步"
- **混合校正**：IIR PEQ + FIR混合相位，同时校正幅度和群延迟

---

## 二、技术栈

| 模块 | 技术选型 | 版本/说明 |
|------|---------|----------|
| 桌面端框架 | Tauri 2.0 | Rust后端 + Web前端 |
| 前端UI | Vue3 + TypeScript | 无组件库依赖，纯手写CSS |
| HTTP/WebSocket | Axum 0.7 | Rust异步Web框架，端口8765 |
| 手机网页端 | 原生HTML/JS | 单文件零依赖，Web Audio API录音 |
| 手机App | Flutter | 可选安装，mDNS自动发现 |
| DSP核心 | Python 3.10+ | numpy/scipy |
| 系统EQ | 静默捆绑定制版Equalizer APO | 系统级全局生效 |
| 二维码 | qrcode npm包 | 前端生成连接二维码 |

### 关键依赖版本参考
```
Node.js 20+
Rust (latest stable)
Python 3.10+
  - numpy >= 1.24
  - scipy >= 1.10
  - sounddevice >= 0.4.6
  - soundfile (用于FIR WAV导出)
```

---

## 三、项目结构

```
调音专家/
├── docs/
│   └── AI_HANDOFF.md              # 本文件
├── src/                           # 桌面端Vue3前端
│   ├── App.vue                    # 根组件，全局config状态
│   ├── main.ts                    # 路由配置
│   ├── style.css                  # 全局样式
│   ├── components/
│   │   └── WizardLayout.vue       # 通用向导布局组件
│   └── views/                     # 6步向导页面
│       ├── Welcome.vue            # 步骤1: 欢迎页
│       ├── DeviceSelect.vue       # 步骤2: 音响类型选择
│       ├── ConnectPhone.vue       # 步骤3: 连接手机（二维码）
│       ├── PlacementGuide.vue     # 步骤4: 摆位引导（可跳过）
│       ├── Measure.vue            # 步骤5: 声学测量
│       ├── CurveEdit.vue          # 步骤6: 目标曲线选择+自定义
│       └── Complete.vue           # 完成页
├── src-tauri/                     # Tauri Rust后端
│   ├── Cargo.toml                 # Rust依赖
│   ├── tauri.conf.json            # Tauri配置
│   ├── build.rs
│   └── src/
│       └── main.rs                # 主入口：托盘菜单+WebSocket/HTTP服务器
├── mobile-web/
│   └── index.html                 # 手机网页端（单文件，扫码打开）
├── mobile-app/                    # Flutter原生App（可选）
│   ├── pubspec.yaml
│   └── lib/
│       ├── main.dart
│       ├── screens/
│       │   ├── connect_screen.dart
│       │   └── measure_screen.dart
│       └── services/
│           ├── mdns_service.dart  # mDNS自动发现
│           └── audio_service.dart # 原生录音
├── dsp/                           # Python DSP核心模块
│   ├── __init__.py
│   ├── target_curves.py           # 哈曼/B&K/平直目标曲线生成
│   ├── measurement.py             # 对数扫频测量+IR分析
│   ├── filter_design.py           # Biquad PEQ滤波器设计
│   ├── fir_mixed_phase.py         # ⭐ 混合相位FIR校正（Dirac级）
│   └── eq_apo.py                  # Equalizer APO配置生成
├── package.json
├── vite.config.ts
├── tsconfig.json
├── requirements.txt               # Python依赖
└── README.md
```

---

## 四、核心算法说明

### 4.1 测量流程
1. 电脑端播放5秒对数正弦扫频信号(20Hz→20kHz)
2. 手机端通过WebSocket实时回传16位PCM音频数据
3. 反卷积得到房间脉冲响应(IR)
4. 5点空间平均测量（主位+前后左右30cm），扩大甜点区
5. 1/3倍频程平滑频响

### 4.2 混合相位FIR校正算法（核心）
文件: [fir_mixed_phase.py](file:///c:/Users/Admin/Downloads/调音专家/dsp/fir_mixed_phase.py)

**算法原理**（Dirac Live风格）：
- 传统最小相位EQ只校正幅度，不改变群延迟
- 房间不同频率反射时间不同，造成群延迟不一致→瞬态模糊、声像散开
- 混合相位FIR同时校正幅度和群延迟，让所有频率同时到达听音位

**实现步骤**：
1. 预处理IR，智能截断到能量最集中窗口
2. FFT得到频率响应，分离幅度和相位
3. 计算目标幅度响应（哈曼曲线+用户调整）
4. 计算群延迟校正量，施罗德频率(300Hz)以下激进校正，以上温和处理
5. 维纳逆滤波+频率相关正则化，避免噪声放大
6. 最小相位+全通分解：最小相位部分校正幅度，全通部分校正群延迟
7. 卷积后加预延迟(15-20ms)解决因果性问题
8. 加窗截断到100-150ms长度（约5000-7000 taps@48kHz）

**混合校正策略**：
- 300Hz以下大峰谷用IIR PEQ处理（效率高）
- 精细校正和群延迟对齐用FIR处理
- 高频段校正量限制在40%，保护音色自然度

### 4.3 目标曲线
- **默认推荐：哈曼室内曲线** - +3dB低频架，-2dB高频滚降
- B&K中性曲线 - +1.5dB低频，-4dB高频滚降，适合近场
- 平直曲线 - 专业混音用
- 支持低音/高音两滑杆简单自定义

---

## 五、向导流程完整说明

```
欢迎页 → 设备选择 → 连接手机 → 摆位引导 → 测量 → 曲线选择 → 完成
  ↓          ↓          ↓          ↓         ↓        ↓
 功能介绍  音响类型   三种连接   三步检测   5点测量  预设+自定义 应用EQ
           能力调研   方式可选   (可跳过)
```

### 步骤3 连接手机三种方式
1. **网页扫码**（默认推荐）：手机浏览器扫二维码，零下载
2. **原生App**：Flutter App，mDNS自动发现
3. **USB测量麦**：专业用户选择

### 步骤4 摆位引导三步
1. 左右声道平衡检测
2. 音箱内倾角(Toe-in)优化
3. 距墙距离检测

每步都可直接"跳过"。

### 步骤6 校正模式选择
- ⚡ **高精度混合相位（推荐）**：FIR卷积+群延迟校正
- 🎚️ **快速参量均衡**：仅PEQ，低CPU

---

## 六、WebSocket通信协议

电脑端启动Axum服务器在`0.0.0.0:8765`：
- HTTP GET `/mobile` → 返回手机网页
- WebSocket `/ws` → 实时通信

### 消息格式（JSON）

**电脑→手机**：
```json
// 开始测量
{"type": "start_measurement", "config": {"points": 5, "sweep_duration": 5.0}}

// 测量点位更新
{"type": "measurement_point", "point": 1, "total": 5, "name": "主听音位"}

// 停止测量
{"type": "stop_measurement"}

// 心跳
{"type": "ping"}
```

**手机→电脑**：
```json
// 手机就绪
{"type": "phone_ready", "sample_rate": 48000}

// 音频数据
{"type": "audio_data", "timestamp": 123456789, "sample_rate": 48000, "data": [int16...]}

// 心跳回应
{"type": "pong"}
```

---

## 七、Equalizer APO集成

- 定制版Equalizer APO随安装包静默安装
- FIR滤波器导出为32位浮点WAV到`config/fir_filters/`目录
- 配置文件自动写入`config/config.txt`，包含：
  - Preamp增益
  - FIR Convolution指令
  - PEQ微调滤波器
- 自动备份原配置为`.backup.txt`
- Equalizer APO监视文件变化自动重载，无需重启音频

---

## 八、当前完成状态

✅ **已完成**：
- [x] 完整向导UI流程（6步）
- [x] 手机网页端单文件实现（扫码即连、录音、电平显示）
- [x] Rust后端Axum HTTP/WebSocket服务器
- [x] 系统托盘菜单
- [x] DSP核心：目标曲线、测量、PEQ、混合相位FIR
- [x] Equalizer APO配置生成（PEQ+FIR卷积）
- [x] Flutter App项目骨架
- [x] 二维码连接页面UI

🔲 **待完成**（下一阶段）：
- [ ] 电脑端实际音频播放（sounddevice输出扫频信号）
- [ ] 音频数据接收后实际传入DSP处理
- [ ] 调用Python DSP生成校正滤波器
- [ ] FIR WAV文件实际导出
- [ ] Equalizer APO静默安装包打包
- [ ] 摆位测量算法实现（当前是模拟）
- [ ] A/B试听功能（切换EQ启用/禁用）
- [ ] 多配置保存与托盘快速切换
- [ ] 蓝牙音响场景：调节建议图片生成
- [ ] 麦克风校准文件支持

---

## 九、关键设计决策与经验

1. **网页优先不是妥协**：Web Audio API已经能满足低延迟录音需求，且手机浏览器的麦克风权限管理比原生App更简单，用户零门槛
2. **施罗德频率分频处理**：300Hz以下房间模态主导可激进校正；以上是直达声主导，过度EQ会破坏音色，必须限制校正量
3. **FIR不要太长**：100-150ms足够，过长会增加CPU占用和预延迟，且不会带来可闻改善
4. **正则化至关重要**：房间频响的深度零点不能强行提升，否则会严重放大噪声，必须加频率相关正则化
5. **预延迟不可少**：混合相位滤波器是非因果的，必须加足够预延迟将脉冲峰移到因果区域，否则会出现预回声
6. **静默捆绑EQ驱动**：不要让用户自己下载安装Equalizer APO，我们裁剪定制后静默安装，安装界面只需要一个明确提示
7. **蓝牙场景不要硬搞全局EQ**：手机蓝牙输出没有公开全局EQ API，生成图片让用户对照官方App调节是最务实的方案

---

## 十、开发环境运行

```bash
# 安装依赖
npm install
pip install -r requirements.txt

# 开发运行（需要Rust环境）
npm run tauri dev

# 仅前端预览（无后端功能）
npm run dev
# 访问 http://localhost:1420
```

### 注意事项
- Windows环境下所有PowerShell命令使用分号或换行分隔，不要用`&&`（部分终端不支持）
- Tauri首次编译需要下载Rust依赖，时间较长，耐心等待
- 手机网页端需要在HTTPS或localhost下才能获得麦克风权限，电脑端局域网IP访问是正常的（因为是HTTP，现代浏览器会警告但允许）

---

## 十一、Tauri后端Tauri命令列表

已在`src-tauri/src/main.rs`注册的命令：
- `get_server_info() -> (ip: string, port: u16, url: string)` - 获取服务器地址和二维码URL
- `is_phone_connected() -> bool` - 检查手机连接状态
- `start_measurement(points: u32) -> Result<()>` - 开始测量
- `send_measurement_point(point: u32, total: u32, name: string) -> Result<()>` - 更新测量进度
- `stop_measurement() -> Result<()>` - 停止测量

后续需要添加的命令：
- `apply_eq_config(config) -> Result<()>` - 应用EQ配置
- `save_preset(name: string) -> Result<()>` - 保存预设
- `load_preset(name: string) -> Result<()>` - 加载预设
- `install_equalizer_apo() -> Result<()>` - 静默安装驱动

---

## 十二、Git仓库信息

- **GitHub仓库**: https://github.com/SusamMinami/SoundMixer.git
- 主分支: `main`
- 提交规范: 简洁描述即可
