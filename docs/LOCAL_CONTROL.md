# SoundMixer 本机控制 v1

在 macOS 运行包含本模块的调音专家。CLI 使用 Python 3 标准库，离线分析另需 NumPy 和 FFmpeg。以下命令在项目根目录运行，无需安装到系统或启动第二个客户端。

## 只读查询

```sh
./scripts/soundmixer status
./scripts/soundmixer devices
./scripts/soundmixer measure latest
./scripts/soundmixer measure analyze --latest
./scripts/soundmixer measure analyze --latest --levels
```

设备用返回的 id 选择。channels 表示 PCM 声道数，supports_ac3_transport 表示码流能力。status 返回应用 PID、页面、上混面板和码流运行状态。面板中的 cuts 是试听配置，是否正在输出另查 upmix.phase。

analyze 离线读取本地文件，可将 --latest 换成 WAV 路径。分析某次测量时优先用 measure status 返回的 path，防止误读旧文件。--latest 按修改时间取最近一份，不区分位置。缺少扫频时会返回非零退出码。相对电平以 300–3000 Hz 前置左右均值为基准，频响以各自中频归零。uncalibrated_db 仅供计算，不能作为声压级。

## 手机测量

1. 在首页执行 `./scripts/soundmixer measure pair --device 'LG TV SSCR2'`，手机扫码授权麦克风。
2. 用 `./scripts/soundmixer measure status` 检查 can_prepare，再执行 `./scripts/soundmixer measure prepare --position center`。位置可选 center、front、back、left、right。
3. 现场确认转码器为 5.1、前置已选转码器输入、音量低，手机放在耳位，勾选界面确认。切换码流可能出现瞬态声。
4. ready 为 true 后执行 `./scripts/soundmixer measure start --position center`。命令仅报告启动，轮询 measure status，等待 busy 为 false 并检查 path 和 error。不要自动重试播放。
5. 继续 prepare 下一点，或 `./scripts/soundmixer measure finish` 断开手机并返回首页。

## 临时试听

日常从首页启动 HDMI 码流上混或 macOS 多声道 PCM 上混时，首个非静音帧开始约 6 秒渐入。临时试听（包括空 cuts）、本地控制试听、声道核对和测量不加渐入。请先调低功放音量。

在首页准备一份独立的 AC-3 上混配置，默认关闭 LFE。此操作会改变应用内选项，不更改系统输出，不保存或覆盖校正方案。

```sh
./scripts/soundmixer upmix prepare --device 'LG TV SSCR2' --preset movie \\
  --cuts '{"C":{"trim_db":-3},"SR":{"peaks":[{"hz":135,"db":-3,"q":3}]}}'
./scripts/soundmixer status
```

预设为 music、movie 或 ambience。FL、FR、C、SL、SR 可设置 −12 至 0 dB 的 trim_db 和每路最多四个峰值滤波器。每个滤波器允许 30–16000 Hz、−9 至 0 dB、Q 0.3–10。省略 --cuts 重新准备可清除所有临时调整。修改前应停止正在运行的上混。临时调整只作用于本次配置的上混输出，原始手机扫频仍走未校正的测试路径。

确认播放器输出到系统默认设备或指定的 --source，调音专家输出到 HDMI，转码器设为 5.1，调低音量并在界面确认后，才可运行以下启动命令。命令返回 accepted 后应检查 status 中的错误、phase 和回调计数。停止命令仅针对编码上混。

```sh
./scripts/soundmixer upmix start --device 'LG TV SSCR2' --preset movie
./scripts/soundmixer upmix status
./scripts/soundmixer upmix stop
```

## 本机协议

默认 Unix socket 为 `~/Library/Application Support/com.tuningexpert.desktop/control/v1.sock`。控制目录 0700，socket 0600。同一用户下的本机进程可以调用，未开放 TCP 控制端口。每连接一条 UTF-8 JSON 请求，换行结尾，最大 16384 字节。CLI 使用 --socket PATH 指定测试服务。控制方法使用点分隔，参数为同名字符串，cuts 为序列化的 JSON 对象字符串。离线 analyze 不走 IPC。

```json
{"v":1,"id":"sample-1","method":"measure.status","params":{}}
```

响应回传 v、id 和 ok，成功包含 result，失败包含 error。CLI 正常退出为 0，服务端拒绝为 1，参数或通信失败为 2。超时后先查状态。不要将接口转发到局域网。协议测试可运行 `python3 scripts/test-soundmixer-cli.py`。

## 故障排查

- 如果一直停在 priming 且回调为 0，先确认播放器实际输出与音频来源一致，再检查 macOS 是否正在请求调音专家的系统音频录制权限。本地临时签名重新构建后，系统可能重新请求授权。手机麦克风授权与系统音频录制授权相互独立。
- 若输出为 faulted，先记录 last_error，再用 upmix stop 恢复空闲状态。若正在等待系统弹窗，原生音频调用可能需要等待弹窗处理后才能完成清理。
- 遇到超时先读 status。已提交启动请求不代表已进入 streaming。输入、编码和输出计数持续增长才能确认码流正在传输，物理音箱是否正确发声还需现场确认。

