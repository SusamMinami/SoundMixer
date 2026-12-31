# HF512 / VST 低延迟实验（2026-12-30，独立原型）

## 结论

本实验没有修改生产 HF、上混、VST 延迟字段或发布模型权重。已有按需加载
改动保持原样。用户目标是优化现有的唯一高质量模式，不增加一个降低音质的
“低延迟模式”。**目前不能直接把 FFT 2048 改成 256/512 发版**：合成实测
已发现明确的方向分离与 LFE 频响回退。下面的 <20 ms 数值是内部时钟、固定
队列与合成脉冲测量，不是声卡、APO、VST 宿主或 HDMI/AC3 端到端实测。

## 1. 现有路径的边界

HF 现版 `[2,1024]`、44.1 kHz：模型窗 23.22 ms，hop 11.61 ms。按需模型
修改为预留约 29 ms 固定 HF 延迟；Windows VST 的 `LATENCY_SAMPLES=2048`
同时指定上混 FFT/输出队列长度，`initial_delay=2048+neural_delay`。
核心上混器 `latency_samples=fft_size/2` 不等于现有 VST 真实固定队列，
不能用这个较小值替代现有 `initial_delay`。

- 44.1 kHz：VST 队列 46.44 ms，启用 HF 合计约 **75.44 ms**。
- 48 kHz：VST 队列 42.67 ms，启用 HF 合计约 **71.67 ms**。

需要分别降低 HF 与上混算法延迟。任何宿主缓冲、操作系统调度、驱动、
声卡硬件或 AC3 编码/AVR 延迟都还在这个内部数值之外。

## 2. 512窗/256 hop OLA 可行性（identity，无权重）

将 HF 推理窗单独缩短至 512 点，窗约 11.61 ms，hop 5.805 ms。1024
点检测器改为独立历史、仅用因果样本，每约 62.5 ms 探测；在合成输入从
健康切换到低通的实验中，约 104 ms 后确认激活，但这不是声卡信号延迟。
保留 OLA、相同相位重采样、固定延时及推理不及时的同样本干声回退。

| 宿主采样率 | 窗长/host帧 | hop/host帧 | input halo/host帧 | 18ms 档预留计算+调度 ms | 实测固定 HF 内部 ms | 无权重热路径 p99 ms |
|---|---:|---:|---:|---:|---:|---:|
| 44.1k | 512 | 256 | 2 | 6.349 | 18.005 | 0.007 |
| 48k | 558 | 279 | 16 | 6.042 | 18.000 | 0.102 |
| 96k | 1116 | 558 | 29 | 6.073 | 18.000 | 0.199 |
| 192k | 2230 | 1115 | 55 | 6.099 | 18.000 | 0.523 |

在 14ms HF 实验中也全部通过，保守完整热路径 p99 安全上限分别约
1.358/1.042/1.073/1.099 ms，较紧。两个延迟的双声道脉冲峰位置全部
精确为输入位置 + delay，未出现模拟欠帧；故意不运行 worker 时，迟到输出
全部为对应时间戳的干声，仍精确对齐。独立检测器没有把推理窗重新扩大。
无权重 CPU 开销不含实际 ONNX；检测窗在模型采样率侧加窗，尚需与现版
原始宿主域窗的检测效果重新对比。

## 3. 更可取的 256 past + 256 new 直出残差

独立模型分支的合成 ONNX 接口为 `wave [1,2,512]` →
`high_residual [1,2,256]`，512 输入中前 256 为过去，后 256 为新样本，
输出仅对应当前 256 点，不依赖未来模型块；它本身不要求 512 窗 OLA。
直出仍需流式输入/输出重采样 halo、保留 63-tap guard 的 31 点（0.703 ms）
线性相位对齐、固定 scheduler 预算。实验按绝对模型采样时钟映射到 host，
避免每一 hop 独立四舍五入的长期相位漂移。输出 residual 上采样使用
cutoff=min(host_rate/model_rate,1)，因此在 44.1k 及以上为 1.0。
生产现有 `StereoResampler` 调用的双向 cutoff 均为 min(model_rate/host_rate,1)，
输出上采样会扩大 halo 且可能额外低通；必须单独验证才可修改，实验未修改它。

