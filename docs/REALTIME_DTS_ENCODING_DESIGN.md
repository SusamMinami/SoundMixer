# 实时 AC-3 / DTS Core 编码与 HDMI 码流输出设计

> 状态：Phase 0B 电视 HDMI 链路与 Process Tap 共存 smoke 实测通过；Phase 1 已贯通统一 controller、真实 burst 预填充、欠载恢复、常驻 FFmpeg 编码器和首页一键启停，尚待完整实时 controller 的硬件长稳验收与授权生产编码器
>
> 目标平台：先验证 macOS 14.2+，再评估 Windows
>
> 目标格式：AC-3 5.1 / 48 kHz、DTS Core 5.1 / 48 kHz，不包含 E-AC-3、DTS:X、DTS-HD 或对象音频

## 1. 结论

实时 AC-3 / DTS Core 编码在计算性能上可行，但系统级产品链路包含三个独立问题：

1. 将校正后的 5.1 PCM 实时编码为兼容旧功放的 AC-3 或 DTS Core。
2. 按 IEC 61937-3 / IEC 61937-5 把 AC-3 / DTS 帧封装为非线性 PCM 数据突发。
3. 以独占数字格式把数据突发交给 HDMI、eARC 或 S/PDIF，而不是交给普通 Float32 PCM 混音器。

第 1、2 项已用本机 FFmpeg `ac3` / `dca`、常驻编码进程和独立 Rust IEC 61937 packer 完成非商用实时原型。第 3 项已在 `Mac mini -> LG TV SSCR2 -> 功放` 链路完成短时独占输出和 Process Tap 共存验证；完整实时 controller 已实现，但尚未执行真实 30 分钟连续流验收。

当前测试入口位于首页右栏。`LG TV SSCR2` 已只读确认当前为 48 kHz 双声道 PCM，同时公开 48 kHz `cac3`，客户端会将其识别为 AC-3 与 DTS Core 的 IEC 61937 候选。房间校正不是启动前提：无方案时使用中性 5.1 上混，选择方案时才叠加 PEQ/FIR、Delay 和用户 EQ。测量向导仍要求逐声道可寻址的 4/6 声道 PCM，不能用源码透传替代测量。

生产版本不应直接内置当前 FFmpeg 原型，除非同时完成：

- Dolby AC-3 商业编码、专利与商标授权确认。
- DTS/Xperi 商业编码与商标授权确认。
- FFmpeg 组件许可证和分发方式审查。
- 目标电视、功放和 HDMI 链路的兼容性测试。

## 2. 为什么双声道端点仍可能承载 AC-3 / DTS

普通 PCM 和 IEC 61937 码流使用不同的数据契约：

- 多声道 PCM：操作系统和设备必须明确接受 4/6 个独立 PCM 声道。
- AC-3 / DTS 码流：压缩帧被封装进 IEC 60958/61937 双声道数字载波，由功放重新解码为 5.1。

因此，电视显示“双声道”时，确实可能仍支持 DTS 码流透传。但这不代表可以向普通双声道 Float32 PCM 流直接写入第 3–6 声道。SoundMixer 必须切换到单独的“编码码流输出”后端。

## 3. 已完成的本机可行性验证

当前开发机的 FFmpeg 7.1 包含 `ac3`、`ac3_fixed` 和 experimental `dca` 编码器。DTS 能力为：

```text
Encoder: dca (DTS Coherent Acoustics)
Capability: experimental
Sample formats: s32
Sample rates: 8–48 kHz
Layouts: mono / stereo / quad(side) / 5.0(side) / 5.1(side)
```

使用六个独立正弦信号进行 2 秒、48 kHz、5.1(side) 编码：

```sh
ffmpeg \
  -f lavfi \
  -i "aevalsrc=<six-channel-expression>:s=48000:d=2:c=5.1" \
  -c:a dca \
  -strict experimental \
  -b:a 1411200 \
  -f spdif \
  output.spdif
```

结果：

```text
DTS payload bitrate: 1411 kbps
IEC 61937 carrier bitrate: about 1540 kbps
Encoding speed: about 49.6x realtime
FFmpeg round-trip decode: passed
```

该结果只证明编码和封装性能足够，不证明 Core Audio、电视或功放可以接收该码流。

### 3.2 Phase 0B 实机结果

目标 Core Audio 设备：

```text
Device: LG TV SSCR2
Transport: HDMI
PCM: 2 channels / 48 kHz
Encoded physical format: cac3 / 48 kHz / 16-bit / 2 channels
Packet: 6144 bytes / 1536 frames
```

已实现并实测：

