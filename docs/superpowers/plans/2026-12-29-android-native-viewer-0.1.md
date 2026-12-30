# Android 0.1 原生观看端 Implementation Plan

> **For agentic workers:** Use `superpowers:executing-plans` or `superpowers:subagent-driven-development` to implement this plan task by task. Check each box only after verifying its result.

**Goal**　手机通过已保存的节点和 9 位 ID 或房间链接请求观看，获批后显示 Windows 和网页分享端的真实画面，退出后释放名额。

**Architecture**　将桌面端媒体协议的公共部分提取到 `mesh-protocol`，保留 Windows 设备代码。新增 Rust 工作区成员 `client/Android/native` 负责 WSS 中转、审批、加密会话与帧调度。Kotlin 通过 JNI 管理会话，Compose 展示状态，`MediaCodec` 解码到 `SurfaceView`。

**Tech Stack**　Rust 1.89、Tokio、sodiumoxide、Kotlin、Compose Material 3、AGP 9.5.3、Gradle 9.6.0、Android NDK。计划为安卓新增 `jni`，沿用服务端的 `tokio-tungstenite 0.28` 并为客户端启用 `connect` 和 `rustls-tls-webpki-roots`。显式为 `rustls 0.23` 启用 `ring`、`std`、`tls12` 并关闭默认特性，确保客户端有可用的 TLS 实现。新增依赖须兼容 Rust 1.89，版本锁入 `Cargo.lock`。

**Spec**　[已批准的设计](../specs/2026-12-29-android-native-viewer-design.md) 第 169–179、224–236 行决定 0.1 的验收范围。

## Global Constraints

- `minSdk = 31`，`compileSdk = targetSdk = 37`。正式包只含 `arm64-v8a`，调试另支持 `x86_64`。建议应用 ID 使用 `io.github.nulijiazaizhong.pictrelmesh`，名称 `PictrelMesh`，版本 `0.1.0`，版本码 `1`。
- 只读、免登录、中文。按 `design/android.html` 的观看入口、等待、竖屏、服务器和深色画板实现。首轮只显示观看和服务器入口。固定请求 1080p60，尊重分享端上限。
- 0.1 只用现有 `/ws` 中转。HTTPS 站点须通过证书链和主机名验证。`ready` 返回临时媒体公钥，节点静态公钥只做配置格式校验和存储，界面明确说明该链路依靠 HTTPS 验证站点。协议依据见 `server/src/web.rs:84`、`server/src/web.rs:179`、`server/src/web.rs:204`。
- 0.2 再做横屏全屏、缩放、手动画质和帧率、完整分享暂停恢复界面、统计面板、多屏选择。0.1 必须正确遮挡暂停画面，处理旋转与前后台切换。P2P、会话中切换节点和发起分享留至后续。
- 下文 `A` 指 `client/Android`，`K`、`T`、`I` 分别指 `A/app/src/{main,test,androidTest}/java/io/github/nulijiazaizhong/pictrelmesh` 对应目录。Gradle 命令在 `A` 运行，Cargo 命令在仓库根目录运行。逐项记录验证结果，保留用户在 Android Studio 创建和暂存的工作。

## Review Focus

1. 房间链接指向另一个站点时，用户必须能核对目标，防止把 ID 发给当前节点。见任务 1。
2. 迟到的审批和旧视频帧不能进入下一次观看。见任务 2、3、5。
3. Windows 与网页分享端都会发送空响应和暂停标记，观看端应避免假死和残留画面。见任务 3、4。
4. 硬解初始化成功后仍可能没有首帧，需有超时和有限回退。见任务 4。
5. 旋转、后台、退出与 Surface 销毁交错时，只保留一个有效会话，退出后释放名额。见任务 5、6。

---

### Task 1　可持久化的节点和房间入口

**文件**　修改 `A/settings.gradle.kts`、`A/app/build.gradle.kts`、`A/app/src/main/AndroidManifest.xml`、`res/values/{strings,themes}.xml`。迁移原 `com/example/pictrelmeshpictrelmesh` 下的 `MainActivity.kt`、`ui/theme/*.kt` 和两组模板测试到新包。新增 `K/ServerProfiles.kt`、`K/RoomLink.kt`、`T/RoomLinkTest.kt`、`I/ServerProfilesTest.kt`。

**接口**　`ServerProfile(name: String, host: String, key: String, webOrigin: String?)`，`ServerProfile.origin(): String`，`parseRoom(input: String): Room?`，`Room(id: String, origin: String?)`，`ServerProfiles.load(): Profiles` 和 `save(profiles: Profiles): Boolean`。`Profiles` 持有配置列表和当前索引，空列表索引为 `-1`。

