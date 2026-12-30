# Android 0.4 观看中切换线路与节点 Implementation Plan

> **For agentic workers** Use superpowers:subagent-driven-development to implement this plan task-by-task.

**Goal** 从 Android 观看设置切换直连或中转，并在一次审批下使用双方保存的其他节点。

**Architecture** 共用 Windows 0.10.10 的节点握手和 0.3.6 服务端，Rust 保持旧线路至新节点首帧解码成功，Compose 显示实际线路、选择和错误。切换仅在当前会话有效。

**Tech Stack** Tokio、mesh-protocol、sodiumoxide、JNI、Kotlin、MediaCodec、Material 3。

**Spec** `docs/superpowers/specs/2026-12-29-android-native-viewer-design.md` 多节点切换，`design/android.html` 线路选择。

## Global Constraints

- Android API 31–37，0.4.0 版本码 4，沿用现有服务端与原生协议。保留 0.3 旧配置、自动回退、网页观看和生命周期行为。
- 采用当前未提交工作区快照，禁止 Git 写操作。新节点只从本次会话内已保存并启用 P2P 的配置选择。

## Review Focus

- 方向密钥、一次审批、旧线路和新线路的加密计数相互独立。
- 未支持切换、未知节点、超时、拒绝不影响原观看。
- 旧帧和过期解码回调不能确认新节点，未成功试播必须回退。
- 保留直连路径，丢弃过期响应，暂停、后台、退出不产生多余视频拉取。
- 同名地址、不同公钥、旧配置和网页通道不误选，横竖屏均可操作。

### Task 1: 共享节点协议

- [x] 测试 Node 地址端口及公钥匹配、无效输入、重复配对。将 `client/core/src/nodes.rs` 中平台无关的部分抽至 `protocol/src/nodes.rs` 并在 `protocol/src/lib.rs` 导出，保留 Windows 状态和 FFI。可将已有 base64.workspace 移入协议依赖并最小更新 Cargo.lock。
- [x] 暴露 `mesh_protocol::nodes::{Node, Candidate, CAPABILITY, SUPPORTED, FAILED, OFFER, OFFER_SIZE, PROBE, COMMIT}`。`Node::parse(address:&str,key:&str)->Option<Node>`，`Node::register(self,tag:Vec<u8>)->Result<(Endpoint,UdpSocket,Vec<u8>)>` 异步返回端点、UDP 和完整 offer。异步 `nodes::wait_for_peer(ep:Endpoint,udp:UdpSocket,offer:Vec<u8>,auth:Keys)->Result<Candidate>` 和 `nodes::accept(node:Node,offer:Vec<u8>,auth:Keys)->Result<Candidate>`，`Keys` 为原始 kx 会话密钥对，`Candidate` 公开 wire 和 keys。保持原有校验与超时，共用验证流程。Windows 检查信任列表后才可 accept。
- [x] `cargo test -p mesh-protocol` 和 Windows 原有双节点切换测试验证。

### Task 2: Android 线路调度

- [x] 在 `client/Android/native/tests/cases/paths.rs` 增加手动线路、重复切换、未支持、失败回退、旧确认和双节点测试。检查 0.3 自动回退和 WSS 兼容。
- [x] `client/Android/native/src/{paths,session,pull,bridge}.rs` 实现原生线路保活、切换和候选试播。注册期间保留当前传输，新线路通过原授权及自身验证、探测后试播。成功收到新解码输出才发 COMMIT，失败重新拉取原线路关键帧。区分原始授权和新线路密钥，失败、过期回调及退出有界处理。
- [x] 实现以下 JNI 接口并执行 `cargo test --workspace --locked`、Clippy、双 Docker 节点联调。

### Task 3: 观看端界面与解码确认

- [x] 在 `client/Android/app/src` 先测线路选择、可选节点、状态解析、失败、暂停和实际节点显示。原生 `NativeSession` 新增实例方法 `network():String`、`route(mode:Int):Boolean`、`switchNode(index:Int,host:String,key:String):Boolean`、`decoded(trial:Long,ok:Boolean):Unit`，对应私有 @JvmStatic external `nativeNetwork`、`nativeRoute`、`nativeSwitchNode`、`nativeDecoded`，均首参 handle:Long。保留 nativeStart、status 原签名。nativeNext 改为 Long，正值低32位为长度，高32位为该帧的试播编号（0普通帧），负值与0沿用原码。`Result.Frame` 带 trial:Long。仅试播解码器真实首次输出时回传成功，解码失败反馈 false 并等待回退 Layout，不中止原会话。按帧绑定编号，避免旧输出确认。Layout 事件在每次实际换路前发出。
- [x] `network()` 返回空格分隔的 `mask mode supported active pending trial [error]`。mask 位1直连、2中转、0网页或未连接。mode 0自动优先直连、1直连、2中转。supported 为 0/1 表示分享端支持切节点，active 为当前中转节点配置索引（-1 表示最初配置），pending 为目标索引（-1 空闲），trial 为正试播编号或0，末尾是可选中文错误。用 Playback 轮询与变更通知更新 ViewerModel，不改服务器持久化。切换时显示进度和失败信息。直连显示原节点，已切中转显示对应节点。仅允许可用线路、支持切换时已保存且启用 P2P 的不同节点；同地址端口公钥按规范化去重并保留原索引。切换期间或暂停禁用重复操作，网页不显示切换控件。
- [x] 在竖屏、窄横屏与宽横屏都提供线路和节点选择入口，遵循项目中文样式，保留缩放及画质等操作。更新 `client/Android/app/build.gradle.kts` 版本。运行 `bash gradlew testDebugUnitTest --console=plain`。
- [x] 更新 README 和 NOTICE，Android `test lintDebug assembleDebug assembleRelease connectedCheck`，核对实际播放、签名、对齐和交付包。