- 申请 HDMI hog mode，切换到 48 kHz `kAudioFormat60958AC3` physical format。
- Core Audio IOProc 输出 IEC 61937 carrier。
- 测试结束后恢复原 PCM physical format 并释放 hog mode。
- 写入前保存崩溃恢复记录；应用启动时优先尝试恢复上次 PCM 格式。
- AC-3 5.1 / 48 kHz / 640 kbps：正常解码，能听到来自不同方向的声道测试音。
- DTS Core 5.1 / 48 kHz / 1411.2 kbps：正常解码，能听到来自不同方向的声道测试音。
- 60 秒 AC-3 与 DTS 测试均完整写入 11,520,000 载波字节，无欠载；停止后格式恢复成功。
- 2026-07-28 使用稳定 ad-hoc 签名的 `com.tuningexpert.desktop` 应用完成 Process Tap + HDMI hog mode 共存 smoke。连续外部 PCM 音源在 3 秒 AC-3 独占输出期间保持非静音捕获，callback 增量 102、非静音 callback 增量 11、最大 callback 停顿 208 ms；退出后 callback 继续增长。
- 共存 smoke 写入 94 个 burst / 577,536 载波字节，结束后 `format_restored=true`、`hog_released=true`，系统输出恢复为 `LG TV SSCR2` 48 kHz 双声道 PCM。

当前结论：

```text
AC-3 receiver lock and multichannel decode: pass
DTS Core receiver lock and multichannel decode: pass
Exact FL/FR/C/LFE/SL/SR mapping: inconclusive
PCM format restore after normal stop: pass
Process Tap + HDMI hog mode short coexistence: pass
Direct Mac -> AVR HDMI: not tested
30-minute realtime stability: not tested
Crash / hot-plug / sleep recovery: not tested
```

DTS Core 的标准满码率为 1509.75 kbps。本机 FFmpeg 已验证可以生成并封装该码率；当前实机锁定结果使用 1411.2 kbps，后续产品配置可保留兼容档与满码率档。

### 3.1 Phase 0A 实现状态

当前仓库已实现：

- `crates/encoded-audio`：可替换 `SurroundEncoder` 接口、FFmpeg `ac3` / `dca` 内存管道原型。
- AC-3 48 kHz 帧头、DTS 16-bit big-endian Core 帧头和每帧采样数解析。
- IEC 61937 AC-3、DTS type I / II / III packer 与边界校验。
- AC-3 / DTS Core 编码后 FFmpeg 回读解码自检。
- Rust packer 与 FFmpeg `spdif` muxer 的逐字节对照测试。
- Core Audio output stream、当前 physical format 和 available physical formats 只读枚举。
- Tauri IPC、设备选择页源码能力检查与首页实时上混入口。

安全边界：

- 只读能力检查本身不会切换 physical format、申请 hog mode 或写入音频设备。
- 枚举到合格的 48 kHz `cac3` 后，`safe_to_stream` 表示 controller 可以在低音量确认、预填充和恢复保护下启动。
- Apple 没有公开 DTS 专用 physical format 常量；DTS Core 复用同一 IEC 60958/61937 载波候选，但最终兼容性仍由电视与功放决定。

## 4. 推荐的产品架构

### 4.1 音频数据流

```text
System applications
  -> Core Audio Process Tap or virtual output device
  -> Float32 PCM capture
  -> stereo upmix / native 5.1 bypass decision
  -> per-channel PEQ / FIR / Delay
  -> safety headroom + lookahead limiter
  -> canonical 5.1 channel order
  -> AC-3 or DTS Core encoder thread
  -> IEC 61937 packer
  -> encoded burst ring buffer
  -> exclusive Core Audio HDMI output
  -> TV/eARC passthrough
  -> AVR decoder
```

校正必须发生在 DTS 编码之前。功放收到 DTS 后只负责解码和最终音量控制。

### 4.2 标准声道顺序

SoundMixer 内部继续使用：

```text
FL, FR, C, LFE, SL, SR
```

编码器适配层负责转换为 SDK 或 libavcodec 所要求的布局。禁止仅按数组下标假设外部编码器的声道顺序。

### 4.3 线程和实时边界

编码不能运行在 Process Tap 或 Core Audio IOProc 回调中。

```text
Capture callback
  -> preallocated SPSC PCM ring

High-priority encoder thread
  -> pull exact encoder frame
  -> apply limiter
  -> encode DTS frame
  -> package IEC 61937 burst
  -> preallocated SPSC burst ring

Encoded output IOProc
  -> consume one burst period
  -> output pause burst on controlled underrun
```

要求：

- 回调中不分配内存。
- 回调中不加互斥锁。
- 编码器异常不能把原始 DTS 字节当作 PCM 播放。
- 所有队列按最大编码帧和最大 Core Audio 回调预分配。
- 欠载时输出规范 pause burst，不能输出随机数据或上一次残留。