| 宿主 | 12ms 固定 HF 实测 ms | 新输入 hop ms | input halo ms | guard+output halo ms | 保守剩余预算 ms | 全路径 p99 安全目标 ms | 无权重 p99 ms |
|---|---:|---:|---:|---:|---:|---:|---:|
|44.1k|12.018|5.805|0.045|0.794|5.374|3.805|0.027|
|48k|12.000|5.812|0.333|1.062|4.792|3.792|0.058|
|96k|12.000|5.812|0.302|1.042|4.844|3.812|0.088|
|192k|12.000|5.807|0.286|1.031|4.875|3.807|0.135|

p99 安全目标取 min(hop-2 ms, deadline budget-1 ms)，同时考虑吞吐和
首样本 deadline。12ms 档各采样率的双声道 dry、guard 后残差和 impulse
对齐测试均为零样本峰偏差，模拟固定时钟没有欠帧。模型未训练到真实音质
目标；identity / 人工残差仅验证数据通路和相位对齐。

另外用真实**合成烟雾 ONNX**做独立 CPU 测试（不接生产 Session path，不重复
模型自带的 guard）。48k、12ms 固定 HF、实际 1181 个 warm hops：
完整输入 resample / ONNX / 输出 resample+alignment 的 p99 **0.687ms**、
max **1.121ms**，超 hop/预算/p99 安全目标次数均 0；输出形状/有限值/
零 residual dry 对齐通过。256帧模拟 callback 1313次中 12 次实际 wall
deadline late，Windows sleep 唤醒 p99 **4.679ms**；串行 sample-clock
fallback 0 不代表实际 VST 独立 worker 无欠帧。生产应在真实宿主 callback
/ provider 中测长时 p99/p99.9、scheduler jitter、欠帧和 CPU/GPU 资源。
CPU 与 DirectML 都保留，按该机器完整链路测量决定，不强制优先某一后端。
8.3ms HF 紧凑实验虽然也通过 identity 几何验证，但 44.1/48k 保守 p99
安全目标仅 0.678/0.104ms，不能以一次模型平均耗时声称可靠。

## 4. 与上混 VST 队列的实测组合

用实际 `StereoUpmixer` 公共 API、同现版 VST FFT 长度的初始队列，
128 帧的合成 callback clock 重放脉冲，检测中置峰均零样本偏差。

|候选|44.1k内部 ms|48k内部 ms|
|---|---:|---:|
|512 OLA HF 18ms + FFT256|23.810|23.333|
|512 OLA HF 14ms + FFT256|19.819|19.333|
|512 OLA HF 14ms + FFT512|25.624|24.667|
|因果 residual HF12ms + FFT256|**17.823**|**17.333**|
|因果 residual HF12ms + FFT512|23.628|22.667|
|因果 residual HF8.3ms + FFT512|19.932|18.979|
|因果 residual HF12ms + FFT2048|58.458|54.667|

这仅确定内部数字延迟可行区域。变更生产 VST `initial_delay`/bypass queue
必须同时调整，且在宿主重新初始化/正确通知延迟时生效，不能播放中漂移。
host buffer 可能为 256/512帧甚至更长，实际墙钟输入至扬声器超出表格；
紧凑组合尤其不能保证物理链路 <20ms。

## 5. 缩上混 FFT 的音质门：当前不通过

测量 44.1/48k、FFT256/512/2048 的实际上混输出。使用纯合成多音、
同相/反相/单侧测试，按各自频率计算输出振幅与重构误差。48k 代表结果：

|LFE 输入频率|理论（归一化）dB|FFT256 dB|FFT512 dB|现有FFT2048 dB|
|---|---:|---:|---:|---:|
|60Hz|-0.14|-3.48|-2.40|-0.29|
|100Hz|-6.02|-6.56|-4.91|-5.73|
|160Hz|-32.86|-14.76|-14.25|-31.00|
|200Hz|-48.20|-23.51|-29.76|-47.14|
|300Hz|-76.34|-49.06|-55.48|-74.84|