- [ ] 先让 `bash ./gradlew :app:testDebugUnitTest` 因缺失接口失败。覆盖以下断言及 `wrongOriginRequiresSelection`，后者要求不同源、同域异端口、多个同源配置都先提示选择。

```kotlin
assertEquals(Room("012345678", null), parseRoom("012 345 678"))
assertEquals(Room("123456789", "https://watch.example:8443"), parseRoom("https://watch.example:8443/room/123456789/?from=share"))
assertNull(parseRoom("https://user@watch.example/room/123456789"))
assertNull(parseRoom("https://watch.example/room/1234567890"))
```

- [ ] 实现纯 Kotlin 输入解析。只接受 ASCII 九位数字或 HTTPS `/room/<id>`，容许末尾斜杠，丢弃查询和片段。按协议、主机、有效端口匹配。地址沿用 `client/lib/main.dart:582` 的域名或 IPv4、端口 1–65534、默认 21116、32 字节 Base64 公钥和名称去重规则。网页地址留空取主机的 HTTPS 默认端口。保存多配置和当前索引到应用私有存储，写入失败保留之前的数据。切换目标时清空旧 ID。
- [ ] 添加 `INTERNET` 权限。以构建参数 `-ProomHost=<域名>` 为已知域名生成带 `autoVerify` 的 HTTPS `/room/` 过滤器。未设置域名时保留粘贴、系统分享 `ACTION_SEND text/plain` 入口。统一处理冷启动和 `onNewIntent`，用户确认后才发请求。域名所有者须在 `/.well-known/assetlinks.json` 声明应用 ID 和签名证书 SHA-256。任意自建域名均可通过粘贴进入。
- [ ] 重跑单元测试，设备测试 `saveSwitchDeleteReload` 验证增删改、重启、重复名称、错误公钥和删除最后一个节点。应用包名断言同步更新。

### Task 2　抽取共用媒体协议并保持桌面互通

**文件**　新增 `protocol/src/media.rs` 并在 `protocol/src/lib.rs` 导出。调整 `client/core/src/{video,session}.rs`，保留现有 Windows 构建脚本和 FFI。

**接口**　共享 `client_keys(&kx::PublicKey, &kx::SecretKey, &[u8]) -> Result<(kx::SessionKey, kx::SessionKey)>`、`proof(&[u8], u8, &kx::SessionKey) -> Result<Vec<u8>>`、`verify_proof(&[u8], &[u8], u8, &kx::SessionKey) -> Result<()>`，以及 `MediaCipher::seal(&mut self, &[u8]) -> Result<Vec<u8>>`、`open(&mut self, &[u8]) -> Result<Vec<u8>>` 和 `header(preset: u8, epoch: u64) -> [u8; 9]`。

- [ ] 在 `media.rs` 添加 `relay_roundtrip`、`reject_wrong_session`、`reject_short_packet`，先用 `cargo test -p mesh-protocol media` 确认失败。独立对端按 `server/web/video.js:29` 使用现有 libsodium API 生成测试消息，断言如下。

```rust
assert_eq!(header(0x32, 1), [0x32, 1, 0, 0, 0, 0, 0, 0, 0]);
assert!(verify_proof(&reply, &other_session, 1, &rx).is_err());
assert_eq!(receiver.open(&packet)?, payload);
assert!(receiver.open(&packet).is_err());
```

- [ ] 从 `client/core/src/video.rs:163`、`:274`、`:292` 和 `client/core/src/session.rs:291` 抽取现有认证与封包逻辑。保留直连、中转、候选节点验证的线路语义，各方向独立计数。桌面和 Android 均调用共享实现。保留原有帧长、超时和错误处理。
- [ ] `cargo test -p mesh-protocol -p pictrelmesh-core --locked` 全部非忽略测试通过，核对节点切换中候选线路仍使用原来的计数空间。

### Task 3　Rust 中转会话和拉帧调度

**文件**　修改根 `Cargo.toml`、`Cargo.lock`、`.dockerignore`、`deploy/Dockerfile`。新增 `A/native/Cargo.toml`、`A/native/src/{lib,session,pull}.rs`、`A/native/tests/relay.rs`。包名 `pictrelmesh-android`，产物 `cdylib` 和 `rlib`。服务端容器按现有 `client/core` 做法复制新成员清单并生成空 `src/lib.rs`，使工作区可解析。

**接口**　`session::run(origin: &str, id: &str, commands: mpsc::Receiver<Command>, events: mpsc::Sender<Event>) -> Result<()>`。命令为 `Suspend`、`Resume`、`Refresh`、`Stop`。事件为 `Waiting`、`Negotiating`、`Frame(Vec<u8>)`、`Blank`、`Ended`、`Error(String)`。每个会话独享有界通道，关闭通道同时取消等待中的网络任务。`Suspend`、`Resume`、`Refresh`、`Stop` 在 JNI 边界依次编码为 `1`、`2`、`3`、`4`。解码器重建和恢复时清空待投递帧，直到新 epoch 的首个可解码关键帧才允许重新显示画面。