### 4.4 PCM SPSC 队列

`crates/encoded-audio/src/realtime.rs` 已建立第一版固定容量 SPSC。队列元素是规范化后的交错 `S32LE` 样本，固定格式为：

```text
sample rate       48,000 Hz
channels          6
channel order     FL, FR, C, LFE, SL, SR
sample format     signed 32-bit little-endian
default capacity  24,576 frames = 512 ms
```

Process Tap 回调必须先完成上混、原生 5.1 旁路判断、PEQ、FIR、Delay、预衰减和限幅，再调用 `RealtimePcmQueueWriter::push_interleaved_f32()`。写入规则是整批提交：

1. 输入必须是完整六声道交错 frame。
2. 回调内只做有限值归零、`Float32 -> S32` 转换和 lock-free 批量写入。
3. 队列空间足够时，一次 release 提交整次 callback。
4. 空间不足时，整次 callback 丢弃并增加 `pcm_frames_dropped`，禁止只写一部分造成声道错位。
5. 编码线程已停止或 fault 时，新 PCM 直接返回 `RejectedStopped` 并计入丢帧，不再堆积无人消费的数据。
6. 回调内不等待编码线程，不申请内存，不写日志，不获取互斥锁。

默认 512 ms 是防止开发阶段调度抖动导致立即溢出的容量上限，不是目标延迟。正式流启动后应通过预填充水位和持续消费把正常占用保持在约 64–100 ms；长期接近容量上限本身就是故障信号。

### 4.5 编码线程

core crate 保留两类接口：

- `spawn_realtime_encoder(Box<dyn SurroundEncoder>)`：同步离线/测试编码器。
- `spawn_streaming_realtime_encoder(Box<dyn StreamingSurroundEncoder>)`：常驻编码器，分离 `submit_pcm()` 与 `try_receive()`，允许编码器内部存在有限 pipeline latency。

两者都返回 PCM writer、IEC burst reader 和线程 handle，并只消费完整编码帧：

```text
AC-3       1,536 samples/channel = 32.000 ms
DTS type I   512 samples/channel = 10.667 ms
```

线程执行顺序：

```text
wait until one exact PCM frame is available
  -> pop six-channel S32 PCM
  -> call replaceable SurroundEncoder
  -> validate returned frame metadata
  -> parse AC-3/DTS frame headers again
  -> build and validate IEC 61937 burst
  -> move fixed-size burst slot into burst SPSC
```

约束：

- 当前线程以 500 μs 默认轮询间隔等待输入；macOS QoS / realtime scheduling 尚未接入。
- burst ring 满时编码线程保留当前 burst 并等待，不允许丢 burst 或覆盖旧数据。持续背压最终会使 PCM ring 满，并由 PCM 丢帧计数暴露故障。
- 编码、帧解析或封装失败会进入 `Faulted`，保存 `last_error` 并停止继续生产 burst。
- 离线 `FfmpegPrototypeEncoder` 仍按任务启动子进程；实时工程链使用单会话单进程的 `FfmpegPersistentEncoder`。
- 常驻 FFmpeg 使用独立 stdin 提交和 stdout 帧解析线程，避免管道交叉背压；低延迟配置下 32 帧连续输入实测 AC-3 保留约 3 帧、DTS Core 保留约 8 帧内部 pipeline。
- 常驻 FFmpeg 只用于本机工程验证，正式产品仍必须替换为获得授权的原生编码器或 SDK。
- 当前 packer 在编码线程上仍使用临时 `Vec`；它不影响音频回调实时性，但生产优化应进一步复用编码输出和 packer scratch。

### 4.6 burst ring、所有权与水位

burst ring 的元素不是任意字节片段，而是一个完整 `Iec61937BurstSlot`：

```text
maximum slot bytes  8,192
default slots       64
slot metadata       codec / data_type / period_samples / valid_length
```

`8,192` 字节覆盖 DTS type III 的 `2,048 samples * 4 carrier bytes`，同时覆盖 AC-3 的 6,144 字节和 DTS type I 的 2,048 字节。默认 64 slot 对 AC-3 约为 2,048 ms，对 DTS type I 约为 683 ms；这同样只是容量上限，不是启动预填充目标。

内存所有权保持单向：

```text
Process Tap callback
  owns PCM producer

Encoder thread
  owns PCM consumer
  owns burst producer

Encoded output IOProc
  owns burst consumer and current partial-burst offset
```

任何 endpoint 都不共享可变 `Vec`。诊断只通过原子计数读取：

```text
pcm_frames_queued / consumed / dropped
pcm_high_water_frames
encoded_frames
burst_high_water / burst_queue_full_waits
output_audio_bytes / output_pause_bytes / output_pause_bursts
encoder_errors / last_error
```

