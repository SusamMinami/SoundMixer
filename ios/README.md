# 调音大师 iPhone 采集端（开发版）

打开 `RoomCapture.xcodeproj`，选择 RoomCapture、自己的签名团队和 iOS 16 以上真机。工程通过 Swift Package Manager 引入本地 Scanner 和固定版本的 WebRTC。模拟器无法验证 ARKit 和 LiDAR。此工程独立于原有 Flutter 目录。

1. 电脑新建测量，停在连接手机页。用应用内扫码器读取电脑配对码，或粘贴完整链接。核对主机名，确认二维码来自自己的电脑后再连接。局域网使用系统已信任的 HTTPS 证书，云端默认使用 mobile.samluo.top。
2. 在听音位正上方对准前方地面并确认。缓慢环扫，让音箱顶部和左右边缘入镜。支持深度的设备使用连续帧估计箱体位置。柜子、遮挡和反射可能干扰识别。
3. 非 LiDAR 设备或扫描遗漏时，选声道，从箱体正面依次采集左上角、右上角。若射线落在后墙，取消或补测，网页还提供卷尺录入。核对水平距离、箱顶高度、朝向和耳高后再发送。电脑收到摆位后才继续。
4. 在电脑登录，或在应用选择游客。点击开启麦克风后，电脑可以监听及测量，后续操作在电脑上完成。切换设备、音频中断或进入后台时请重新配对。不要向陌生主机发送音频。
5. 在固定听音位测量完成后查看电脑上的建议线框和位移、转向提示。几何和延时冲突时先检查声道及功放延时。

## 验证

在装有完整 Xcode 的 Mac 上从仓库根目录运行：

```sh
swift test --package-path ios
xcodebuild -project ios/RoomCapture.xcodeproj -scheme RoomCapture -destination 'generic/platform=iOS' CODE_SIGNING_ALLOWED=NO build
node --experimental-strip-types --test scripts/test-*.mjs
```

无签名构建只验证编译。真机仍需测试初次授权、跟踪中断、配对断开、测量音频丢帧、双角点与自动结果误差。现有合成深度测试不能证明真实房间精度。详细计划见 [ARKit 方案](../docs/ARKIT_CAPTURE_PLAN.md)。
