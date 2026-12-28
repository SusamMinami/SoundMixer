# 第三方代码声明

## HF Restore（高频修复 DSP）

- 来源：paradoxkagami/paradoxfist-audio-player — `crates/paradoxfist-dsp/src/hf_restore.rs`
  https://github.com/paradoxkagami/paradoxfist-audio-player
- 移植文件：`crates/dsp-core/src/hf_restore.rs`
- 修改：去除了 nightly 的 `as_chunks`/`as_chunks_mut`，改用稳定 API `chunks_exact`/`chunks_exact_mut`，并补充归属注释。
- 许可：MIT License

```
MIT License

Copyright (c) 2026 paradoxkagami

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## north-star（高频修复训练管线参考）

- 来源：Lercas/north-star — 神经网络训练与推理管线（`backend/app/services/ml`）
  https://github.com/Lercas/north-star
- 用途：参考其频域注意力 U-Net、退化/门控/损失实现，用于自训 `models/north-star-hf-44k.onnx` 权重；本项目分发的权重为本地自训结果，非官方权重。
- 许可：Apache License 2.0（详见上游仓库 LICENSE）。

## ONNX Runtime

- 来源：microsoft/onnxruntime，经 `ort` / `ort-sys` 2.0.0-rc.15 以静态库方式链接进 Windows 版上混插件与客户端。
- 许可：MIT License。
