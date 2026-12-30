# Android 0.7 P0 Implementation Plan

> **For agentic workers:** Use superpowers:subagent-driven-development for module review.

**Goal** 从 Windows 采集到 Android 渲染的端到端估算，按 RTT 与抖动调节在途请求、减少突发恢复和改善 60 FPS 呈现。

**Architecture** 加密探测协商后，帧附带单调采集时间，观看端按同一路径近期低 RTT 样本映射时钟。渲染回调按 PTS 匹配。保持原来的请求和媒体加密格式，旧端原样回显探测即可。

**Tech Stack** Rust、Kotlin、MediaCodec、SurfaceView，API 31 起。

**Spec** 既有原生观看端设计及 0.6 真机结果，按用户指定的四项 P0 验收。

## Global Constraints

保留授权、加密、试播和暂停遮罩。禁止修改用户暂存区、上传或发布。只用本地工具，采用现有依赖。手机仅用指定序列号，按哈希核对调试配置。

## Review Focus

- 旧 Windows、Android、Web 客户端及空帧兼容。
- 切路、旧代次、暂停及迟到回调不能串帧。
- 没有可靠时钟、时钟跳变和时间戳越界应舍弃样本。
- 单次尖峰不扩大发送积压，持续抖动不反复请求关键帧。
- 首帧、低刷新屏、停顿和动态限帧时避免过度排队。

### Task 1: Windows 采集时间及共享协议

- [x] `protocol/src/media.rs` 新增 `pub const TIMED_FRAME: u8 = 0x80`、`pub const CLOCK_PREFIX: &[u8; 5] = b"\xffPMT7"`。Android 心跳为该前缀和高位置 1 的递增 u32 小端序号，共 9 字节。新 Windows 按当前加密连接收到这种 9 字节探测后在原样响应后附加 u64 小端单调微秒（从进程内同一基点计），共 17 字节；其他心跳原样回显。
- [x] `client/core/src/video.rs` 每条 Link 独立记录此能力，含切路和新节点。EncodedFrame 在采集提交之前记同一单调时钟微秒；仅在发送已授权、当前来源、真实有载荷的帧且该 Link 已协商时，首字节或上 TIMED_FRAME，并在 Annex-B 尾部追加 8 字节 u64 LE 采集时间。空响应、暂停占位、其他客户端和未协商路径保持原协议，避免额外整帧复制。保留原校验、超时、试播逻辑。
- [x] 测试先行，覆盖旧/新探测、空帧、采集时间、不同连接及正常帧旧格式，运行 `cargo test --locked --manifest-path client/core/Cargo.toml`、相关 fmt/clippy，禁止触发用户桌面捕获，留给主会话联调。

### Task 2: Android 测时、拉流与呈现

- [x] `client/Android/native/src/pull.rs`、`paths.rs`、`session.rs`、`bridge.rs`，测试时钟估算、抖动窗口与短时积压，校验并剥除扩展，保留试播编号，按帧传递 JNI 交付时估算年龄。
- [x] `NativeSession.kt`、`Playback.kt`、`StreamInfo.kt`、`VideoStats.kt`、`AvcDecoder.kt`，测试缺测、时间戳关联、旧帧、切换恢复，优化 60 FPS 时间调度。版本 0.7.0 (7)。
- [x] 独立审查，运行 Cargo 工作区和 Gradle 构建、单元及设备测试。对照 0.6，验证真机 60 FPS、受控弱网、Windows 配套分享及兼容。更新 README，打包、核对哈希并清理。

## 验证方法

在华为 NOH-AN50 上按 1080p60 拉取本机动态测试流。ADB 反向转发只连接回环地址。对照程序原样回显 9 字节探测，覆盖旧版分享端兼容。双向各增加 30 ms，下行每 210 ms 轮换增加 0、6、12、18、24 ms，每 5 秒开头最多再延后 110 ms。按 TCP 顺序交付。统计前 55 个有效解码反馈窗口，包括起播；应用出画后用 SurfaceFlinger 以约 1 秒的间隔对独立视频层取样 55 次，合并去重实际呈现时间。两组时间范围有少量差异。

