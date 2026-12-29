# Apple ARKit 原生采集端落地方案

> 适用仓库：当前 `soundmixer` 桌面端、`mobile-web` 手机网页与 `mobile-app` Flutter 骨架
>
> 范围：iPhone 原生采集端，覆盖音箱摆位扫描与手机麦克风 PCM 采集

## 1. 结论

推荐新增一个独立的 SwiftUI iOS 采集端，直接使用 `ARKit`、`AVFAudio` 和现有 WebRTC DataChannel 协议。它复用桌面端已经验证过的配对、扫描配置、`room-scan v1`、测量控制消息和 Float32 PCM 帧格式，不改变桌面端的测量与 DSP 主链路。

当前仓库的事实边界如下。

- `mobile-web` 已支持 WebXR 深度环扫、双角点补测和手动录入，但 iPhone Safari 不提供本项目依赖的 WebXR `immersive-ar`。
- `src/services/webrtc.ts` 和 `src-tauri/src/local_pairing.rs` 已固定 WebRTC 配对与 DataChannel 协议，原生端可以直接兼容。
- `src/stores/roomScan.ts` 已固定 `room-scan v1` 的字段、声道 ID、范围和坐标语义，桌面端会按布局校验并归一化声道顺序。
- `mobile-app` 目前只有 Flutter 音频和界面骨架，没有可用的 `webrtc_service.dart`，也没有生成 iOS 工程目录。MVP 直接在 Swift 中实现 ARKit 与 AVAudioEngine，可以避免把高频姿态、深度和音频回调穿过 Flutter 平台通道。
- `scripts/fixtures/arkit-room-scan-5.0.json` 是原生端与桌面端共用的 5.0 验收夹具，字段和数值应与当前 `parseRoomScan` 完全一致。

MVP 采用“所有设备共用的双角点确认流程”，LiDAR 用于深度和网格辅助吸附，不把自动识别结果直接发布。这样可以先打通可重复的真机闭环，再把自动候选识别作为增强项。

## 2. MVP 范围

### 2.1 必须交付

1. 扫描桌面端配对二维码或输入配对码，通过现有 `/api/pair/:code` 完成 offer/answer 交换。
2. 打开标签为 `measurement` 的有序可靠 WebRTC DataChannel，接收 `scan-config`、`start-measurement`、`stop-measurement`、`start-monitor`、`stop-monitor`、`measurement-point` 和 `workflow-state`。
3. 支持游客继续和邮箱登录。第三方登录不进入 MVP。
4. 使用 `ARWorldTrackingConfiguration` 完成听音位地面与前方校准，逐声道采集正面左上角和右上角，确认后发送 `room-scan v1`。
5. 使用 `AVAudioEngine` 采集单声道 Float32 PCM，发送 `microphone-ready`、二进制 PCM 帧和带相同 `captureId` 的 `measurement-stopped`。
6. 支持 iPhone LiDAR 机型增强和 iPhone 非 LiDAR 机型的平面、射线与手动降级。
7. 扫描与正式测量互斥，所有扫描结果先进入核对页，用户确认后才发送。
8. 相机画面、深度图、网格、世界地图和原始音频默认只留在本机内存中，不上传云端。

### 2.2 不进入 MVP

- 基于 LiDAR 网格或深度图的无人确认自动找音箱。
- `RoomPlan` 全屋建模。它适合墙面、门窗和房间轮廓，不能直接给出可靠的多声道映射和正面声学中心。
- `ARWorldMap` 持久化和跨设备共享。当前摆位数据以听音位为原点，已经足够生成桌面端摆位建议，保存世界地图会引入版本兼容和隐私面。
- Android、iPad 专属布局、USB 测量麦克风和多房间账户同步。
- 把 ARKit 位姿写入每一帧 PCM。当前距离补偿依靠同一段连续录音中的首尾锚点，不需要手机与电脑的绝对时钟同步。

## 3. 代码结构与职责

建议在仓库根目录新增 `ios/ARKitCapture/`，作为独立 Xcode 工程。MVP 不替换 `mobile-web`，也不把 ARKit 塞进 WebView。

```text
ios/ARKitCapture/
  App/                SwiftUI 页面与状态机
  Pairing/            二维码解析、配对 API、WebRTC DataChannel
  Capture/            AVAudioEngine、权限、路由与中断处理
  Spatial/            ARSession、能力探测、地面与角点采集
  Protocol/           room-scan v1、控制消息、PCM 二进制编解码
  Privacy/            权限文案、日志脱敏、内存数据清理
```