## 独立立体声来源

macOS 未指定来源时，启动瞬间读取系统默认输出作为 PCM 来源，保持 HDMI 目标不变。运行中不会自动切换。Mac 上混面板只显示来源与目标的连接关系。若两者相同，独占码流可能中断采集。

如有独立的 48 kHz 双声道输出设备，可在 upmix prepare 和 upmix start 两条命令中都传入同一个 --source 参数。以 VB-Cable 为例，先将播放器输出设为 VB-Cable，再执行准备命令并检查 status 的 panel.source。CLI 不会改动系统默认设备。

```sh
./scripts/soundmixer upmix prepare --device 'LG TV SSCR2' --source 'VB-Cable' --preset movie
# 现场检查设备和音量并勾选确认
./scripts/soundmixer upmix start --device 'LG TV SSCR2' --source 'VB-Cable' --preset movie
```

实际输入见 upmix status 返回的 capture_device、non_silent_callbacks、input_peak。观察 output_pause_bytes 相对 output_bytes 的增量可判断是否出现补空。最近完整 2 秒内补空占比超过 20%、连续欠载超过 100 ms 或输出回调停止超过 500 ms 时会自动停止。排查时关注 Core Audio 处理超时，开发构建也要对实时 DSP 和 FFT 启用优化。

### LG TV SSCR2 实机对照

macOS 15 上实测，直接采集同一台 LG HDMI 设备再切到 AC-3 时，补空占比超过 20%，触发自动停止。启用开发构建优化后，使用独立 48 kHz VB-Cable 来源，HDMI 输出 AC-3，连续 90 秒未出现采集丢帧、编码错误或补空。测试使用外部播放器定向发送 PCM，系统默认输出未改变。该结果只覆盖短时传输，不证明所有扬声器位置和声压正确。

以下命令准备这套无低音炮的临时电影试听设置。准备前先停止当前上混。平时让播放器向 VB-Cable 而非 LG 发送立体声，调音专家保持选中 LG 作为码流输出。

```sh
./scripts/soundmixer upmix prepare --device 'LG TV SSCR2' --source VB-Cable --preset movie \
  --cuts '{"C":{"trim_db":-3},"SR":{"peaks":[{"hz":135,"db":-3,"q":3}]}}'
```

## MCP 和单次音量确认

运行 `./scripts/soundmixer mcp` 使用本地 stdio。Codex 注册命令为 `codex mcp add soundmixer -- "$PWD/scripts/soundmixer" mcp`，已注册的环境无需重复添加。新会话可发现工具。MCP 协议消息仅走标准输入输出，不监听网络端口。MCP 只开放固定命令，录音分析只允许最新录音。运行中的桌面应用提供硬件和测量控制，离线分析可独立执行。

- `status`、`devices` 查询应用和设备。
- `measure_pair`、`measure_prepare`、`measure_start`、`measure_status`、`measure_finish` 管理手机测量。`measure_latest` 与 `measure_analyze` 用于结果检查。
- `upmix_prepare`、`upmix_start`、`upmix_status`、`upmix_stop` 操作编码上混。
- `tone_play`、`tone_status` 操作原生 AC-3 单声道测试。

仅在现场人员已明确确认低音量并同意本轮播放后，才能在该条播放命令中加 `--confirm-low-volume`，MCP 对应参数为 `confirm_low_volume: true`。此参数表示调用方声明，不是身份认证。同一 macOS 账户下的进程可访问接口。这个值不会保存到界面，不会改变音量，不能跳过设备、准备状态或并发检查。未传时，启动上混与测量仍检查界面的勾选。独立测试音必须显式确认。不要对超时的播放命令做自动重试。

### 逐声道核对

先停止上混。为避免错误判断，只让一条 AC-3 输入声道携带测试音，绕开立体声上混和临时 EQ。每次测试前后分别保留 2 秒和 1 秒编码静音，另有淡入淡出。格式切换仍有可能产生冲击声。下面两条命令分别用于发起和查询。

```sh
./scripts/soundmixer tone play --device 'LG TV SSCR2' --channel FL --duration 3 --frequency 600 --level -48 --confirm-low-volume
./scripts/soundmixer tone status
```

声道可选 FL、FR、C、SL、SR。音调时长 1–10 秒，频率 200–2000 Hz，峰值 −60 至 −30 dBFS，均为整数。MCP 的 tone_play 需要全部参数，CLI 默认 3 秒、600 Hz、−48 dBFS。启动返回 running，查询同一个 test_id 的 completed 或 failed。completed 表示载波写入完毕、设备已恢复，扬声器实际位置需现场听辨。

### 静音待机

HDMI 上混开启后，连续全零输入约 2 秒且滤波尾音排空后，跳过 FFT 和逐声道 DSP。编码器确认连续静音码流相同且没有非静音帧待处理后复用静音数据，保留 HDMI 连接，首个非零输入自动恢复。通过 `upmix status` 查看 silence_bypass 和 encoder.silent_bursts_reused。持续底噪或音频抖动可能使输入达不到全零。完全释放 HDMI 请使用 `upmix stop`。