`EncodedStreamingController` 已按实际 burst ring 水位预填充，而不是根据已提交 PCM 推算：

```text
AC-3 prefill target       2 bursts = 64 ms
DTS type I prefill target 6 bursts = 64 ms
prefill timeout           8 s
```

只有 `reader.queued_bursts()` 达标后才写恢复记录、申请 hog mode、切 physical format 并启动 encoded IOProc。单元测试已使用真实常驻 AC-3/DTS 编码器验证两档水位都能达到；目标值仍需结合真实调度抖动和功放锁定时间调整。

### 4.7 macOS capture-only 接线实现

当前 `RealtimeProcessor` 为线性 PCM 输出设计，假设 Process Tap 输入、DSP 声道和 AUHAL 输出声道数相同。`LG TV SSCR2` 在 PCM 模式只公开 2 声道，而 encoded encoder 固定需要逻辑 5.1，因此不能把现有 `output: &mut [f32]` 直接传给六声道 PCM writer。

实时码流路径已新增独立 `EncodedCaptureProcessor`，保留现有线性 PCM `RealtimeProcessor` 行为，并显式拆分输入/处理/输出声道边界：

```text
Process Tap input channels       2
StereoUpmixer logical output     6
PEQ/FIR/Delay processors         6
RealtimePcmQueueWriter input     6
physical PCM replay channels     0 while encoded IOProc owns HDMI
```

已实现：

- 为每个 callback 预分配 `maximum_frames * 6` 的上混和校正 scratch。
- 双声道输入先扩展为 `L/R + 4 个零辅助声道`，再复用 `StereoUpmixer`、PEQ、FIR、Delay 和预衰减。
- `sm_process_tap_start(..., replay_pcm_output)` 为普通 EQ 传 `1`，为 encoded capture 传 `0`。
- capture-only 模式保留 Process Tap 和 Aggregate Device，但不创建 AUHAL output unit，也不向原 PCM ring 写数据。
- `EncodedCaptureDiagnostics` 独立记录输入峰值、非静音 callback、queued/dropped callback 与 frame。
- 单元测试已验证 8 个双声道 callback 可经过 2 入 6 出 DSP、PCM SPSC 和编码线程，生成可由 validator 接受的 AC-3 IEC 61937 burst。

仍待完成：

- 原生 5.1 捕获旁路要在输入源确实提供六个离散声道时单独设计；不能依据 encoded HDMI 的双声道 carrier layout 判断内容布局。
- macOS 14/15 capture-only Aggregate 是否能在 30 分钟运行、睡眠和热插拔期间持续提供时钟，仍需签名应用实测。
- 原生 5.1 输入捕获和 30 分钟硬件稳定性仍未验收。

## 5. 新模块边界

Phase 0A 已新增：

```text
crates/encoded-audio/
  src/lib.rs
  src/ffmpeg.rs
  src/iec61937.rs
  src/realtime.rs          # PCM SPSC、编码线程、固定 burst slot 和 pause reader
src-tauri/src/encoded_audio.rs
src-tauri/src/macos_process_tap.rs       # EncodedCaptureProcessor 与 capture-only engine
src-tauri/native/macos_process_tap.mm    # Process Tap / Aggregate 与可选 PCM replay
src-tauri/native/macos_encoded_output.mm # fixture 输出和持续 burst provider IOProc
```

实时 PCM 队列、常驻编码线程、burst reader、capture-only Tap、native provider IOProc 与统一 controller 已经建立。`EncodedOutputStream` 用 RAII 保证 Rust burst reader 在 native IOProc 停止前保持固定地址，停止时由 C++ 统一销毁 IOProc、恢复 PCM physical format 并释放 hog mode。首页 `UpmixControlPanel` 已接入状态、启动和停止 IPC：校正方案为可选参数；无方案时创建无 PEQ/FIR/Delay 的中性六声道上混 profile，有方案时才叠加保存的房间校正与用户 EQ。面板自动探测 HDMI physical format 与本机编码器，要求低音量确认，显示真实 burst 预填充和运行诊断，并在会话运行时锁定设备切换。剩余工作是显式 `channel_map`、硬件长稳测试和授权生产编码器。当前核心编码接口：

```rust
pub trait SurroundEncoder: Send {
    fn input_format(&self) -> EncoderPcmFormat;
    fn frame_samples(&self) -> usize;
    fn encode(
        &mut self,
        pcm: &[i32],
        encoded: &mut Vec<u8>,
    ) -> Result<EncodedFrameInfo, EncodeError>;
}

pub trait StreamingSurroundEncoder: Send {
    fn submit_pcm(&mut self, pcm: &[i32]) -> Result<(), EncodeError>;
    fn try_receive(
        &mut self,
        encoded: &mut Vec<u8>,
    ) -> Result<Option<EncodedFrameInfo>, EncodeError>;
}

// 正式产品传输方式仍待接入：
pub enum OutputTransport {
    MultichannelPcm,
    Ac3Bitstream,
    DtsCoreBitstream,
}
```