关键边界如下。

- `Protocol` 只输出普通 Swift 值，不暴露 `ARFrame`、`CVPixelBuffer` 或 `AVAudioPCMBuffer`。
- `Spatial` 只在 AR 会话串行队列读取姿态和深度，把确认后的少量坐标传给状态机。
- `Capture` 在实时回调中只做拷贝、峰值统计和入队，不做 JSON 编码、日志、文件 IO 或等待锁。
- `Pairing` 封装 WebRTC 依赖。WebRTC 不是 Apple 系统框架，必须固定二进制版本、校验哈希、核对许可证与隐私清单，不让它扩散到 AR 和音频模块。

### 3.1 配对兼容

桌面端当前二维码形如 `https://<host>/?pair=<code>`。原生端解析二维码后按以下规则选择信令地址。

- 公网域名的手机页地址为 `https://mobile.samluo.top`，默认沿用二维码同源的 `/api/pair/<code>`。授权服务与配对信令分开。若桌面配置独立信令域名，须在原生端预先配置受信任的映射，不能根据域名猜测。
- 局域网地址直接使用二维码同源的 `https://<lan-ip>:<port>`。
- 如果后续桌面端增加 `soundmixer://pair?...` 深链，可以把信令地址、手机页地址和过期时间显式写入二维码。这不是 MVP 的前置条件。

扫码后只接受已配置的 HTTPS 主机或用户确认的本地电脑，校验证书并显示目标域名或 IP。云端域名不能单独证明桌面身份。用户需确认二维码来自自己的电脑，在授权前禁止发送房间坐标和麦克风数据。后续可增加双端短码核对。

局域网直连继续遵循现有 CA 信任流程。原生端不要全局关闭 ATS。若后续改为应用内证书固定，只允许固定桌面端生成的本地 CA 和对应主机，并单独做安全评审。

## 4. 用户流程与状态机

MVP 状态机如下。

```text
idle
  -> pairing
  -> connected_waiting_auth
  -> ready
       -> scanning_ground
       -> scanning_corners
       -> reviewing_scan
       -> sending_scan
       -> ready
       -> monitoring
       -> measuring
       -> processing
       -> ready
  -> disconnected
```

状态约束如下。

- 收到 `scan-config` 才能开始扫描。收到 `scan-config-cancel` 时立即关闭 AR 会话并清空未发送的角点。
- 正式测量、工作流忙碌或已有活动 `captureId` 时禁止开始扫描。
- 扫描期间收到 `start-measurement` 时，立即结束 AR 会话并丢弃未发送结果，再进入测量。
- AR 扫描期间暂停向桌面发送监控 PCM，避免相机、深度和网络同时满载。
- 断开配对、进入后台、来电中断、麦克风路由变化或 AR 跟踪失效时，当前采集段标记为无效，不提交半段结果。
- `stop-measurement` 先刷新音频尾帧并确认发送队列已排空，再发送 `measurement-stopped`。有序可靠 DataChannel 保证桌面先收到全部 PCM，再收到停止确认。

## 5. 坐标系与扫描协议

### 5.1 桌面端已经固定的坐标语义

`room-scan v1` 使用听音位地面坐标系。

| 轴或量 | 定义 |
|---|---|
| 原点 | 主听音位正下方的地面点 |
| `+X` | 用户在主听音位面向正前方时的右侧 |
| `+Y` | 竖直向上 |
| `-Z` | 用户在主听音位面向的正前方 |
| `x`、`y`、`z` | 米 |
| `earHeight` | 坐姿耳高，米，由用户输入，不能由手机高度代替 |
| 音箱 `y` | 正面箱体上沿中点的离地高度，不是声学中心高度 |
| `yaw` | 俯视逆时针为正，音箱正面法向指向 `+Z` 时为 `0°` |

这个约定与 ARKit 的右手坐标系、`+Y` 向上、相机朝 `-Z` 的约定一致，但 ARKit 世界原点位于会话初始设备位置，不能直接作为听音位地面原点。

### 5.2 地面与前方校准

AR 会话使用 `ARWorldTrackingConfiguration`，保持默认的 `.gravity` 对齐，使 `+Y` 与重力方向一致。不要为了取得室内朝向而改用 `.gravityAndHeading`，室内磁干扰会让朝向不稳定。

