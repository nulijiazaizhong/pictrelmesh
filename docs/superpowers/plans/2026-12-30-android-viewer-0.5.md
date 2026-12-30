# Android Viewer 0.5 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 降低 Android 观看端帧搬移开销和等待解码输出的时间，并用同一视频比较 0.4 与 0.5。

**Architecture:** 沿用 Rust 会话、单线程 JNI 消费、MediaCodec 和 Surface。保留缓冲区所有权，按偏移读取视频负载。用短时有界的输出等待缩短网络轮询导致的延迟，避免引入异步回调跨越解码器生命周期。

**Tech Stack:** Rust、Tokio、Kotlin、MediaCodec、Gradle。

**Spec:** `docs/superpowers/specs/2026-12-29-android-native-viewer-design.md`

## Global Constraints

Android API 31+。保留加密和线路协议、试播编号隔离、真实输出才确认、后台停流及系统软解回退。保持 JNI 的长度和试播编号格式。仅在当前工作区修改，不提交。

## Review Focus

- 增量帧依赖前帧，积压时只允许跳到自带 SPS、PPS 的 IDR。
- 试播与普通帧有相同负载边界，布局消息仍先于新画面。
- 宣称支持低延迟但初始化失败的硬解码器仍能用默认参数重试。
- 输出等待必须有界，解码器排空后不忙轮询。
- 关闭及切换时过期回调不能确认新试播。

### Task 1: Rust 视频队列

- [x] 在 `client/Android/native/src/pull.rs` 增加测试，验证 `Pull::receive` 返回帧的首地址为入包地址加 9，内容与原负载一致。在队列测试中覆盖完整新 IDR 淘汰积压画面、保留 Layout、保留试播编号及增量帧按序解码。先运行 `cargo test --locked -p android-native` 观察失败。
- [x] 修改 `client/Android/native/src/{pull,session,paths,bridge}.rs` 及 `client/Android/native/tests/{relay,cases/paths}.rs`。以已有 `tokio_tungstenite::tungstenite::Bytes` 或等价安全切片按值持有解密后内存，避免 drain 导致搬移。复用 key_frame 已解析的判断，调整视频入队。保留既有容量与溢出恢复。无需新依赖。
- [x] 运行 `cargo test --locked -p android-native` 和 `cargo clippy -p android-native --all-targets --locked -- -D warnings`，常规用例通过。

### Task 2: 低延迟解码

- [x] 在 `client/Android/app/src/test/java/local/nativebridge/AnnexBTest.kt` 先验证短等待仅用于新输入后的首个输出、连续排空无需等待、初始化回退和过期回调。以 `bash gradlew testDebugUnitTest` 验证。
- [x] 调整 `client/Android/app/src/main/java/local/nativebridge/AvcDecoder.kt` 与 `client/Android/app/src/main/java/io/github/nulijiazaizhong/pictrelmesh/Playback.kt`。能力允许时设置 KEY_LOW_LATENCY，失败用默认参数重建。提交后首轮 `poll(timeoutUs: Long)` 最多等 4 ms，后续排空用零超时，避免重复轮询。首轮实验中 120 FPS 的输出 P95 为 11.89 ms。增加 `receiveTimeoutMs()`，仅在未出帧且等待不足 10 ms 时缩短网络等待到 1 ms，随后恢复 10 ms。
- [x] 用设备测试验证解码输出、播放、回退及延迟，核查吞吐。

### Task 3: 集成与交付

- [x] `client/Android/app/build.gradle.kts` 更新为 0.5.0（5），同步 `README.md`。在同一模拟器用 0.4 和 0.5 的 APK 运行本机加密视频播放对照测试。
- [x] `cargo fmt --all -- --check`、`cargo test --workspace --locked`、Clippy、`bash gradlew test lintDebug assembleDebug assembleRelease connectedCheck`，检查结果、独立审查和 APK 签名，交付 `dist/PictrelMesh-0.5.0-Android-debug.apk`。

### Task 4: 观看页面积压控制

- [x] 单机观看页面在 120 FPS 档出现频繁请求新关键帧的情况。在 `client/Android/native/tests/relay.rs` 模拟两个已排队帧和一个在途帧，验证满额时暂停请求、消费后继续原代次。`session.rs` 和 `paths.rs` 在队列有积压时为在途请求预留位置，队列排空时继续使用 RTT 窗口。复测同一页面和解码基准。

## 0.4 与 0.5 对照结果

Android 12 API 31 x86_64 模拟器，使用本机节点和临时 Rust 分享端完成加密直连。两版均通过 `Playback` 提交同一组 1920 × 1080 H.264 测试帧，使用 `ImageReader` 接收 Surface 输出。素材为 OpenH264 编码的 60 帧动态测试图，按拉取速率循环响应。每版三轮，每轮先请求 60 FPS，再请求 120 FPS。每档丢弃前两个一秒统计窗口，记录接下来八个窗口。

|请求帧率|平均解码耗时 0.4 → 0.5|提交至 ImageReader 的 P95 0.4 → 0.5|平均解码输出 FPS 0.4 → 0.5|
|---|---|---|---|
|60|14.28 → 4.03 ms|16.87 → 4.77 ms|60.00 → 59.83|
|120|10.12 → 4.04 ms|13.17 → 5.09 ms|119.67 → 118.88|

解码耗时取应用每秒统计的均值，包含提交和排队。P95 取三轮各自第 95 百分位的中位数。两档 0.5 分别记录 1440、2860 个图像时间戳。测量从接收端提交帧开始，范围止于解码输出或 ImageReader 回调。真机屏幕刷新、网络传输、采集、编码和能耗需要另测。

另在同一模拟器打开实际观看页面，直连后从 60 切到 120 FPS，各读取五次页面统计。60 档输出中位数从 60 到 60 FPS，解码耗时中位数从 17.8 到 18.5 ms。120 档输出从 80 到 75 FPS，耗时从 21.9 到 22.7 ms。每版各一次操作流程，分享端观察到的请求代次从 31 次降到 2 次，后者只在开始和切档时出现。可见页面的测试中解码耗时未见改善，120 档吞吐仍受限。
