# PictrelMesh

Windows 客户端 0.3.2 兼容 0.3.0 客户端和 0.1.0 自建服务端。从 0.2.x 或更早版本升级时，请同时更新分享端和观看端。

一对一的 Windows 主屏分享工具。分享者每次都要确认请求，观看端可以缩放和全屏。两端使用同版本的 PictrelMesh。自建服务器在一个进程内完成设备注册、连接协商和中转。

## 源码目录

| 路径 | 内容 |
| --- | --- |
| `client/lib`、`client/windows` | Flutter 界面和 Windows 窗口 |
| `client/core` | 屏幕采集、编解码、授权和会话管理 |
| `server` | 设备注册、连接协商和中转服务 |
| `protocol` | 两端共用的消息定义和编解码 |
| `deploy` | Dockerfile 和 Compose 配置 |

## 在 Linux x64 上部署

准备 Git、Docker Engine 和 Docker Compose v2 或更新版本。首次部署可直接克隆本仓库并构建镜像。

```sh
git clone https://github.com/nulijiazaizhong/pictrelmesh.git
cd pictrelmesh/deploy
docker compose up -d --build
docker compose logs pictrelmesh-server
```

使用预构建的离线包 `PictrelMesh-Docker-amd64.zip` 时，在解压目录直接运行以下命令。压缩包内的 Compose 与源码版共用服务名和卷名。

```sh
docker load -i pictrelmesh-server.tar
docker compose up -d --no-build --pull never
docker compose logs pictrelmesh-server
```

日志中找到 `Public key` 并复制完整 Base64 公钥。给双方提供同一个可达域名或 IPv4 和公钥，第一次配置时通过可信渠道核对。公网部署在防火墙、安全组和路由器上按需放行下表中的流量。仅在局域网内使用时可限制来源网段。

| 主机端口 | 用途 |
| --- | --- |
| 21116/UDP | 分享注册与心跳 |
| 21116/TCP | 会话协商、网络检测、获取源码 |
| 21117/TCP | 中转与第二路网络检测 |

默认客户端地址示例为 `share.example.com`。需要改端口或强制中转时，在 `compose.yml` 同一目录创建 `.env`，例如

```ini
MESH_PORT=32000
MESH_RELAY_PORT=32001
ALWAYS_USE_RELAY=Y
```

两个主机端口必须连续，第二个为第一个加一。再次执行 `docker compose up -d --no-build --pull never`，防火墙改用 `32000/TCP+UDP`、`32001/TCP`，客户端填写 `share.example.com:32000`。`ALWAYS_USE_RELAY=N` 表示优先尝试直连，遇到对称 NAT 或直连失败会转入中转。强制中转时每路画面都占用服务器上下行带宽。

## 使用 Windows 便携版

1. 在 Windows 10/11 x64 解压整个 `PictrelMesh-0.3.2-Windows-x64.zip`，运行 `pictrelmesh.exe`。首次启动填写服务器地址和公钥。齿轮按钮可修改设置，配置保存在 `%APPDATA%\PictrelMesh\server.json`。
2. 点击「开始分享」，复制本次 9 位分享 ID 给对方。观看者选择「观看屏幕」，输入 ID 并点击「请求观看」。
3. 分享者核对请求后点击「允许观看」。画面包括主屏上的窗口、通知和光标，优先使用 DXGI 桌面复制，无法使用时回退到 GDI。画面采用 H.264 软件编码，支持最高 3840×2160，目标帧率最高 144 FPS。观看端用滚轮缩放、拖动平移、F11 切换全屏、Esc 退出全屏。
4. 点击「停止分享」或「退出观看」结束会话。拒绝、超时、断开、锁屏或关闭后，重新开始需提供新的分享 ID 并再次批准。应用只传输画面与必要的协议消息。

## 切换主题

点击主窗口右上角或观看工具栏的「切换主题」，选择「深色模式」「浅色模式」或「跟随系统」。默认跟随 Windows 的应用模式。切换立即生效，偏好保存在 `%APPDATA%\PictrelMesh\theme.txt`，重启后自动恢复。主题只影响本机客户端界面，观看画面保留原色。

## 观看时切换线路、画质和帧率

画面左上角的悬浮窗可以拖动。点击箭头收起为当前线路和往返延迟，点击底部心电图按钮可以隐藏或显示。全屏时也能操作。线路菜单列出本次会话已连通的线路及各自最近一次测得的往返时间。选择「自动」时优先直连，只有一条线路时使用该线路。服务器强制中转、网络无法打洞或某条线路已断开时，该线路会标为不可用。重新连接会重新探测。

