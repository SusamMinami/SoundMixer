# 高频修复（HF Restore）模型说明

本目录是可选的神经网络高频修复模型，供上混前处理使用：

- `north-star-hf-44k.onnx` + `north-star-hf-44k.onnx.data`：输入 `wave`（单声道 44.1 kHz float32，任意长度），输出 `enhanced`（同长度）。
- 用途：预测有损音源（低通截断）缺失的高频段，并按自适应门控在 11 kHz 以上补回；不改变低频内容。
- 网络结构：north-star 风格的频域注意力 U-Net（base 32、depth 4、约 880 万参数），STFT 1024 / hop 256，44.1 kHz 训练。
- 权重来源：使用 Lercas/north-star（Apache-2.0）的训练管线在 CC 许可音乐语料上本地自训，非官方预训练权重。
- 集成：`crates/dsp-core/src/hf_neural.rs`（ONNX Runtime 推理、重采样、62.5 ms 窗 50% 重叠相加；实时路径使用固定延迟的输出队列）。

## 回退行为

- 模型文件缺失或加载失败时，Windows VST 与内置上混路径自动回退到 `crates/dsp-core/src/hf_restore.rs` 的谐波激励实现（移植自 paradoxfist-audio-player，MIT）。
- 用户开关仍为 `UpmixConfig.hf_restore_enabled`，界面与 VST2 `HF` 参数保持原有语义。

## 许可

- 模型训练管线参考：Lercas/north-star，Apache License 2.0（见 `THIRD_PARTY_NOTICES.md`）。
- 自训权重：随本应用一起分发；训练语料为 CC 许可音乐，不包含原曲。
- 推理运行时：ONNX Runtime（MIT）。
- Windows 运行时说明：ONNX Runtime 以静态库链接（DirectML 构建），需要系统自带 `DirectML.dll`（Windows 10 1903 及以上内置）；缺失时按回退行为处理。macOS 构建为可选 `neural-hf` 特性，默认不启用。