Windows 端另用本轮 Release DLL 采集全屏动态测试图，经过本机节点加密中转，由相同手机渲染。对照调整前后使用同一 Android 候选包。NVENC 显式开启 H.264 VUI 码流限制提示前，三次端到端读数为 98、105、96 ms，解码为 53.3、52.8、52.0 ms。开启后读数为 76、68、60 ms，解码为 12.0、11.1、9.8 ms。此对照属于本轮 0.7 候选包之间的设备实测。0.6 无此测量。仅验证本机路径，公网不对称延迟会影响估算。

首次 RTT 样本限制预算为 150 ms，随后最多 250 ms。连续两次未得到应答时收缩新请求窗口。发送峰值限制 38，已在途的帧可以超过正常三帧队列，扩容时检查视频总字节数不超过 16 MiB，超出限制再请求关键帧。试播重置会更新编号。切换线路或计时跳变时丢弃旧基点。

## 构建与回归

- Android API 31 及以上，`versionCode=7`。Gradle `test lintDebug assembleDebug assembleDebugAndroidTest assembleRelease` 通过。56 项 JVM 测试，华为 Android 12 真机及 Android 12、17 模拟器各 34 项设备测试。Lint 0 错误、13 条警告。APK 采用 Debug 签名，已验证签名及 16 KiB 对齐。
- Rust 工作区 92 项默认测试通过，fmt 和 Clippy 通过。另行验证 Docker 审批、中转回退、换节点、NVENC、DXVA 共 8 项通过。单独执行 `encode::integrated_round_trip` 时无法打开集显编码器，Windows 报 Intel UHD 设备禁用（代码 22）。硬件联调使用 RTX 4060 Laptop GPU。Flutter 测试 31 项通过，Windows Release 已构建。
- 交付包为 `dist/PictrelMesh-0.7.0-Android-debug.apk` 和 `dist/PictrelMesh-Windows-x64-for-Android-0.7.0.zip`。后者基于 Windows 0.10.10 的本地配套构建，带采集测时和硬编优化。使用时完整解压，运行 `pictrelmesh.exe`。

## 交付包实测

| 1080p60 受控弱网 | 0.6.0 | 0.7.0 |
|---|---:|---:|
| 系统视频层采样时长 | 59.13 s | 58.60 s |
| 解码输出均值，前 55 个有效反馈 | 54.45 FPS | 58.27 FPS |
| 额外拉帧代次，前 55 个有效反馈 | 9 | 0 |
| 实际视频层呈现 | 50.64 Hz | 52.20 Hz |
| 超过 80 ms 的帧间隔 | 24 | 16 |
| 最大间隔 | 150.25 ms | 116.97 ms |
| 间隔 P95 | 33.40 ms | 33.40 ms |

转到不额外注入延迟的本地中转后，解码输出 60.02 FPS，视频层 47.85 秒内平均 55.72 Hz，P95 33.38 ms，最大间隔 50.10 ms。60 Hz 下有短帧挤压的残留，未稳定达到 58 Hz。0.6 同设备此前独立视频层采样为 55.18 Hz，线路不同。

交付 ZIP 解压后使用其中的 Windows 核心和手机上相同哈希的 APK 实测，真实桌面动态测试图、GPU 编码、本机 USB 中转，端到端估算五次为 62、66、70、63、59 ms，中位数 63 ms。解码读数 10.6～11.5 ms。仅代表本次测试环境。Windows 回读按实际映射到的 GPU 槽记录来源时间，复用无新拷贝的缓存时跳过测时。独立复核已覆盖突发帧时序和回读归属。

- APK SHA-256 `b4060f93183770cdb7d760c79444d4991ce903f2556633e7d8a47f1c456b7da7`
- Windows ZIP SHA-256 `242eebc671ad95f45b59ac3561d494291b9fb8124393682f7dd0cc801aeff4e3`
