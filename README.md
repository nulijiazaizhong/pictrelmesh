# PictrelMesh 0.1.0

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

1. 在 Windows 10/11 x64 解压整个 `PictrelMesh-Windows-x64.zip`，运行 `pictrelmesh.exe`。首次启动填写服务器地址和公钥。齿轮按钮可修改设置，配置保存在 `%APPDATA%\PictrelMesh\server.json`。
2. 点击「开始分享」，复制本次 9 位分享 ID 给对方。观看者选择「观看屏幕」，输入 ID 并点击「请求观看」。
3. 分享者核对请求后点击「允许观看」。画面包括主屏上的窗口、通知和光标，采用 GDI 采集及 H.264 软件编码，上限为 1920×1080、约 15 帧/秒。观看端用滚轮缩放、拖动平移、F11 切换全屏、Esc 退出全屏。
4. 点击「停止分享」或「退出观看」结束会话。拒绝、超时、断开、锁屏或关闭后，重新开始需提供新的分享 ID 并再次批准。应用只传输画面与必要的协议消息。

## 运维

- 通过 `docker compose ps` 和 `docker compose logs -f` 查看状态。`Relay paired` 表示中转配对成功。正常断开后会记录转发字节数。共享 ID 生成失败时检查公钥和第一端口的 UDP 转发，直连可用但中转失败时检查第二端口的 TCP 转发。
- 命名卷 `mesh-data` 挂载在 `/data`，包含 `server.key` 及最近 1024 个已经用过的临时注册公钥。在线地址、待确认请求和会话密钥仅存在内存。保管好数据卷，服务器私钥只应留在受保护的服务器或备份中。更换卷会导致公钥变化。
- 升级前停止服务并备份命名卷，恢复时将卷还原到同一 Compose 项目。保持项目名（默认取自目录名）一致。可以用 `docker compose -p <原项目名>` 指定。更新源文件后重新构建，或加载新版离线镜像并使用随附 Compose。普通停服使用 `docker compose down`，`-v` 会删除数据卷。
- 本版本为自建场景设计。服务器公钥用于确认服务器身份，持有公钥的使用者都能申请注册。建议仅允许需要使用的网络访问。涉及跨网络的部署，应使用实际的两台设备验证直连与强制中转。

## 从源码构建客户端

使用 Rust 1.89 MSVC x64、Flutter 3.24.5、Visual Studio 2022 桌面 C++ 工作负载和 Windows SDK。在项目根目录运行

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