- [ ] 先写本地回环测试 `view_approved`、`rejected_or_full`、`cancel_before_ready`、`ignore_old_epoch`，执行 `cargo test -p pictrelmesh-android` 观察失败。验证 `Origin` 与站点一致，收到 `view 012345678 <临时公钥>`，取消后事件通道关闭，过期帧和空响应均未进入解码队列。
- [ ] 生产路径限定 `wss://<authority>/ws`，设置同源 `Origin`，本地测试注入回环连接。镜像 `server/src/web.rs:179` 和 `server/web/app.js:489` 的 `view`、`ready`、`error` 顺序。校验 24 字节 session、32 字节对端公钥，通过任务 2 的中转证明后开始拉帧。审批 UI 显示 30 秒，网络等待参考服务端 40 秒上限。拒绝、满员、离线、超时和断线分别映射中文提示。
- [ ] 按 `server/web/video.js:392` 和 `:495` 实现 `pull.rs`。请求字节 `0x32`，初始 epoch 为 1。限制消息 16 MiB，验证控制包长度、帧头、在途数和 epoch。定时探测 RTT，按实测延迟调整在途上限 2–38，响应该代的帧率上限。空响应只归还请求。暂停标记发 `Blank` 并跳过占位图；屏幕列表和 JPEG 能力通告只解析边界。切后台停止拉帧，前台恢复和重新请求时更新 epoch 并清空积压，等新的关键帧。队列满时暂停新增请求，丢失参考帧则重新请求。
- [ ] `cargo test -p pictrelmesh-android --locked` 验证正常出帧、握手失败、迟到的审批、截断包、空回包、暂停遮挡、拥塞及退出。`docker build -f deploy/Dockerfile -t pictrelmesh-server:android-check .` 验证服务端仍可构建。

### Task 4　JNI、Android 构建与 H.264 首帧

**文件**　新增 `A/native/src/bridge.rs`、`A/native/build-android.ps1`、`K/{NativeSession,AvcDecoder}.kt`、`I/{NativeSessionTest,AvcDecoderTest}.kt`、`T/AnnexBTest.kt`，修改 `A/app/build.gradle.kts`、`A/native/src/lib.rs` 和 `A/app/src/main/keepRules/rules.keep`。

**接口**　`NativeSession.start(origin: String, id: String): Long`，`next(handle: Long, target: ByteBuffer, timeoutMs: Int): Int`，`command(handle: Long, code: Int)`，`close(handle: Long)`。`next` 在工作线程等至多 50 ms，返回正数表示复制到 direct buffer 的 Annex-B 字节数，`0` 超时，`-1/-2/-3/-4/-5` 依次为等待、协商、遮挡、结束、错误。`error(handle: Long): String` 返回错误文本。`AvcDecoder.attach(surface: Surface)`、`submit(frame: ByteBuffer, ptsUs: Long)` 和 `release()` 仅在同一解码线程调用。

- [ ] 先写 `startCloseTwice`、`bufferTooSmall`、`annexBThreeAndFourBytePrefixes`、`hardwareFailureUsesSystemSoftware` 和 `noOutputTimesOut`，验证重复关闭不崩溃、容量不足不写越界、缺 SPS/PPS 时等待、硬解失败后只回退一次。构建前记录缺失的 JNI 和解码入口。
- [ ] 安装 SDK 侧 NDK r28 或更新稳定版并锁定实际修订号，补齐 `rustup target add aarch64-linux-android x86_64-linux-android` 和 `cargo-ndk`。为两个 ABI 使用固定版本、核对来源和哈希的 Android libsodium 静态库。Windows 上 `libsodium-sys 0.2.7` 的默认库针对宿主机，构建脚本须逐 ABI 设置 `SODIUM_LIB_DIR` 并匹配 MSVC 构建脚本的库名，使用 NDK `llvm-readelf` 核对架构。仅对子进程设置环境变量。
- [ ] Gradle 按变体调用构建脚本，输入包括清单、锁文件和 Rust 源码，输出到 `app/build/generated` 下各变体的 JNI 目录。通过 `System.loadLibrary("pictrelmesh_android")` 加载。JNI 使用受同步保护的递增句柄注册表，取出引用后释放锁再等事件。关闭取消任务并移除句柄，过期调用返回结束。Rust 数据只在 `next` 期间复制到调用方缓冲区，拒绝非 direct buffer。保留 JNI 符号和类名。
- [ ] 按 Annex-B 起始码提取 SPS、PPS 和 IDR，构造 `video/avc` 的 `csd-0/1`，按 SPS 实际尺寸配置，输出尺寸或裁剪变化后更新比例。首选硬件解码，初始化失败、运行异常或已有关键帧但 3 秒无输出时释放并尝试系统软件解码，发 `Refresh`。再次失败显示重试。用系统编码器生成已知颜色测试帧，`PixelCopy` 核对 Surface 像素，检查黑屏和拉伸。
- [ ] `bash ./gradlew :app:assembleDebug :app:assembleRelease :app:testDebugUnitTest :app:connectedDebugAndroidTest` 通过。核对 APK 的 ABI、16 KiB 对齐、JNI 实际加载和首帧，发布签名独立处理。

