# Android 0.2 Implementation Plan

**Goal**　按已批准的 [Android 设计](../specs/2026-12-29-android-native-viewer-design.md) 交付 0.2.0 原生只读观看、横屏沉浸、触控缩放、可调清晰度和目标帧率、多屏切换、暂停恢复及统计。

## Global Constraints

保持 Android API 31+、中文 Material 3、现有 WSS 中转和共享加密协议，沿用 `client/Android` 已有工作文件。每个任务先写回归测试再实现，按模块独立审查，最终双模拟器互通。K 为 `client/Android/app/src/main/java/io/github/nulijiazaizhong/pictrelmesh`，B 为同级源码根下 `local/nativebridge`。0.2 不引入新依赖，不做 P2P 或分享端。默认每次观看从全部屏幕、1080p、60 FPS 开始，0 表示全部。支持 540p、720p、1080p、1440p、4K 和 15、24、30、60、90、120、144 FPS，清晰度传 0–4，帧率传实际数值。按现有设计稿 `design/android.html` 和 `design/DESIGN_SPEC.md` 的暗色观看界面实现。

## Review Focus

- 变更观看参数同一审批内换代，暂停、旋转和退出不会显示旧帧。
- 仅展示已授权的可选屏幕，单屏时收起选择，支持恢复到全部。
- 区分分享端上限与真实解码输出，暂停或无测量时显示空值。
- 全屏和触控在横竖屏均保留操作入口，缩放和平移有边界。
- 设备测试应检查真实解码和实际加密视频流。

---

### Task 1 Rust 按需拉帧与回报

- [ ] 修改 `client/Android/native/src/{pull,session,bridge}.rs`、`client/Android/native/tests/relay.rs` 及 `B/NativeSession.kt`。增加 `fun configure(quality:Int, fps:Int, screen:Int):Boolean`、`fun report(width:Int,height:Int,fps:Int)`、`fun status():String`。状态为首行 `rttMs hostFps`，未知用 -1，其余行 `id width height primary`，数字以空格分隔，primary 0/1。通过专用快照获取，勿占帧队列。使用线程安全的原生会话接口。
- [ ] 校验档位、布局和选择，按 `client/core/src/video.rs:609` 及 `server/web/video.js` 现有协议发送画质/帧率/可选屏幕请求，更新 epoch、调度、计数和关键帧，按 PMFPS001 上限拉帧。支持相同 epoch 更新布局，旧 epoch 无效；选中屏幕消失时恢复全部。支持 PMSTAT01 发送实测分辨率、帧率和 RTT；回报不能清除任何帧或触发重新配置。共享密钥和原来的计数器保持连续。
- [ ] `cargo test -p android-native --locked` 和严格 Clippy，覆盖所有档位编码、旧帧、错选屏幕、布局增减、探测、回报、暂停与恢复。

### Task 2 Kotlin 会话和统计

- [ ] 在 `K/Playback.kt`、`K/ViewerModel.kt` 和 `B/AvcDecoder.kt` 及测试中接入任务 1。原生刷新和切换重新等待 IDR，按实际输出计算 FPS、画面尺寸、输入码率和解码延迟，记录实际硬解或软解，暂停时清空旧指标。提供横屏全屏状态并在 Activity 隐藏系统栏，返回先退出全屏。更新包版本和说明。
- [ ] 新增 `K/StreamInfo.kt`，定义 `data class StreamOptions(val quality:Int=2,val fps:Int=60,val screen:Int=0)`、`data class SharedScreen(val id:Int,val width:Int,val height:Int,val primary:Boolean)`、`data class StreamStats(val width:Int=0,val height:Int=0,val fps:Int?=null,val mbps:Double?=null,val decodeMs:Double?=null,val hardware:Boolean?=null,val rttMs:Int?=null,val hostFps:Int?=null)`。`ViewerState` 新增 `options:StreamOptions, screens:List<SharedScreen>, stats:StreamStats, fullscreen:Boolean`。测试实际窗口、无数据和暂停后重置。

### Task 3 原生观看画面与触控

- [ ] 仅修改 `K/VideoScreen.kt`、新增 `K/Video*.kt` 和对应测试，按原有 `VideoScreen(state, surfaceChanged, leave, configure: (StreamOptions)->Unit = {}, fullscreen: (Boolean)->Unit = {})` 签名。调用入口由任务 2 接入。实现竖屏指标与选择器、横屏悬浮指标和工具栏。提供屏幕、画质和目标帧率即时选择，显示分享端限制、分辨率、实测 FPS、Mbps、RTT 和解码类型及耗时。未知数据清晰区分，禁用暂停中的切换。使用 `state.fullscreen` 标识沉浸模式，工具栏可隐藏和恢复，横屏悬浮窗可拖动收起展开；退出操作始终可达。
- [ ] 双指围绕手势中心缩放 1–6 倍，放大后拖动平移，边界钳制并提供重置。切屏、比例改变、旋转恢复适应状态。保持 Surface 生命周期和遮挡行为，使用可实际缩放平移的原生渲染视图，不重建会话。新增手势几何单测和 Compose 交互测试。

### Task 4 联调与交付

- [ ] 用本机测试 CA 独立副本在 API 31 和 37 测试真实网页分享，多屏与帧率回报、暂停、横竖屏、手势、退出；正常 APK 验证签名、安装和证书拒绝。
- [ ] `cargo fmt --all -- --check`、`cargo test --workspace --locked`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、Android `test lintDebug assembleDebug assembleRelease connectedCheck`。核对打包和版本，记录真机与公网验证限制。