用户站在或坐在主听音位，将手机置于耳高附近，准星对准正前方至少 `0.3 m` 处的水平地面并保持稳定。原生端读取 `frame.camera.transform` 的相机位置 `p_cam`，通过射线命中得到地面点 `p_ground`。

校验条件与网页端保持一致。

- `p_cam` 到 `p_ground` 的水平距离不小于 `0.25 m`。
- `p_cam.y - p_ground.y` 不小于 `0.25 m`。
- 命中表面法向与竖直方向夹角足够小，`abs(normal.y) >= 0.93`。
- 相机 `trackingState` 必须为 `.normal`，并且连续稳定至少 `560 ms`。

通过后建立 SoundMixer 扫描坐标系。

```text
origin = (p_cam.x, p_ground.y, p_cam.z)
forward = normalize(p_ground.x - p_cam.x, 0, p_ground.z - p_cam.z)
right = (-forward.z, 0, forward.x)
```

任意 ARKit 世界点 `p` 转换到扫描坐标如下。

```text
d = p - origin
x = dot(d, right)
y = d.y
z = -dot(d, forward)
```

地面校准后，手机可以离开听音位去对准各音箱。原点固定在听音位，不会随手机移动。

### 5.3 双角点采集

所有 iPhone 都先走同一条可验证路径。

1. 从听音位看向音箱正面，准星对准正面左上角。
2. 稳定后确认左上角，再对准同高的正面右上角。
3. 稳定后确认右上角，程序计算中点、宽度和朝向。
4. 在核对页展示水平距离、箱顶离地高度、朝向和采集来源，用户可逐只重测或改为手动录入。

设左上角为 `L`，右上角为 `R`，两点都已转换到扫描坐标。

```text
width = hypot(R.x - L.x, R.z - L.z)
mid = ((L.x + R.x) / 2, (L.y + R.y) / 2, (L.z + R.z) / 2)
edge = normalize(R.x - L.x, R.z - L.z)
yaw = atan2(-edge.z, edge.x) * 180 / pi
```

`yaw` 归一化到 `[-180, 180]`。正面法向指向 `+Z` 时，`edge` 指向 `+X`，计算结果为 `0°`。音箱在左前方并朝听音位内转时为正角度，在右前方内转时为负角度。

角点校验沿用现有网页和桌面端边界。

- 宽度在 `0.05 m` 到 `2.5 m` 之间。
- 左右角高度差不超过 `0.08 m`。
- 中点到听音位的水平距离在 `0.15 m` 到 `10 m` 之间。
- 箱顶高度在 `0.02 m` 到 `3.2 m` 之间。
- 角点相对稳定锚点的抖动不超过 `2.8 cm`，地面校准抖动不超过 `4.5 cm`。
- `trackingState` 不是 `.normal` 时禁止确认角点。

### 5.4 `room-scan v1` 线协议

完成核对后发送与当前桌面端完全一致的 JSON。不要要求桌面端先升级。

```json
{
  "type": "room-scan",
  "version": 1,
  "layout": "5.0",
  "earHeight": 1.15,
  "speakers": [
    { "id": "front-left", "x": -1.25, "y": 1.1, "z": -2.165, "yaw": 30 },
    { "id": "front-right", "x": 1.25, "y": 1.1, "z": -2.165, "yaw": -30 },
    { "id": "center", "x": 0, "y": 0.72, "z": -2.45, "yaw": 0 },
    { "id": "surround-left", "x": -1.879, "y": 1.36, "z": 0.684, "yaw": 110 },
    { "id": "surround-right", "x": 1.879, "y": 1.36, "z": 0.684, "yaw": -110 }
  ]
}
```

完整参考样例位于 `scripts/fixtures/arkit-room-scan-5.0.json`。原生端应把它作为序列化与校验夹具，发送前执行与 `src/stores/roomScan.ts` 相同的检查。

| 字段 | 约束 |
|---|---|
| `type` | 固定为 `room-scan` |
| `version` | 固定为 `1` |
| `layout` | `2.0`、`2.1`、`4.0`、`5.0` 或 `5.1` |
| `earHeight` | `0.3` 到 `2.2` |
| `speakers` | 数量、ID 集合必须与 `speakerLayouts[layout]` 一致 |
| `x`、`z` | 各在 `[-10, 10]` 内，水平距离在 `0.15` 到 `10` 之间 |
| `y` | `0.02` 到 `3.2` |
| `yaw` | `-180` 到 `180` |

