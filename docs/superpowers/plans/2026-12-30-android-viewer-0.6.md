# Android 0.6 真机渲染与低延迟 Implementation Plan

> **For agentic workers:** Use superpowers:subagent-driven-development for implementation and independent review.

**Goal** 在华为 NOH-AN50 上减少视频合成开销，测量 1080p60 与 90 两档的真实呈现节奏。

**Architecture** 通过 MediaCodec 输出到独立 SurfaceView，使用当前解码器的渲染回调确认首帧。兼容路径保留原 TextureView 时间戳校验。沿用原生只读会话与控制协议。

**Tech Stack** Kotlin、Compose、MediaCodec、SurfaceFlinger、Rust JNI。

**Spec** `docs/superpowers/specs/2026-12-29-android-native-viewer-design.md`，本轮以 0.5 真机测量和用户确认的 0.6 渲染及低延迟方向为准。

## Global Constraints

Android API 31 起，保持授权、试播、遮罩和手势语义。只在当前工作区本地修改，保护暂存区和手机数据。性能目标为 60 档 58 Hz、90 档 85 Hz、解码争取 10 ms 以内，以实测为准。

## Review Focus

- 迟到回调不得揭开旧画面。
- 新表面、暂停及切换线路正确清零。
- 回调缺失时恢复兼容播放。
- 保留缩放、横竖屏、浮窗与退出。
- 统计分清解码、渲染回调和系统呈现。

### Task 1: 解码器输出

- [x] 在 `client/Android/app/src/test/java/local/nativebridge/AnnexBTest.kt` 验证延迟帧在超过 10 ms 后仍能及时排空且保留 3 秒超时。先观察失败再实现。
- [x] 修改 `client/Android/app/src/main/java/local/nativebridge/AvcDecoder.kt`。公开 Surface 构造器末尾新增默认 `onRendered: ((Long, Long) -> Unit)? = null` 和 `renderHandler: android.os.Handler? = null`，在指定 Handler 回调帧 PTS 纳秒和渲染时间纳秒。释放和重建时屏蔽失效回调。保留低延迟与普通硬解、软解回退和试播提交语义。优化超出 10 ms 后的等待，避免长期高频空轮询。
- [x] 从 `client/Android` 运行 `bash gradlew testDebugUnitTest --tests local.nativebridge.AnnexBTest`，核对调度和错误恢复。

### Task 2: 真机视频层与统计

- [x] 在 `VideoTransformTest.kt`、`VideoScreenTest.kt` 覆盖帧归属、帧率采样、回调缺失及新表面遮罩，保留现有旋转、缩放和暂停用例。
- [x] 在 `Playback.kt`、`ViewerModel.kt`、`VideoScreen.kt` 接入独立视频层、首帧确认和兼容路径，按目标帧率给系统提示。在 `VideoStats.kt` 区分解码输出与渲染回调。
- [x] 更新 Gradle 版本 0.6.0 (6) 和 README，独立审查后运行 `bash gradlew test lintDebug assembleDebug assembleDebugAndroidTest assembleRelease`。
- [x] 通过指定真机安装并运行 instrumentation，使用本地加密测试图测量视频图层与应用窗口，验证全屏、切线路和后台恢复，核对打包签名并清理。

## 实测方法与兼容性

华为 NOH-AN50，Android 12 API 31，1344 × 2772，60/90 Hz，海思 H.264 硬解。通过 ADB 反向转发连接本机节点、独立的测试分享端和备用中转，按客户端请求速率循环发送 60 帧 OpenH264 动态图。90 FPS 档模拟传输和解码负载，源素材以 60 FPS 生成。0.5 的观测对象为包含 TextureView 的应用窗口，0.6 读取 `dumpsys SurfaceFlinger --latency` 中独立视频层的实际呈现列，去重、排除未完成的时间戳后，以首尾时间差计算频率。两版的图层和测试线路有差异。

每个会话优先使用 SurfaceView。渲染提示仅允许系统无缝切换，硬解提示失败可重试普通模式。解码器重建时重新等待当前首帧，处于后台时取消回退计时，在前台持续 1.5 秒收不到渲染确认才使用 TextureView。时间戳调度最多提前 20 ms，实际出画时间由系统决定。解码耗时从接收端交帧计到取出解码输出，排除后续呈现等待。网络、采集与编码耗时另测。

设备回归包含双色测试画面的边界和暂停遮罩像素检查、回调丢失后的旋转和恢复、首帧等待中切后台、同尺寸参数集变化、帧率上限 90→60→90。`test`、`lintDebug`、`assembleDebug`、`assembleDebugAndroidTest`、`assembleRelease` 通过，51 项 JVM 测试，华为真机与 API 31、37 模拟器各 33 项通过。Lint 13 条警告。签名为 Android Debug，Release 产物未签名。

## 0.6.0 交付包测量

| 场景 | 解码输出 FPS | 视频层 Hz | 帧间隔 P95 | 页面解码耗时采样 |
|---|---:|---:|---:|---:|
| 1080p60 竖屏 | 59.98 | 55.18 | 33.38 ms | 11.7 ms |
| 1080p90 竖屏连续 30 分钟 | 89.92 | 86.08 | 11.31 ms | 9.4、9.0 ms |
| 1080p90 横屏全屏 | 90.01 | 85.99 | 11.26 ms | — |
| 1080p60 切后台 4 秒后恢复 | 60.05 | 57.49 | 16.89 ms | 11.2 ms |

竖屏 90 档连续去重得到 155,122 个呈现时间戳，1,796 个完整解码反馈窗口，期间没有重新发起拉帧代次。首尾一并计入系统滚动窗口约 1,802 秒。最长帧间隔 1,013 ms。一次反馈降到 1 FPS 时，分享端累计发送计数只增加 2，RTT 为 156 ms，下一窗口恢复到 91 FPS。停顿原因仍需同时记录发送与接收时序。每分钟采样一次，电池 28～29°C，系统热状态 0，PSS 约 91～114 MiB。测试端一小时到时退出，客户端返回重试页面，随后新会话验证一次审批下直连、中转、直连以及前后台恢复。

其他场景的视频层采样依次约为 24.39、21.33 和 21.83 秒，解码输出按对应播放阶段去掉起始两个反馈窗口后计算，两个统计区间不完全重合。90 档达到 85 Hz 目标，60 档仍低于 58 Hz，60 档解码读数高于 10 ms。真实公网、Windows 桌面采集到屏幕显示的端到端时延及其他厂商设备待测。

交付 `dist/PictrelMesh-0.6.0-Android-debug.apk`，38,521,428 字节，SHA-256 `0bd0f57db3ce6f1475f68f8253894fa9591e0b745a27aabb4931af51db236a1c`。