|多音空间意图，幅比|256|512|2048|
|---|---:|---:|---:|
|60Hz同相，中置幅比|0.174|0.182|0.508|
|60Hz同相，左环绕泄漏|0.068|0.051|0.000|
|210Hz单左，中置泄漏|0.074|0.030|0.000|
|440Hz同相，中置幅比|0.256|0.482|0.509|

三个 FFT 的线性 ITU 下混重构相对 RMS 约 2e-8，SI-SDR 131–133dB，
**但这不能证明空间质量**（各路能量改变后仍可线性加回）。短窗
FFT256 在 48k 的频率分辨率仅 187.5Hz，FFT512 93.75Hz；同一个频带内
低频不同空间意图被混合，LFE 出现明显的高频泄漏。
256/512 候选不能直接替代生产 2048。不要提供降低质量的独立用户模式。

## 6. 单一高质量模式的下一步候选

1. 分离“分析”与“合成”的时间分辨率：低频使用过去 2048/更长因果历史
   提取稳定方向/相关性（控制信号，无未来 PCM），高频仍可短窗计算。
   但把长窗权重直接粗暴平均到 256 FFT bin 不能分辨同一 bin 中不同方向
   的音调；需要低频滤波器组/复解析分带单独合成、用短窗或快速分区作
   全频重建，确保频段合并时相位和延迟一致。
2. 按物理时间校准 steering。现版 attack/release 常数 0.32/0.10 每 hop
   更新；hop 缩小后等效时间缩短，可能造成声像快速抖动。
   候选 `a_new=1-(1-a_ref)^(hop_new_seconds/hop_ref_seconds)`，需实际
   瞬态、动态声像和相邻频率串扰验收。
3. 独立测试 LFE 因果滤波。两组四阶 Butterworth（共四 biquad）串联可将
   既有 `1/(1+(f/fc)^8)` 幅频逼近到 0.04dB 内，不需要长 FFT。
   但测得 60/80/100Hz 群延迟 10.22/12.09/11.76ms，脉冲峰约9.44ms。
   应研究低频相位、前声道与 LFE 融合、分带群延迟补偿；该候选不能
   自动保证整体 <20ms，不可把它当作免费的延迟削减。
4. 固定模型、方向、LFE、瞬态、声道/总输出响度、低端硬件和宿主的
   质量/延迟门。仅当所有非回退门达到现版或更好，再统一替换现有高质量
   模式；独立合成小模型仍需真实授权素材训练/盲听，不能作为发布权重。

## 7. 复现（Windows 本地，Rust release/offline）

以下都是独立测试文件，未修改生产代码，也不生成音频文件：

    cargo test --offline --release --manifest-path crates/dsp-core/Cargo.toml --test hf512_latency_experiment -- --nocapture --test-threads=1
    cargo test --offline --release --manifest-path crates/dsp-core/Cargo.toml --test hf512_causal_hop_experiment -- --nocapture --test-threads=1
    cargo test --offline --release --manifest-path crates/dsp-core/Cargo.toml --test upmix_low_latency_quality_experiment -- --nocapture --test-threads=1
    # Set HF512_SYNTHETIC_ONNX to the standalone synthetic-only ONNX; never the production weight.
    cargo test --offline --release --manifest-path crates/dsp-core/Cargo.toml --features neural-hf --test hf512_causal_hop_experiment actual_synthetic_onnx_cpu_paced_causal_hop_integration -- --ignored --nocapture --test-threads=1

前三个分别 3/3、2/2、3/3 测试完成；最后一个使用独立合成 ONNX 的 CPU
端到端内部 sample-clock 测试 1/1。质量实验的测试“通过”表示测量可运行、
数值合法、下混不变，并不表示短 FFT 的质量门通过。