桌面端会忽略额外字段并把声道顺序归一化到布局定义顺序。MVP 不依赖任何额外字段，置信度、来源和跟踪质量只留在手机端核对界面。

## 6. 声学与 PCM 传输协议

### 6.1 控制消息

原生端复用现有字符串 JSON 消息。

| 方向 | 消息 | 关键字段 |
|---|---|---|
| 桌面到手机 | `scan-config` | `layout`、`channels` |
| 桌面到手机 | `scan-config-cancel` | 无 |
| 桌面到手机 | `start-measurement` | `captureId` |
| 桌面到手机 | `stop-measurement` | `captureId` |
| 桌面到手机 | `start-monitor`、`stop-monitor` | 无 |
| 桌面到手机 | `measurement-point` | `point`、`total`、`name` |
| 桌面到手机 | `workflow-state` | `revision` 和现有工作流字段 |
| 桌面到手机 | `auth-context` | 现有账户提示字段 |
| 手机到桌面 | `microphone-ready` | `sampleRate` |
| 手机到桌面 | `measurement-stopped` | `captureId` |
| 手机到桌面 | `room-scan` | 第 5.4 节 |
| 手机到桌面 | `paired-auth` 或 `guest-session` | 现有认证字段 |
| 手机到桌面 | `remote-action` | `revision`、`action` |

原生端收到未知消息时忽略，不中断当前音频或扫描。认证状态未完成时允许接收和发送扫描配置，但不能启用麦克风。

### 6.2 二进制 PCM 帧

保持 `mobile-web` 与 `src/services/webrtc.ts` 的 16 字节小端头部。

| 偏移 | 类型 | 含义 |
|---|---|---|
| `0` | `uint32` | `magic = 0x544D5043`，小端字节为 `43 50 4D 54` |
| `4` | `uint32` | 单调递增序号 `sequence` |
| `8` | `uint32` | 实际采样率 `sampleRate` |
| `12` | `uint32` | 本帧样本数 `sampleCount` |
| `16` | `Float32[]` | 单声道小端 Float32 PCM |

单帧建议保持 `2048` 个样本，与网页端一致，约 `42.7 ms @ 48 kHz`，帧长约 `8.2 KB`。DataChannel 必须是有序可靠模式，标签为 `measurement`。不要把 `bufferedAmount` 持续增长当成正常状态。超过本地上限时终止当前采集段并通知桌面重测，禁止静默丢帧。

### 6.3 音频会话与采集约束

使用 `AVAudioSession` 的 `.record` 类别和 `.measurement` 模式，首选 `48 kHz` 单声道。`.measurement` 会尽量减少系统信号处理，并在多内置麦克风设备上使用主麦克风。

采集链如下。

```text
AVAudioSession (.record, .measurement)
  -> AVAudioEngine.inputNode
  -> AVAudioSinkNode 实时回调
  -> 无锁环形缓冲
  -> 2048 样本分包
  -> WebRTC DataChannel
```

`AVAudioSinkNode` 不做格式转换，连接格式必须使用输入节点的硬件格式。读取实际硬件采样率和声道数后再发送 `microphone-ready`。若硬件不是单声道，明确只取主通道并记录实际输入格式，不要平均多个麦克风通道。若后续需要重采样，必须使用 `AVAudioConverter`，并把转换后的采样率如实写入 PCM 头。

声学处理约束如下。

- 关闭自动增益、降噪和回声消除，保留原始 PCM。
- 不把 `dBFS` 显示成绝对声压级。当前手机麦克风没有可追溯的绝对灵敏度校准。
- 不把 ARKit 距离或电脑与手机的墙上时钟差写入距离补偿。现有 `distance.rs` 使用同一段连续录音中的三轮锚点拟合，要求样本连续、序号单调和采样率稳定。
- 监控帧和正式测量帧使用同一音频流。收到 `start-measurement` 后记录 `captureId`，收到 `stop-measurement` 后刷新尾帧，等待发送队列排空，再发送停止确认。
- 中断、来电、蓝牙耳机接入、USB 音频接入或采样率变化会使当前采集段失效。恢复后重新发送 `microphone-ready`，不得拼接两段音频。
- 实时回调内禁止 JSON 编码、日志、文件写入、内存分配和阻塞等待。

## 7. iPhone LiDAR 与非 LiDAR 降级

不要按机型名称硬编码能力。启动时逐项调用 ARKit 能力查询。