编码器实现保持可替换：

```text
LicensedAc3Encoder
LicensedDtsEncoder
FfmpegAc3PrototypeEncoder
FfmpegDcaPrototypeEncoder
```

## 6. Core Audio 输出方案

### 6.1 能力探测

不能只读取设备总声道数。需枚举每条输出 `AudioStream` 的：

```text
kAudioStreamPropertyAvailablePhysicalFormats
kAudioStreamPropertyPhysicalFormat
```

Phase 0A 已返回完整 ASBD/range、当前格式、AC-3 transport 候选和只读安全状态。`kAudioDevicePropertyHogMode` 的获取与切换留在 Phase 0B，在用户明确确认低音量实机测试前不会申请设备独占。

```rust
pub struct EncodedCapabilities {
    pub device_id: Option<u32>,
    pub device_name: String,
    pub formats: Vec<EncodedPhysicalFormat>,
    pub has_encoded_physical_format: bool,
    pub supports_ac3_transport: bool,
    pub supports_dts_transport: bool, // 可复用 IEC 61937 候选，仍依赖接收器
    pub dts_receiver_test_required: bool,
    pub safe_to_stream: bool,         // controller 安全门下允许启动
}
```

Apple 公开提供 `kAudioFormat60958AC3`，但没有可直接依赖的公开 DTS 专用格式常量。因此必须枚举真实设备的 physical formats，并用已知 DTS 测试流验证，不能把 AC-3 格式标识硬编码成 DTS 支持。

### 6.2 直接 Process Tap 方案

现有架构的短时共存 smoke 已通过：

```text
Process Tap captures and mutes system PCM
  -> AC-3 or DTS Core encoder
  -> physical HDMI stream in hog mode
```

2026-07-28 的签名应用实测表明，物理 HDMI 被当前进程独占并切换 encoded physical format 时，Process Tap 仍能持续捕获外部应用的非静音 PCM。因此实时原型默认继续复用 Process Tap，不先引入 VB-Cable。该结论目前只覆盖 3 秒 AC-3 fixture，尚未证明 30 分钟运行、欠载、睡眠或热插拔稳定性。

后续仍必须验证：

- 30 分钟连续编码期间 callback、非静音 PCM 和队列水位是否稳定。
- 退出 hog mode 后系统声音和实时处理链是否立即恢复。
- 睡眠、切换采样率和 HDMI 热插拔后是否能恢复。

### 6.3 虚拟音频设备方案

若 Process Tap 与独占 HDMI 不能稳定共存，生产架构必须改为：

```text
System default output
  -> SoundMixer virtual AudioServerPlugIn device
  -> SoundMixer encoder service
  -> exclusive physical HDMI bitstream output
```

优点：

- 系统应用始终向可控 PCM 设备输出。
- 物理 HDMI 可以由编码服务独占。
- 捕获和输出时钟边界清晰。

代价：

- 需要 Audio Server Plug-in 或 Driver Extension。
- 安装、卸载、签名、公证和系统升级兼容成本明显增加。
- 默认输出设备切换和异常恢复必须单独设计。

## 7. IEC 61937 封装

DTS Core 使用 IEC 61937-5 数据突发。Packer 必须根据实际 DTS 帧头确定：

- DTS type I / II / III。
- 每帧对应的 PCM sample count。
- payload bit length。
- 大小端转换。
- burst repetition period。
- pause burst。

禁止固定假设所有 DTS 帧都是同一种 type。

### 7.1 burst 字节结构

每个 audio data-burst 占据固定的载波时间周期。48 kHz、16-bit stereo carrier 每个 IEC 60958 frame 为 4 字节，因此：

```text
AC-3       1,536 samples -> 6,144 carrier bytes -> 32.000 ms
DTS type I   512 samples -> 2,048 carrier bytes -> 10.667 ms
DTS type II 1,024 samples -> 4,096 carrier bytes -> 21.333 ms
DTS type III 2,048 samples -> 8,192 carrier bytes -> 42.667 ms
```

基础结构：

```text
offset  size  content
0       2     Pa = 0xF872
2       2     Pb = 0x4E1F
4       2     Pc = data type / burst info
6       2     Pd = payload length in bits
8       ...   one complete encoded frame, swapped per 16-bit word
...           zero padding to the exact repetition period
```

在当前 little-endian Core Audio carrier buffer 中，Pa/Pb 实际字节为：

```text
72 F8 1F 4E
```

