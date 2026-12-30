# 上混高频修复场景策略

用户要求电影优先保持音画同步，Music 与 Ambient 可使用原有按需高频修复，
Cinema 强制关闭全部上混高频修复，包括内置 harmonic fallback。保留唯一高质量
FFT2048 上混算法与音乐/氛围的用户修复偏好，不改模型权重。

## 策略与入口

- `UpmixConfig::effective_hf_restore_enabled()` 是唯一运行时场景判定：
  `(Music || Ambient) && 用户偏好`。保存的 `hf_restore_enabled` 仍然是
  用户偏好，不随电影场景清零。独立非上混 HF API 不受此场景策略影响。
- DSP core 的 harmonic exciter 仅在有效场景构造和运行。Cinema 即使旧方案
  保存了 HF=true，也不产生 harmonic 或 neural 修复。
- 离线预览、Windows APO VST 配置行、macOS PCM upmix router、
  Windows AC3/encoded processor 都使用相同判定；电影新链路不会创建 HF 流。
  Windows APO 的输出配置写 HF=0，但保存的方案偏好保持原值。
- 两个 UI 入口（实时上混控制板、方案上混设置）电影显示关闭且禁止点击，
  提示音乐、氛围可用；切回允许场景恢复原偏好。
- 实时控制板原有模式选择 busy/isRunning 禁止修改不变。正常操作先停止
  上混、切场景、再次启动，Cinema 重新建链后无 HF 附加延迟。
  Windows 通过写入新的 APO/VST 配置、独立 encoded 路径重新开始；
  macOS 通过 PCM router 重建。实际外部宿主是否遵守重启/PDC 仍需真机验收。

## 外部 VST 实时参数防护

VST 参数原先只写 AtomicFloat，真正 FFT/模型 rebuild 仅发生于新建、resume、
采样率变化。此次从下一 callback 应用轻量场景/增益等控制，不重建 FFT 或神经
模型。Cinema 或 HF-off 禁止已存在的神经补偿：`disable_repair()` 是一次性
停止当前延迟会话的模型 worker，立即丢弃未播放的 HF wet 队列并使用既有
对齐的 dry 样本；加载中结果作废，模型 Session 后台释放。已经进入上混输出
队列的上一场景音频会自然排完，并非突然修改宿主延迟。

当外部宿主不正常 resume 而热切 Cinema 时，保留先前向宿主申报的 HF 固定延迟；
不会在 callback 删除/新增 29ms 或改变 wet/bypass 对齐。切回 Music/Ambient
时，原偏好仍保存，但该已禁用的神经会话不在 callback 中重启，正常
resume/重新建链才重新启用模型。初始没有预留 HF 延迟的场景也需要正常建链
才能新增神经修复；不存在偷偷切换延迟后造成 PDC 失步的路径。Music 和 Ambient
两允许场景直接热切时，不主动禁用已有 HF 流。

## 延迟与验证边界

影院**重新建链后**省掉当前 HF 流约 29ms 固定延迟（含其原有窗和调度预算），
不是整个电影零延迟。FFT2048 原 VST 队列仍为 44.1k 46.44ms、48k 42.67ms；
驱动、宿主缓冲、HDMI/AC3 编码等额外延迟不在该数值内。现有 FFT 质量门
已否决短窗替代，详见 `UPMIX_LOW_LATENCY_QUALITY_GATE.md`。

### 已通过的离线验证

- Windows DSP core Release：39 passed / 0 failed / 2 manual ignored。
  包括 Music/Ambient 对合成 HF 适用输入产生恢复，Cinema true/false 输出
  bit-exact、保存偏好、外部 scene 禁用后已加载模型释放、正在加载结果作废、
  同样本 dry 与固定 delay 对齐、原有识别和 lifecycle 回归。
- Windows VST common Release：2 passed / 0 failed。4.0/5.1 ×
  Music/Cinema/Ambient × 偏好 on/off，实际 `vst::HostBuffer` callback
  中 wet 与原生 multichannel bypass 脉冲位置均符合 `initial_delay`，
  Cinema 新建链路无 HF stream/额外延迟，热切不断开固定 PDC，
  正常 resume 重新建立允许场景。
- Vue TypeScript typecheck 通过。
- Windows Tauri locked Release（完整编译 3m06s）：2 passed / 0 failed。
  真实 Windows encoded processor + 测试 AC3 sink 的无设备六场景矩阵，
  以及 APO VST 配置行的有效 HF 场景矩阵均通过。macOS PCM 已使用同一 Rust gate，
  尚未在 Mac 或物理设备上做入口验收。

复现：

    cargo test --offline --release --manifest-path crates/dsp-core/Cargo.toml --features neural-hf --lib -- --test-threads=1 --nocapture
    cargo test --offline --release --manifest-path crates/upmix-vst-common/Cargo.toml -- --test-threads=1 --nocapture
    cargo test --locked --release --manifest-path src-tauri/Cargo.toml --features test-entitlement hf_scene_policy -- --test-threads=1 --nocapture
    npm run typecheck

所有合成测试不打开声卡、HDMI 或实际宿主，也不发生音频播放；无发布模型权重
或安装包修改。尚需最终产品中手动重启三个场景、验证旧偏好恢复、
宿主 PDC/电影音画同步以及真实系统 GPU/CPU 占用。