```swift
let worldTracking = ARWorldTrackingConfiguration.isSupported
let hasSceneDepth =
  ARWorldTrackingConfiguration.supportsFrameSemantics(.sceneDepth)
let hasSmoothedDepth =
  ARWorldTrackingConfiguration.supportsFrameSemantics(.smoothedSceneDepth)
let hasMesh =
  ARWorldTrackingConfiguration.supportsSceneReconstruction(.mesh)
let hasClassifiedMesh =
  ARWorldTrackingConfiguration.supportsSceneReconstruction(.meshWithClassification)
```

Apple 官方文档说明，场景重建需要带 LiDAR 扫描器的设备，`sceneDepth` 和 `smoothedSceneDepth` 同样只支持 LiDAR 设备。应用界面只能在实际能力为真时显示“LiDAR 增强”。

### 7.1 LiDAR 机型

在 `ARWorldTrackingConfiguration` 上启用 `.horizontal` 和 `.vertical` 平面检测。

1. 检查并启用 `sceneDepth` 或 `smoothedSceneDepth`。角点捕捉优先使用 `sceneDepth` 获得与当前帧一致的深度，抖动较大时改用 `smoothedSceneDepth`。
2. 若 `supportsSceneReconstruction(.meshWithClassification)` 为真，启用 `.meshWithClassification`。否则回退 `.mesh`。
3. 从 `ARDepthData.depthMap` 读取深度，使用 `confidenceMap` 丢弃低置信度像素。高反光和高吸光表面会降低 LiDAR 置信度。
4. 用 `ARCamera.intrinsics` 和 `ARCamera.transform` 将准星对应的深度像素反投影到 ARKit 世界坐标，再转换到第 5 节的扫描坐标。
5. 对候选角点做连续帧稳定性筛选，并与网格射线结果交叉检查。差异过大时要求用户重新对准。
6. 仍然显示确认按钮和核对页。MVP 不根据深度轮廓自动提交结果。

网格只用于辅助定位和吸附，不上传、不保存，也不作为声学表面模型。桌面端需要的只是每只音箱的 `x`、`y`、`z` 和 `yaw`。

### 7.2 非 LiDAR iPhone

非 LiDAR iPhone 仍可使用 ARKit 世界跟踪、平面检测和射线检测，但得不到 LiDAR 深度图和场景重建网格。界面必须明确显示“平面与射线定位”，不能显示深度精度承诺。

降级流程如下。

1. 使用 `ARWorldTrackingConfiguration` 和 `.horizontal`、`.vertical` 平面检测。
2. 地面校准优先使用 `.existingPlaneGeometry` 加 `.horizontal` 射线。命中不足时使用 `.estimatedPlane` 加 `.horizontal`，并要求更长的稳定时间。
3. 音箱角点优先使用 `.estimatedPlane` 加 `.any`。该模式根据射线附近的特征点估计表面，可覆盖非平面和缺少明确边界的物体。
4. 若估计平面结果不稳定，回退 `.existingPlaneGeometry` 加 `.vertical`，同时提示用户该点可能落在音箱背后的墙面。
5. 仍按第 5.3 节校验宽度、高度差、距离和朝向，并强制用户确认。
6. 核对页始终提供“手动修正”。手动修正直接生成同一个 `room-scan v1`，桌面端无需区分来源。

非 LiDAR 路径的主要误差来自稀疏特征、低纹理箱体、遮挡和垂直平面不完整。系统应允许重测单只音箱，允许切到完全手动录入，不应把估计值包装成厘米级测量结果。

### 7.3 无 AR 能力或权限被拒绝

以下情况直接进入手动录入。

- `ARWorldTrackingConfiguration.isSupported == false`。
- 相机权限被拒绝或受限。
- AR 会话持续处于 `.limited`，无法恢复到 `.normal`。
- 用户主动选择“手动录入”。

手动录入仍使用 `scan-config` 中的布局和声道列表，继续发送 `room-scan v1`。没有相机权限不应阻断声学测量。

## 8. 隐私、权限与数据边界

### 8.1 Info.plist 与权限时机

原生端至少需要以下用途说明。

| 键 | 使用时机 | 文案要求 |
|---|---|---|
| `NSCameraUsageDescription` | 用户首次开始 AR 摆位扫描 | 说明相机用于识别地面和音箱位置，画面不上传、不保存 |
| `NSMicrophoneUsageDescription` | 用户首次启用手机麦克风 | 说明采集 PCM 仅发送给本次配对的电脑，用于声学测量 |
| `NSLocalNetworkUsageDescription` | 用户选择局域网配对并访问电脑地址 | 说明仅连接同一 Wi-Fi 下已配对的电脑 |