AC-3 的 `Pc` 低位 data type 为 `0x01`，并保留 `bsmod` 对应 burst-info；DTS type I/II/III 分别为 `0x0b/0x0c/0x0d`。`Pd` 是 payload bit 数，不是整个 slot 长度。payload 奇数字节先补齐到 16-bit word，再对每个 word 做字节交换；剩余载波周期必须全部清零。

### 7.2 ring 中保存完整 burst

编码线程只有在以下条件全部成立后才允许提交 slot：

1. 编码器返回的 frame 数量和 `EncodedFrameInfo` 一致。
2. 解析出的 `samples` 与所选 codec frame period 一致。
3. payload 能放入对应 repetition period。
4. pack 后长度等于 `period_samples * 4`。
5. preamble、data type、`Pd`、payload 和零填充再次通过 validator。
6. 总长度不超过固定 slot 的 8,192 字节。

ring 不保存裸 AC-3/DTS payload，也不保存指向编码器临时内存的指针。这样 IOProc 永远只能看到已验证的完整载波周期。

### 7.3 IOProc 分段消费

Core Audio callback 的 `mDataByteSize` 不保证等于一个 codec burst。burst reader 因此保存：

```text
current_slot
current_byte_offset
```

读取规则：

1. 只接受 4 字节对齐的 16-bit stereo carrier buffer。
2. callback 较小时，从同一个 slot 连续读取，下一次 callback 从 offset 继续。
3. callback 跨越 burst 边界时，先完成当前 slot，再从 ring 取下一个 slot。
4. callback 结束不能丢弃 slot 尾部，也不能提前开始下一个 burst。
5. 真实 burst 只在 repetition-period 边界开始，不能插入 pause burst 中间。

例如 Core Audio 每次请求 2,048 字节时，一个 AC-3 burst 会跨 3 次 callback；同样尺寸下一个 DTS type I burst 刚好占 1 次 callback。该差异不应泄漏到编码器接口。

### 7.4 pause burst 与欠载

ring 在新的 repetition-period 边界没有真实 burst 时，不能只输出全零，也不能重播上一个压缩帧。第一版 reader 输出 IEC 61937 pause data-burst：

```text
Pa = 0xF872
Pb = 0x4E1F
Pc = 0x0003
Pd = 0x0000
period = 3 IEC 60958 frames = 12 carrier bytes
bytes = 72 F8 1F 4E 03 00 00 00 00 00 00 00
```

AC-3 与 DTS 的相关 IEC 61937 部分都推荐用 3 个 IEC 60958 frame 的 pause repetition period 填充码流空洞。reader 必须先完成当前 12 字节 pause burst，才可切回新到达的 audio burst。

欠载分级已接入 `EncodedStreamingController`：

```text
single pause burst
  -> count and continue

continuous pause <= 100 ms
  -> count and allow encoder recovery

continuous pause > 100 ms, PCM drop, encoder fault or provider fault
  -> RecoveringUnderrun / RestoringPcm
  -> stop IOProc
  -> restore PCM physical format
  -> release hog mode
  -> stop capture and persistent encoder
  -> enter Faulted with last_error
```

监控线程每 20 ms 读取 capture、encoder 和 IOProc 原子诊断。真实 audio bytes 增长会重置 pause 窗口；测试覆盖 99 ms 不触发、101 ms 触发以及 audio 恢复后窗口清零。阈值仍必须通过真实电视和功放验证。

### 7.5 启动和停止时序

启动：

```text
start Process Tap and DSP
  -> start encoder thread
  -> fill PCM ring
  -> wait for burst prefill target
  -> acquire HDMI hog mode
  -> switch physical format
  -> start encoded IOProc
```

停止：

```text
stop accepting new PCM
  -> optionally drain complete queued audio bursts
  -> finish current carrier period
  -> emit bounded pause tail
  -> stop and destroy IOProc
  -> restore original PCM physical format
  -> release hog mode
  -> stop encoder thread and clear both rings
```

发生设备断开、编码器 fault 或连续欠载时不执行无限 drain，应立即进入有超时上限的恢复路径。

应优先复用经过验证的封装实现，或以 FFmpeg `spdif` muxer 生成的字节作为 golden fixture 对照。

## 8. 编码器选择

### 8.1 生产推荐：授权 SDK

商业发布优先与 DTS/Xperi 确认：

- DTS Core 或 DTS Interactive 实时编码 SDK 是否仍对桌面软件授权。
- 每份软件、每台设备或收入分成的授权模型。
- DTS 名称、Logo 和功放锁定提示的商标使用规则。
- 中国大陆和全球分发范围。
- 是否要求官方兼容性测试或认证。

在获得书面许可前，界面不能把实验编码器宣传为 DTS 认证产品。

### 8.2 原型：FFmpeg DCA

优点：