客户端在授权后同时尝试直连和中转，画面只在当前线路传输，备用线路仅交换小型探测消息。切换时无需新的分享 ID。服务端日志中的 `Relay paired` 也可能表示备用线路已就绪，实际传输路线以悬浮窗为准。

在悬浮窗底部的画质菜单选择分辨率上限。点击「目标帧率」可选 15、24、30、60、90、120、144 FPS。默认使用 1080p 和 30 FPS，画质与帧率可独立切换。切换后在「帧率」一行查看实际解码速度。提高目标帧率会增加带宽和处理器负载，实际流畅度还受两端性能、网络和屏幕刷新率影响。

| 画质 | 最高分辨率 | 30 FPS 时的目标码率 |
| --- | --- | --- |
| 流畅 | 960 × 540 | 0.9 Mbps |
| 均衡 | 1280 × 720 | 2 Mbps |
| 高清（默认） | 1920 × 1080 | 5 Mbps |
| 1440p | 2560 × 1440 | 9 Mbps |
| 4K | 3840 × 2160 | 18 Mbps |

画面保持原始比例，低于上限时使用原屏尺寸。采集和编码在线程中独立运行，请求窗口根据基础往返时间限制在途帧数量，网络拥塞时自动收缩，避免高分辨率和高帧率把延迟推高。帧率和码率按最近约一秒内解码的帧数和收到的 H.264 数据量计算。延迟为观看端通过对应线路向分享端发送探测并收到响应的往返时间，包含应用排队时间。解码一栏为最近一帧在接收端解码和转换像素的耗时。静止画面下实际码率可能远低于目标。

## 运维

- 通过 `docker compose ps` 和 `docker compose logs -f` 查看状态。正常断开后会记录转发字节数。共享 ID 生成失败时检查公钥和第一端口的 UDP 转发，直连可用但中转失败时检查第二端口的 TCP 转发。
- 命名卷 `mesh-data` 挂载在 `/data`，包含 `server.key` 及最近 1024 个已经用过的临时注册公钥。在线地址、待确认请求和会话密钥仅存在内存。保管好数据卷，服务器私钥只应留在受保护的服务器或备份中。更换卷会导致公钥变化。
- 升级前停止服务并备份命名卷，恢复时将卷还原到同一 Compose 项目。保持项目名（默认取自目录名）一致。可以用 `docker compose -p <原项目名>` 指定。更新源文件后重新构建，或加载新版离线镜像并使用随附 Compose。普通停服使用 `docker compose down`，`-v` 会删除数据卷。
- 本版本为自建场景设计。服务器公钥用于确认服务器身份，持有公钥的使用者都能申请注册。建议仅允许需要使用的网络访问。涉及跨网络的部署，应使用实际的两台设备验证直连与强制中转。

## 从源码构建客户端

使用 Rust 1.89 MSVC x64、Flutter 3.24.5、Visual Studio 2022 桌面 C++ 工作负载和 Windows SDK。建议在首次构建前将 NASM 2.16.03 加入 PATH，以启用 OpenH264 的 x64 汇编优化。客户端使用 Windows SDK 提供的 D3D11、DXGI 和 Flutter 原生纹理接口。在项目根目录运行

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cd client
flutter pub get
flutter analyze
flutter test
flutter build windows --release
```

Windows CMake 会构建 Rust DLL 和复制运行库。输出目录为 `client/build/windows/x64/runner/Release/`。请将 Flutter SDK 的 `bin` 目录加入 `PATH`。如果同时安装了 Visual Studio 2026，Flutter 3.24.5 可能误选 2019 生成器。建议在仅安装 Visual Studio 2022 的构建环境中编译。

运行自动回退集成测试时，需启动本机默认端口 Docker 服务，关闭强制中转，并用环境变量 `MESH_TEST_PUBLIC_KEY` 提供日志里的公钥。在解锁的 Windows 桌面执行 `cargo test -p pictrelmesh-core direct_unavailable -- --ignored`。该测试会通过本机 Docker 转发主屏的加密画面，接收首帧后断开。

## 源码与许可

项目使用 GNU AGPL-3.0。上游版本与改动见 `NOTICE`，许可见 `LICENSE` 和 `licenses/`。PictrelMesh 在 RustDesk 消息基础上扩展了只读授权和配对流程，请配套使用本项目客户端和服务端。客户端「关于与源码」提供源码获取地址。Docker 镜像通过 `http://服务器地址:基础端口/source.tar.gz` 提供构建时的源码归档，使用公开的 HTTP 下载。修改再发布时同步维护 `.dockerignore` 的源码清单、归档内容和获取入口，确保包含对应版本的完整源码与构建文件。