`NSWorldSensingUsageDescription` 是 visionOS 的用途说明，不用于 iOS ARKit 应用。本方案不访问相册，不需要照片权限。MVP 不申请后台音频，进入后台立即停止采集并释放会话。

权限请求必须由功能触发。不要在启动页同时弹出相机、麦克风和局域网权限。权限被拒绝后显示可执行的恢复说明，并保留手动摆位或无扫描测量路径。

### 8.2 数据最小化

- 相机图像、深度图、置信度图、网格、锚点和 `ARWorldMap` 不发送、不写盘、不进入日志。
- 只把用户确认后的 `room-scan v1` 发送到本次配对的桌面端。
- 只把 Float32 PCM 通过 WebRTC DataChannel 发送到本次配对的桌面端。
- 配对信令只包含 offer/answer，不包含房间扫描或音频。
- 默认不在 iPhone 本地持久化扫描结果。用户取消或断开连接时清空内存中的坐标。
- 日志只记录错误类别、能力标志、采样率和帧计数。不要记录坐标、SDP、令牌、PCM 或相机元数据。
- 崩溃上报和第三方 SDK 初始化前确认其不会采集局域网地址、设备传感器或原始音频。若接入第三方统计，必须单独列出数据类别并允许关闭。

### 8.3 发布前检查

- App Store 隐私标签与实际数据流一致。MVP 的相机、深度和音频均只在设备与已配对电脑之间处理，不进入开发者服务器。
- 审计 WebRTC 二进制及其依赖的隐私清单、网络权限和日志行为。
- 不全局关闭 ATS。局域网自签 CA 只在用户完成信任流程后使用。
- 在真机抓包确认局域网配对不依赖公网，云端配对不上传 PCM 和扫描坐标。

## 9. 真机验收

### 9.1 设备与系统矩阵

至少覆盖以下四类设备。

| 类型 | 选择要求 | 验证重点 |
|---|---|---|
| LiDAR iPhone | `supportsSceneReconstruction` 与 `supportsFrameSemantics(.sceneDepth)` 均为真 | 深度置信度、网格吸附、角点稳定性 |
| 非 LiDAR iPhone | `ARWorldTrackingConfiguration.isSupported` 为真，LiDAR 能力为假 | 平面与估计平面射线、手动修正 |
| 不支持 AR 的 iPhone 或相机被拒绝 | `isSupported` 为假或相机权限拒绝 | 手动录入和声学测量仍可继续 |
| 音频异常场景 | 蓝牙耳机、来电中断、后台切换 | 当前采集段失效、路由恢复和重新提示 |

记录设备型号、iOS 版本、能力标志、音频路由、实际采样率和失败原因。验收记录不得包含房间照片或 PCM。

### 9.2 配对与网络验收

1. 公网域名配对，确认访问手机页同源的配对信令，DataChannel 标签为 `measurement`。
2. 局域网直连，在安装并信任本地 CA 后完成配对。断开互联网后仍可接收扫描配置和发送测量数据。
3. 拒绝局域网权限时，配对页给出明确说明，不出现无响应或崩溃。
4. 桌面关闭、手机切后台或网络断开时，AR 会话和音频引擎全部释放。

通过标准是配对成功、控制消息可达、连接关闭后无残留会话和音频采集。

### 9.3 扫描验收

1. 使用 `scripts/fixtures/arkit-room-scan-5.0.json` 中的五个声道建立 5.0 布局，发送后桌面端显示 5 个实测音箱，字段和朝向与夹具一致。
2. 在固定房间对 2.0、5.0 和 5.1 各重复扫描 3 次，每次重扫单只音箱，确认声道 ID 不串位。
3. 在 `trackingState == .limited`、低纹理白墙、暗光、快速晃动和遮挡时，系统阻止确认角点并显示原因。
4. 地面未校准前不能采集角点。地面命中距离不足或法向不满足 `abs(normal.y) >= 0.93` 时不能进入下一步。
5. LiDAR 机型相对卷尺的目标误差为水平距离和箱顶高度不超过 `5 cm`，朝向不超过 `5°`。这是工程目标，尚无真机数据。非 LiDAR 机型记录实际误差、补测率和失败场景，验收重测、手动修正与异常结果拦截。
6. 手动录入发送的 JSON 能被当前 `parseRoomScan` 接受，桌面 3D 画布和摆位建议正常显示。