- 当前源码仍提供最多六声道 DCA encoder。
- 本机性能远高于实时要求。
- `spdif` muxer 已支持 DTS type I/II/III。
- `FfmpegPersistentEncoder` 在一次 streaming session 内只启动一个 FFmpeg 进程。
- PCM 提交与编码帧接收分离，stdout 由独立线程持续解析，避免 stdin/stdout 交叉背压。

限制：

- 编码器被 FFmpeg 标记为 experimental。
- 本机 FFmpeg 构建启用了 GPL 组件，不能直接打包进闭源商业应用。
- 即使使用最小化 LGPL 构建，DTS 专利、商标和商业编码授权仍需独立确认。
- 兼容性和音质不能等同官方 DTS Interactive SDK。
- 低延迟 CLI 参数仍存在内部 pipeline：本机 32 帧测试中 AC-3 约 3 帧，DTS Core 约 8 帧。

FFmpeg 只适合作为链路验证工具，不应作为首版商业交付承诺。

## 9. 状态机与故障恢复

```text
Idle
  -> Priming
      start persistent encoder
      start capture-only Process Tap
      wait for actual burst watermark
      write recovery record
      acquire exclusive HDMI
  -> Streaming

Streaming
  -> RecoveringUnderrun
  -> RestoringPcm
  -> Idle / Faulted
```

关键规则：

- 未通过接收器 DTS 锁定测试前，不允许进入 Streaming。
- 任何格式切换失败都必须恢复原 physical format 和 hog owner。
- 崩溃恢复文件记录原设备格式、设备 ID 和模式。
- 启动时检测上次异常退出并先恢复 PCM。
- 连续欠载超过 100 ms、任何 PCM 丢帧、编码器 fault 或 provider fault 都自动停止码流并恢复 PCM。
- 手动停止和异常停止都按 `IOProc -> physical format/hog -> capture -> encoder` 顺序回收。
- DTS 模式下系统音量控制不可依赖 HDMI PCM 音量；数字增益必须在编码前完成，最终音量由功放控制。

## 10. 用户流程

设置页增加“输出传输方式”：

```text
自动
多声道 PCM
DTS Core 5.1（实验）
```

DTS 模式首次启用：

1. 选择物理 HDMI/S/PDIF 设备。
2. 扫描 encoded physical formats。
3. 提示用户把功放音量调低。
4. 发送规范 DTS 静音或低电平声道测试。
5. 要求用户确认功放显示 `DTS`，而不是输出噪声。
6. 逐声道验证 FL/FR/C/LFE/SL/SR。
7. 测量附加音频延迟并保存到该设备配置。

如果电视不支持 DTS passthrough，界面应明确建议：

```text
Mac -> AVR HDMI input -> TV
```

而不是继续重试或忽略设备能力。

## 11. 延迟预算

目标预算：

```text
Process Tap / virtual device block    5–20 ms
Current STFT upmix                    about 43 ms
PEQ/FIR/Delay                         profile dependent
DTS frame + queue                     20–45 ms
Receiver decode                       device dependent
Expected total                        about 80–150 ms
```

系统级视频无法由 SoundMixer 普遍延迟，因此必须：

- 在 UI 显示预测总延迟。
- 支持按设备保存用户测得的 A/V offset。
- 验证播放器和电视能否通过 lip-sync 功能补偿。

## 12. 分阶段实施

### Phase 0A：安全基础设施（已完成）

- [x] 枚举 output stream encoded physical formats。
- [x] 用 FFmpeg `ac3` / `dca` 编码 5.1 / 48 kHz 内存测试信号。
- [x] 实现 AC-3、DTS type I / II / III IEC 61937 packer。
- [x] 与 FFmpeg `spdif` muxer 逐字节比较。
- [x] FFmpeg 往返解码。
- [x] Tauri IPC 和只读工程诊断 UI。
- [x] 禁止切换 physical format 或向设备写码流。

### Phase 0B：真实码流输出与短时共存（电视 HDMI 链路已通过）

fixture 输出不做实时编码；额外使用外部连续 PCM 音源验证 Process Tap 在短时独占输出期间的存活和非静音输入。

- [x] 独占 `LG TV SSCR2` 并切换 48 kHz `cac3` physical format。
- [x] 播放 AC-3 / DTS IEC 61937 逐声道 fixture。
- [x] AC-3 与 DTS 均被功放解码，并产生稳定的多方向声音。
- [x] 正常停止后恢复 PCM physical format 与 hog mode。
- [x] 稳定签名应用下完成 Process Tap + HDMI hog mode 3 秒共存 smoke。
- [ ] 使用更明确的识别信号确认六声道精确顺序。
- [ ] 验证 Mac 直连 AVR。
- [ ] 验证崩溃、HDMI 热插拔、睡眠恢复和强制终止。

