# 调音软件桌面端

<!-- impeccable:product-schema 1 -->

## Platform

web

Vue 与 Three.js 界面运行在 Windows 和 macOS 的 Tauri 桌面应用中。

## Users

使用电脑音响的用户，需要查看当前输出的校正状态、调整已有方案，或配合手机完成测量并生成校正。

## Product Purpose

用户打开软件就能识别当前音响系统和正在生效的方案。查看方案、调整音色和测量时，用户始终能对照同一套音响布局理解操作对象。

## Capabilities and Constraints

- 固定听音位与全屋覆盖使用不同测量流程。具体步骤由 src/models/workflow.ts 定义。
- 设备连接方式、音箱布局和可用输出声道是不同概念。布局示意不能证明设备支持逐声道输出。
- 方案的选中、应用与系统旁路状态需要分别表达。保存、应用、上混沿用现有账户权限和平台能力。
- 延用“选择你的音响类型”右侧已有的音响模型与空间布局。曲线和结果可叠加在同一场景之上。

## Evidence on Hand

- src/models/speakerLayouts.ts 定义布局和声道映射。
- src/components/SpeakerLayout3D.vue 提供空间示意、声道检查与高亮。
- src/views/Welcome.vue 和 src/views/Complete.vue 包含方案管理与校正操作。