通过标准是三次扫描均能完成人工核对，没有静默接受跟踪异常，也没有声道错配。

### 9.4 声学验收

1. 启动麦克风后发送 `microphone-ready`，桌面显示实际采样率，内置麦克风为首选路由。
2. 执行一次完整固定听音位测量，确认 PCM 帧序号单调，采样数与采集时长一致，帧大小不超过约定上限。
3. 收到 `stop-measurement` 后，所有尾帧先于 `measurement-stopped` 到达。桌面端能够分析并写入原始 WAV。
4. 连续运行 5 分钟监控和至少 3 次正式测量，无丢帧、无内存持续增长、无明显热降频导致的采样率变化。
5. 来电、切换应用、插入蓝牙耳机或 USB 音频时，当前段立即失效。恢复后重新发送 `microphone-ready`，不得把中断前后样本拼成一次测量。
6. 播放高电平测试信号时显示峰值告警，不把削波样本当作有效结果提交。

通过标准是桌面端收到的 PCM 可重复完成现有测量、距离补偿和校正后复测。

### 9.5 隐私验收

1. 抓包确认公网配对只发送 SDP、JSON 控制消息和二进制 PCM，没有图像、深度、网格或世界地图。
2. 检查应用沙盒，确认相机和深度数据未写入文件。
3. 检查日志和崩溃信息，确认没有坐标、SDP、令牌、PCM 和相机元数据。
4. 相机被拒绝时仍能手动录入。麦克风被拒绝时不能开始测量，但不会崩溃。

## 10. 实施顺序

1. **协议层**：实现 `room-scan v1`、控制消息和 PCM 头编解码，使用现有 TypeScript 解析器和 5.0 夹具做双向兼容测试。
2. **配对与音频**：接入 WebRTC，完成游客认证、`microphone-ready`、监控、正式测量、停止确认和中断处理。
3. **通用 AR 扫描**：实现能力探测、地面校准、双角点、稳定筛选、核对页和手动录入。先在非 LiDAR 设备跑通。
4. **LiDAR 增强**：接入 `sceneDepth`、置信度过滤、场景网格和角点吸附，保持人工确认。
5. **真机验收**：按第 9 节覆盖 LiDAR、非 LiDAR、无 AR、权限拒绝、局域网、公网、来电和路由变化。

每一阶段都以桌面端现有协议可接受为完成条件。MVP 完成前不增加自动识别、世界地图持久化或新的桌面端消息类型。

### 10.1 第二阶段目标：从双角点过渡到一次环扫

连续获取带置信度的深度帧，用对应帧相机内参和世界变换投影到统一坐标。先剔除地面、墙面，再拟合箱体正面和上沿。按位置和法向合并多帧候选，依据方位匹配声道，保留低音炮自由摆放。对电视柜、贴墙音箱和遮挡场景单独统计误认率。

用户只需校准听音位、环扫一圈并确认。识别有歧义时只补测缺失或冲突的音箱。和双角点基线对比整套布局一次完成率、每只箱体的误差、耗时和误配声道数。声学到达时间差用于提示复核，不能代替视觉朝向。禁止自动覆盖已保存的结果。

## 11. 官方来源核对

以下 Apple 官方文档已于 2026-12-27 核对，用于本方案中的能力判断、坐标语义、权限和数据边界。

