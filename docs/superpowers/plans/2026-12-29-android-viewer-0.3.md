# Android 0.3 P2P Implementation Plan

> **For agentic workers:** Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task.

**Goal** 让安卓观看端与 Windows 分享者一次批准后优先直连，在线路中断后恢复画面，兼容网页分享。

**Architecture** 从桌面端抽取 `mesh_protocol::transport`。Android 复用现有 Pull、JNI 和解码链，按实际线路显示状态。保留显式 WSS 入口，避免身份验证失败后降级。

**Tech Stack** Rust、Tokio、libsodium、Kotlin、Compose 和 MediaCodec。

**Spec** `docs/superpowers/specs/2026-12-29-android-native-viewer-design.md` 第 0.3 阶段的直连与网络部分。

## Global Constraints

- 兼容服务端 0.3.6 和 Windows 0.10.10，默认端口 21116，中转端口加一。保留 WebSocket 兼容模式，单次观看只发送一次审批。
- 保留 API 31 到 37，中文，原有应用 ID。以当前工作区为基线，保留暂存区。

## Review Focus

1. 验证公钥、challenge、session 和分线路 proof 后才能传媒体。
2. 直连不可达或服务端强制中转，仍可用同一票据。
3. 已直连后断路或静默，备用通道保活，换路丢弃旧帧并重取关键帧。
4. 后台和取消期间不得重启拉流或留下任务。
5. 旧配置迁移、Android 17 局域网权限、线路标签需可验证。

### Task 1: 共享原生配对

- [x] 在 `protocol/src/transport.rs` 先加回环配对测试，验证错误响应、强制中转、线路身份及超时边界。运行 `cargo test -p mesh-protocol` 验证缺失行为。
- [x] 从 `client/core/src/session.rs` 和 `client/core/src/video.rs` 抽出平台无关握手、NAT、直连和中转，供两端调用。保留桌面注册、房间、切节点和采集语义。
- [x] 暴露 `transport::Endpoint::resolve(hostname: &str, port: u16, pk: Public)`、`ep.symmetric().await -> bool` 和 `ep.connect(req: Msg, symmetric: bool, host: bool, on_sent: impl Future<Output = ()>, on_approved: impl Future<Output = ()>).await -> anyhow::Result<([Option<Wire>; 2], (kx::SessionKey, kx::SessionKey))>`，成功发送后才开始等待批准。已验证线路顺序为直连、中转，公钥及分享 ID 由调用者验证。拒绝错误清晰可读。
- [x] 执行 `cargo test --workspace --locked` 及 `cargo clippy --workspace --all-targets --locked -- -D warnings`，回归已有 Windows 中转测试。

### Task 2: Android 网络调度

- [x] `client/Android/native/tests/` 覆盖接收、断开和静默回退、暂停、退出，检查升代和 RTT 清零，运行 `cargo test --locked -p android-native`。
- [x] 在 `client/Android/native/src/{session,pull,bridge}.rs` 复用原有队列与命令循环，按线路隔离加密状态、心跳和空闲期限。优先直连，有已验证备线时自动回退。JNI `nativeStart(origin:String,id:String,host:String,key:String)`，host/key 均空走 WSS。状态首行末尾附 `direct`、`relay` 或 `web`，切换先送 Layout 通知。
- [x] 用本机节点和受控分享端实测一次批准后强制中转、P2P 和途中回退。

### Task 3: Android 接入和交付

- [x] 先测 `client/Android/app/src/` 下 ServerProfiles、StreamInfo、NativeSession 和 Compose 观看流程。验证旧配置、线路切换、模式保存和 Android 17 授权流程。
- [x] 通过 ViewerModel、Playback、NativeSession 接入任务 2 的 JNI，`NativeSession.start(origin:String,id:String,host:String="",key:String="")`。新增配置默认优先 P2P，旧记录沿用网页模式。显式网页模式按 HTTPS 证书验证。统计显示实际线路，切换时重建解码器。
- [x] 更新 `client/Android/app/build.gradle.kts` 为 0.3.0（3），检查 `README.md` 及许可说明，运行 `bash ./gradlew test lintDebug assembleDebug assembleRelease connectedCheck`，验证签名、对齐、设备安装和播放。