通过条件：

```text
direct HDMI to AVR: pending
LG TV passthrough: AC-3/DTS multichannel decode pass
normal stop recovery: pass
Process Tap + HDMI hog mode short coexistence: pass
crash/hot-plug recovery: pending
```

### Phase 1：实时编码上混原型

- [x] 建立固定容量 PCM SPSC、可替换编码线程和 IEC burst SPSC。
- [x] 建立 8,192 字节固定 burst slot、分段 reader、pause burst 和原子诊断。
- [x] 新增 2 入 6 出的 `EncodedCaptureProcessor`，复用上混、PEQ、FIR、Delay 后接入 PCM writer。
- [x] 增加 capture-only Process Tap，不创建 PCM AUHAL output unit。
- [x] 将 burst reader 通过固定地址 provider 接入独立 encoded Core Audio IOProc 句柄。
- [x] 增加统一会话 controller、真实 burst 水位预填充、100 ms 连续欠载升级和 PCM 自动恢复。
- [x] 接入单会话单进程的持久 AC-3/DTS FFmpeg 工程编码器。
- [x] 增加完整队列/捕获/编码/输出状态 DTO，并接入首页一键启停控制台。
- [ ] 将 FFmpeg 工程编码器替换为获得书面授权的生产编码器。
- 复用已通过短时共存 smoke 的 Process Tap；接入现有上混、PEQ、FIR 和 Delay。
- 若长时间运行或异常恢复出现同设备 Tap 与 hog mode 冲突，再使用已安装的 VB-Cable 分离系统 PCM 输入与物理 HDMI 输出。
- 测试 30 分钟连续输出、CPU、欠载和 A/V 延迟。

### Phase 2：系统级捕获

- 默认使用已通过短时共存 smoke 的 Process Tap + hog mode。
- 若长时间测试中 Tap 停止或其他应用失去输出，转向虚拟音频设备。
- 接入现有上混、PEQ、FIR、Delay 和方案管理。

### Phase 3：产品化

- [x] 首页统一原生多声道 PCM 与 HDMI 源码上混入口，提供预设、编码格式、安全确认、预填充、故障和停止反馈。
- 换成获得授权的生产编码器。
- 完成商标、许可证、第三方声明和兼容性测试。
- 建立真实电视/功放矩阵。
- 将通过兼容性矩阵的设备从工程预览升级为正式支持。

## 13. 验收标准

功能：

- 功放在 2 秒内稳定显示所选 AC-3 或 DTS 格式。
- 六个声道逐一对应，不串音。
- 原生 5.1 和上混 5.1 都能编码。
- 停止 DTS 后 PCM 输出可恢复。

稳定性：

- 连续 2 小时无爆音、无失锁、无队列增长。
- HDMI 热插拔后不会输出原始 burst 噪声。
- 睡眠恢复失败时安全停机并恢复 PCM。

性能：

- Encoder thread 平均 CPU 低于单核 20%。
- 无音频回调堆分配和互斥锁。
- 编码队列维持在 2–4 帧目标范围。

音频：

- 编码前峰值保护不削波。
- 5.1 channel-map golden test 通过。
- IEC 61937 payload 可由 FFmpeg 和至少两台真实功放解码。
- A/V 延迟可测量、显示并按设备保存。

## 14. Go / No-Go 门槛

只有以下条件全部满足才进入商业实现：

```text
[ ] Dolby 书面确认 AC-3 编码、专利和商标授权路径
[ ] Xperi/DTS 书面确认编码器和商标授权路径
[ ] 至少一个官方或获准生产编码器
[ ] Mac 直连 AVR 的 encoded stream 输出通过
[ ] 至少两条 TV eARC/ARC 链路通过或明确列为不支持
[ ] Process Tap + exclusive output 可共存，或虚拟设备方案获批
[ ] 崩溃和热插拔恢复不会输出数字噪声
[ ] A/V 延迟满足产品目标
```

若授权或系统级捕获不可行，保留当前多声道 PCM 方案，不发布 DTS 功能。

## 15. 参考

- [Apple Core Audio](https://developer.apple.com/documentation/coreaudio)
- [Apple `kAudioFormat60958AC3`](https://developer.apple.com/documentation/coreaudiotypes/kaudioformat60958ac3)
- [FFmpeg DCA encoder source](https://ffmpeg.org/doxygen/trunk/dcaenc_8c_source.html)
- [FFmpeg IEC 61937/SPDIF implementation](https://ffmpeg.org/doxygen/trunk/spdif_8h.html)
- [IEC 61937-5 DTS bitstream transport](https://webstore.iec.ch/en/publication/6134)
- [DTS legal and patent notices](https://dts.com/patents-legacy/)