- [Verifying Device Support and User Permission](https://developer.apple.com/documentation/arkit/verifying-device-support-and-user-permission)：ARKit 设备支持、相机授权和用途说明。
- [ARConfiguration.isSupported](https://developer.apple.com/documentation/arkit/arconfiguration/issupported) 与 [ARConfiguration.supportsFrameSemantics(_:)](https://developer.apple.com/documentation/arkit/arconfiguration/supportsframesemantics(_:))：按配置和能力逐项检查，不能假定所有设备支持同一功能。
- [Understanding World Tracking](https://developer.apple.com/documentation/arkit/understanding-world-tracking)：视觉惯性里程计、右手坐标系和世界跟踪的环境限制。
- [Managing Session Life Cycle and Tracking Quality](https://developer.apple.com/documentation/arkit/managing-session-life-cycle-and-tracking-quality)：跟踪状态、受限原因、中断恢复和重定位。
- [ARConfiguration.WorldAlignment.gravity](https://developer.apple.com/documentation/arkit/arconfiguration/worldalignment-swift.enum/gravity) 与 [ARCamera.transform](https://developer.apple.com/documentation/arkit/arcamera/transform)：`+Y` 与重力对齐、世界坐标和相机坐标方向。
- [ARWorldTrackingConfiguration](https://developer.apple.com/documentation/arkit/arworldtrackingconfiguration) 与 [planeDetection](https://developer.apple.com/documentation/arkit/arworldtrackingconfiguration/planedetection-swift.property)：世界跟踪与水平、垂直平面检测。
- [supportsSceneReconstruction(_:)](https://developer.apple.com/documentation/arkit/arworldtrackingconfiguration/supportsscenereconstruction(_:))：场景重建需要带 LiDAR 扫描器的设备。
- [ARFrame.sceneDepth](https://developer.apple.com/documentation/arkit/arframe/scenedepth)、[smoothedSceneDepth](https://developer.apple.com/documentation/arkit/arframe/smoothedscenedepth) 与 [ARDepthData](https://developer.apple.com/documentation/arkit/ardepthdata)：LiDAR 深度、平滑深度、置信度和像素格式。
- [ARFrame.raycastQuery(from:allowing:alignment:)](https://developer.apple.com/documentation/arkit/arframe/raycastquery(from:allowing:alignment:))、[ARSession.raycast(_:)](https://developer.apple.com/documentation/arkit/arsession/raycast(_:)) 与 [ARRaycastQuery.Target.estimatedPlane](https://developer.apple.com/documentation/arkit/arraycastquery/target-swift.enum/estimatedplane)：非 LiDAR 设备的屏幕点到真实表面射线。
- [ARCamera.intrinsics](https://developer.apple.com/documentation/arkit/arcamera/intrinsics) 与 [ARFrame.capturedImage](https://developer.apple.com/documentation/arkit/arframe/capturedimage)：相机内参、图像坐标和图像格式。MVP 不上传相机图像，只用于本机几何计算。
- [ARSession.getCurrentWorldMap(completionHandler:)](https://developer.apple.com/documentation/arkit/arsession/getcurrentworldmap(completionhandler:)) 与 [ARWorldMap](https://developer.apple.com/documentation/arkit/arworldmap)：世界地图持久化能力，本方案不纳入 MVP。
- [AVAudioSession.Category.record](https://developer.apple.com/documentation/avfaudio/avaudiosession/category-swift.struct/record)、[AVAudioSession.Mode.measurement](https://developer.apple.com/documentation/avfaudio/avaudiosession/mode-swift.struct/measurement) 与 [setPreferredSampleRate(_:)](https://developer.apple.com/documentation/avfaudio/avaudiosession/setpreferredsamplerate(_:))：录音类别、测量模式和采样率请求。
- [AVAudioEngine](https://developer.apple.com/documentation/avfaudio/avaudioengine)、[inputNode](https://developer.apple.com/documentation/avfaudio/avaudioengine/inputnode) 与 [AVAudioSinkNode.init(receiverBlock:)](https://developer.apple.com/documentation/avfaudio/avaudiosinknode/init(receiverblock:))：输入节点、实时接收回调和格式约束。
- [AVAudioApplication.requestRecordPermission(completionHandler:)](https://developer.apple.com/documentation/avfaudio/avaudioapplication/requestrecordpermission(completionhandler:))：麦克风显式授权，以及未授权时只返回静音样本的系统行为。
- [Responding to audio route changes](https://developer.apple.com/documentation/avfaudio/responding-to-audio-route-changes) 与 [Handling audio interruptions](https://developer.apple.com/documentation/avfaudio/handling-audio-interruptions)：音频路由变化和系统中断处理。
- [NSCameraUsageDescription](https://developer.apple.com/documentation/bundleresources/information-property-list/nscamerausagedescription)、[NSMicrophoneUsageDescription](https://developer.apple.com/documentation/bundleresources/information-property-list/nsmicrophoneusagedescription) 与 [NSLocalNetworkUsageDescription](https://developer.apple.com/documentation/bundleresources/information-property-list/nslocalnetworkusagedescription)：相机、麦克风和局域网访问用途说明。
- [RoomPlan](https://developer.apple.com/documentation/roomplan)：全屋扫描框架的能力和 LiDAR 依赖，本方案只保留为后续房间边界导入候选。