### Task 5　原生观看页面和生命周期

**文件**　修改 `K/MainActivity.kt`、`K/ui/theme/{Color,Theme,Type}.kt`、`A/gradle/libs.versions.toml` 和 `A/app/build.gradle.kts`。新增 `K/{ViewerModel,WatchScreen,ServerScreen,VideoScreen}.kt`、`I/ViewerFlowTest.kt`。显式声明使用到的 Lifecycle ViewModel 和 Compose 生命周期依赖，沿用版本目录中的 Lifecycle 版本。

**接口**　`ViewerModel` 持有 `StateFlow<ViewerState>`，提供 `join(profile: ServerProfile, id: String)`、`surfaceChanged(surface: Surface?)`、`foreground(active: Boolean)`、`leave()`。一个有效句柄对应一个会话代次，界面只持有不可变状态。`ViewerState` 覆盖配置、首页、连接、等待、协商、接收首帧、观看、恢复、结束和错误。

- [ ] 先运行失败的 `rotationDoesNotRejoin`、`backgroundStopsPull`、`lateEventAfterLeave`、`freshProcessStartsAtHome`。模拟旋转后断言 `startCount == 1`，离开后迟到事件不改变首页，切后台多次只发送一次挂起。
- [ ] 按任务 1 接入服务器管理、选中节点、三位分组的 ID、粘贴和分享链接。按画板提供浅深色主题、最小 48 dp 触控区域、审批倒计时、取消、错误重试及常驻退出。竖屏上方 16:9 区域等比展示，首帧实际输出后才显示观看状态。
- [ ] ViewModel 跨旋转持有会话，Surface 销毁时停止投递并同步释放旧解码器，重建后请求新关键帧。切后台停止拉流并遮挡旧画面。若中转已断开，返回后明确提示重新申请。退出、返回键、`onCleared` 共用幂等清理。进程重启只恢复节点。用代次丢弃旧事件，避免旧会话覆盖新画面。
- [ ] `bash ./gradlew test lintDebug connectedCheck` 通过，在 API 31 和 37 模拟器核对深浅色、输入法、返回键、旋转和重启场景。

### Task 6　真实互通与交付

**文件**　更新 `README.md` 的 Android 构建、节点 HTTPS 配置、App Links 和联调说明，以及 `NOTICE`、`licenses/` 中实际分发的依赖声明。

- [ ] 在仓库根执行 `cargo fmt --all -- --check`、`cargo test --workspace --locked`、`cargo clippy --workspace --all-targets --locked -- -D warnings`。按 README 的 Windows 工具链在 `client` 运行 `flutter analyze`、`flutter test`、`flutter build windows --release`，确认共用媒体代码可构建和运行。
- [ ] 使用现有服务端与可信 HTTPS 测试节点，确认 `/ws` 保留 `Host` 和 `Origin`。对已关联域名通过 `adb shell pm get-app-links io.github.nulijiazaizhong.pictrelmesh` 检查 `verified`，从外部打开链接。另测未关联域名的粘贴入口和错误证书拒绝。
- [ ] 用 Windows 端和网页端分别建立单人房间。在 ARM64 真机以 ID 和链接加入，确认审批前无画面，批准后显示实际变化的画面，记录首帧时间、实际尺寸和解码器。用 1080p 动态内容持续观看 10 分钟，检查旋转、后台返回、断网、退出、分享结束。退出后第二位观看者立即申请并获批。另测拒绝、满员、超时、无效 ID 和软件解码回退。
- [ ] 在 `A` 执行 `bash ./gradlew test lintDebug assembleDebug assembleRelease connectedCheck`。记录 `client/Android/app/build/outputs/apk/debug/app-debug.apk` 的哈希、设备与实测结果。真机、域名验证或 Windows 回归缺项逐项列出。检查 `git status --short` 和 `git diff --check`，清理本轮临时输出。
