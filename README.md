# PictrelMesh

PictrelMesh 是一款可自建服务的只读屏幕分享工具。Windows 客户端和浏览器可以互相分享与观看，手机也能通过房间链接加入。分享者决定谁能看、能看哪些屏幕，键盘和鼠标始终由分享者操作。

[下载 Windows 客户端](#下载与安装) · [开始分享](#第一次分享) · [部署服务器](#部署服务器) · [排查问题](#常见问题) · [从源码构建](#开发与测试)

- **已有房间链接**　直接用浏览器打开，等待分享者批准即可。观看免登录。
- **已有服务器**　向管理员获取节点地址和公钥，或使用管理员提供的 HTTPS 网页地址。
- **自行搭建**　一个 Linux x64 容器即可提供网页、设备注册、连接协商和中转服务。

## 下载与安装

### Windows 10 / 11 x64

[Windows 正式版 v0.10.7](https://github.com/nulijiazaizhong/pictrelmesh/releases/tag/v0.10.7) 提供三种下载，任选一种即可。

| 下载 | 使用方式 |
| --- | --- |
| [EXE 安装包](https://github.com/nulijiazaizhong/pictrelmesh/releases/download/v0.10.7/PictrelMesh-0.10.7-Windows-x64-Setup.exe) | 双击运行安装向导，从开始菜单启动 |
| [MSI 安装包](https://github.com/nulijiazaizhong/pictrelmesh/releases/download/v0.10.7/PictrelMesh-0.10.7-Windows-x64.msi) | 直接使用 Windows Installer，支持命令行部署 |
| [ZIP 便携版](https://github.com/nulijiazaizhong/pictrelmesh/releases/download/v0.10.7/PictrelMesh-0.10.7-Windows-x64.zip) | 完整解压到独立目录，运行 `pictrelmesh.exe` |

EXE 和 MSI 为当前用户安装，默认目录为 `%LOCALAPPDATA%\PictrelMesh`。从旧版 NSIS 安装包迁移时，先退出并卸载旧版，保留个人配置。

**安装目录有版本差异。** `v0.10.7` 将所选路径直接作为安装目录。如果想装到 `E:\tooks\PictrelMesh`，请在确认页填写完整路径。

在 [主分支的 Windows 构建](https://github.com/nulijiazaizhong/pictrelmesh/actions/workflows/windows-release.yml?query=branch%3Amain) 中，安装向导会自动补全并创建 `PictrelMesh` 文件夹。选择 `E:\tooks` 或 `E:\tooks\PictrelMesh` 都会安装到 `E:\tooks\PictrelMesh`。可登录 GitHub，打开对应的成功运行，从 **Artifacts** 下载 `PictrelMesh-Windows-x64`。

### 更新、卸载与配置

- **更新**　在「关于与源码」中点击「检查更新」，客户端会查询 [GitHub 最新正式版](https://github.com/nulijiazaizhong/pictrelmesh/releases/latest)。下载后退出客户端，再运行安装程序，或将便携版解压到新目录。
- **卸载**　在 Windows「设置 → 应用」中找到 PictrelMesh，进入维护向导并选择「删除」。主分支构建还会在开始菜单和安装目录创建「卸载 PictrelMesh」快捷方式，双击即可进入卸载确认页。
- **保留配置**　卸载默认保留个人配置。只有勾选「同时删除当前用户的服务器、分享和主题配置」才会删除下表中的文件。安装版和便携版共用这些配置。

| `%APPDATA%\PictrelMesh` 下的文件 | 保存内容 |
| --- | --- |
| `server.json` | 节点名称、地址、公钥、网页地址和当前选择 |
| `share.json` | 画质、帧率、观看人数、审批方式、游戏模式及编解码显卡 |
| `theme.txt` | 深色、浅色或跟随系统的主题偏好 |

## 第一次分享

### 从 Windows 发起

1. 在「服务器设置」中填写节点名称、服务器地址和完整公钥。默认端口可直接填 `share.example.com`。首次连接请通过可信渠道核对公钥。
2. 在「分享我的屏幕」中选择「分享范围」，核对屏幕上的窗口、通知和光标。打开「分享设置」调整人数与审批方式，点击「应用」。
3. 点击「开始分享」，把 **9 位分享 ID** 或「复制网页链接」得到的地址发给观看者。
4. 收到请求后，核对观看者和分享范围，在 30 秒内点击「允许观看」或拒绝。分享结束时点击「停止分享」。

### 从浏览器发起

管理员需要先[开启网页分享](#开启网页分享)。推荐使用支持 WebCodecs H.264 的新版桌面 Chrome 或 Edge。

1. 打开节点的 HTTPS 网页，选择「分享屏幕」，输入管理员提供的分享令牌。验证通过后有 10 分钟选择分享内容。
2. 点击「分享屏幕、窗口或标签页」，在浏览器弹窗中选择来源。分享多块屏幕时，选择「多屏分享」，逐个授权并核对预览后点击「生成分享 ID」。
3. 将房间号或邀请链接发给观看者。令牌只用于发起网页分享，请勿把它附在房间链接中。

### 加入房间

| 观看方式 | 操作 |
| --- | --- |
| 房间链接 | 打开 `https://watch.example.com/room/123456789` 这类链接，网页自动识别房间号并请求观看 |
| 浏览器输入 ID | 打开分享者所在节点的网页，输入 9 位 ID，点击「请求观看」 |
| Windows 输入 ID | 选择与分享者相同的节点，在观看页输入 ID，点击「请求观看」 |

Windows 支持滚轮缩放、拖动平移、`F11` 全屏和 `Esc` 退出全屏。手机可点击「横屏全屏」，浏览器无法锁定方向时可手动旋转屏幕。点击「退出观看」会释放当前名额。

## 管理分享

### 观看人数与审批

每个房间默认允许 1 人观看，最多 8 人。待审批和连接中的请求也占用名额。降低上限前，先处理多余请求或断开相应连接。每位观看者单独编码、加密和发送，人数增加会提高分享端的显卡、CPU 和上行带宽需求。

**开启「自动同意新请求」后，知道 ID 的人可以直接加入，后续分享也会沿用这一设置。** 已经在等待审批的请求仍需手动处理。Windows 将设置保存在本机，各节点共用。网页将设置保存在当前浏览器的站点存储中。

| 操作 | 对房间的影响 |
| --- | --- |
| 断开某位观看者 | 只断开该连接，对方仍可使用原 ID 再次请求 |
| 暂停分享 | 全部观看者看到暂停画面，保留房间和授权。Windows 会停止采集桌面及光标 |
| 继续分享 | 恢复发送画面，沿用原有连接和观看设置 |
| 停止分享 | 结束房间，原 ID 失效。Windows 锁屏、关闭分享端或浏览器停止共享也会结束分享 |

### 多屏与切换

Windows 默认分享主屏。选择「全部屏幕」后，画面按系统桌面布局合成，屏幕间的空隙显示为黑色。分享过程中可点击「切换分享屏幕」，也可以暂停后重新选择，继续分享时生效。显示器断开或布局变化时，需要重新核对范围并开始分享。

网页多屏按添加顺序编号，第一项为主屏。生成 ID 后，任意来源停止共享都会结束整次分享。更改分享范围需要重新授权。

分享者授权多块屏幕时，每位观看者都可以在「全部屏幕」与已授权的单屏之间切换。选择单屏后，分享端按该屏幕单独编码。只授权一块屏幕时，观看端自动跟随分享者。

## 画质与性能

普通模式下，分享者设置画质和帧率上限，默认是 4K、144 FPS。每位观看者独立选择目标，默认是 1080p、60 FPS。实际编码取双方设置中较低的值，画面保持原始比例，小尺寸画面不会被放大。

| 画质 | 分辨率上限 | 每路 30 FPS 目标码率 |
| --- | --- | --- |
| 540p | 960 × 540 | 0.9 Mbps |
| 720p | 1280 × 720 | 2 Mbps |
| 1080p | 1920 × 1080 | 5 Mbps |
| 1440p | 2560 × 1440 | 9 Mbps |
| 4K | 3840 × 2160 | 18 Mbps |

目标帧率可选 15、24、30、60、90、120 或 144 FPS。观看端可在悬浮窗调整画质、帧率和线路。实际流畅度还取决于源画面的更新频率、显示器刷新率、两端编解码能力和网络带宽。

- **观看与发送**　分享页的「观看」显示对方回报的分辨率和帧率。尚未收到回报或超过 4 秒未更新时，改为显示本端「发送」的数据。
- **延迟与解码**　延迟是当前线路的往返时间，含应用排队时间。解码耗时包括接收端将最近一帧转换为可显示像素的时间。
- **游戏模式**　在 Windows「分享设置」中开启，锁定 1080p，低档 30 FPS、高档 60 FPS，每路目标码率约为 5.0 和 7.1 Mbps。建议单屏分享给一位观看者。新版 Windows 观看端会同步目标，网页端请手动选择相同档位。关闭后恢复普通模式设置。

### Windows 硬件加速

在「编解码显卡」中分别选择分享端编码和观看端解码。切换会在当前会话生效，重建编解码器时画面可能短暂停顿。

- 单屏优先通过 DXGI 采集，旋转屏幕、多屏合成或 DXGI 不可用时使用 GDI。跨显卡传输画面可能降低帧率。
- 自动编码优先使用 NVIDIA NVENC，再尝试 Windows 硬件编码器。观看端优先使用 Media Foundation 和 D3D11 硬解。硬件不可用时可回退到 OpenH264 软件编解码。
- 游戏模式在支持的单屏环境下使用显存缩放和异步编码。桌面及光标静止时会降低实际帧率和码率。可在任务管理器「性能 → GPU → 视频编码」查看负载。

<details>
<summary>排查显卡或驱动问题</summary>

在启动客户端前设置以下进程环境变量，建议每次只改一项，并在分享页或观看悬浮窗核对实际使用的设备。

| 变量 | 作用 |
| --- | --- |
| `MESH_DISABLE_NVENC=1` | 禁用 NVIDIA NVENC 编码路径 |
| `MESH_DISABLE_NV12=1` | 禁用游戏模式的 NV12 视频处理路径 |
| `MESH_DISABLE_DXVA=1` | 禁用观看端的硬件解码 |

</details>

## 部署服务器

### 使用 Docker Compose 启动

准备一台 Linux x64 主机，安装 Docker Engine 和 Docker Compose v2 或更新版本。下载 [服务端 0.3.6 的 compose.yml](https://github.com/nulijiazaizhong/pictrelmesh/releases/download/server-v0.3.6/compose.yml) 到独立目录，或进入仓库的 `deploy/` 目录。以下命令均在 `compose.yml` 所在目录执行。

```sh
docker compose up -d
docker compose ps
docker compose logs --tail 30 pictrelmesh-server
```

从日志中复制 `Public key` 后完整的 Base64 公钥，把它和可达的域名或 IPv4 地址交给 Windows 用户。公钥用于确认节点身份，持有公钥的用户可以申请注册。只在内网使用时，建议在防火墙中限制来源网段。

| 默认端口 | 用途 |
| --- | --- |
| `21116/UDP` | 设备注册和心跳 |
| `21116/TCP` | 会话协商、网络检测、网页及 WebSocket |
| `21117/TCP` | 画面中转和第二路网络检测 |
| `443/TCP` | 浏览器通过 HTTPS 反向代理访问网页时使用 |

公网部署时请同步检查防火墙、云安全组和路由器端口映射。Windows 客户端使用基础端口和紧邻的下一个端口。浏览器通过当前节点中转，客户端之间加密画面，服务器转发密文。请使用可信节点提供的网页。

### 自定义端口与中转

在 `compose.yml` 同目录创建 `.env`，或参考[配置模板](deploy/.env.example)修改已有配置。建议用 `chmod 600 .env` 限制读取权限。

```ini
MESH_PORT=32000
MESH_RELAY_PORT=32001
ALWAYS_USE_RELAY=N
```

`MESH_RELAY_PORT` 必须等于 `MESH_PORT` 加一。上例中 Windows 填写 `share.example.com:32000`，主机放行 `32000/TCP`、`32000/UDP` 和 `32001/TCP`。修改配置后执行 `docker compose up -d --no-build --pull never` 以复用已有镜像。

默认 `N` 优先尝试直连，直连失败后使用中转。设为 `Y` 强制中转，每路画面都会占用服务器的上行和下行带宽。

### 配置网页与房间链接

服务器本机可访问 `http://127.0.0.1:21116/` 或 `http://localhost:21116/`。其他设备请使用可信的 HTTPS 地址。将域名解析到服务器，在已有证书的 HTTPS 站点根路径反向代理到基础 TCP 端口。

同机 Caddy 站点可使用 `reverse_proxy 127.0.0.1:21116`。使用 Nginx 时，将下面两段放在 HTTPS `server` 块内。如果改过基础端口，请同步替换两处 `21116`。

```nginx
location / {
    proxy_pass http://127.0.0.1:21116;
    proxy_set_header Host $http_host;
}

location = /ws {
    proxy_pass http://127.0.0.1:21116;
    proxy_http_version 1.1;
    proxy_set_header Host $http_host;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
    proxy_read_timeout 180s;
}
```

保留浏览器的 `Host`、`Origin` 和 WebSocket 升级头。经过代理后，请求来源可能显示为代理地址，分享者应通过可信渠道核对观看者。

Windows 节点设置中的「网页地址（选填）」填写公开站点地址，例如 `https://watch.example.com:8443`。客户端自动追加 `/room/房间号`。留空时使用服务器主机名对应的 HTTPS 地址。若用 IP 连接节点，请明确填写提供 HTTPS 服务的域名。

### 开启网页分享

网页观看默认可用。网页发起分享需要管理员配置令牌，Windows 发起分享使用节点注册流程。

1. 在服务器运行 `openssl rand -hex 32` 生成随机令牌。
2. 将结果作为 `MESH_WEB_SHARE_TOKEN` 的值写入 `.env`。令牌须为 32 至 256 个可见 ASCII 字符，不能包含空格。仅通过可信渠道发给有权分享的用户。
3. 执行下列命令，确认日志出现 `Web sharing enabled: true`。

```sh
docker compose up -d --no-build --pull never
docker compose logs --tail 20 pictrelmesh-server
```

移除或清空该变量后重新创建容器即可关闭网页分享。轮换令牌同样需要重建容器，会断开当前会话。

### 备份与升级

Compose 默认拉取 [Docker Hub](https://hub.docker.com/r/nulijiazaizhong/pictrelmesh-server) 的 `latest` 镜像。需要固定版本时，可从[服务端 Release](https://github.com/nulijiazaizhong/pictrelmesh/releases/tag/server-v0.3.6) 下载对应源码，在源码根目录运行 `docker build -f deploy/Dockerfile -t pictrelmesh-server:local .`，并相应调整 Compose 的 `image` 和 `pull_policy`。

命名卷 `mesh-data` 挂载到 `/data`，保存服务器私钥 `server.key` 和最近 1024 个已用的临时注册公钥。更换数据卷会改变节点公钥。请妥善保护私钥和备份。

1. 升级前停止服务，备份 `.env` 和 `mesh-data`。`docker compose down` 可保留卷，`docker compose down -v` 会删除卷。
2. 更新 `compose.yml`，使用原 Compose 项目名运行 `docker compose up -d`。若目录改名，可用 `docker compose -p 原项目名 up -d` 指定原项目。
3. 核对日志中的公钥和网页分享状态。升级多人功能时，同时更新 Windows 客户端并刷新双方浏览器页面。

## 连接与线路

Windows 首页底部可切换已保存的服务器，右上角齿轮可添加、编辑或删除节点。首次连接时双方选择同一节点，地址、端口和公钥须一致。切换到其他地址或公钥时，客户端会清空已输入的分享 ID。

- **切换线路**　授权后 Windows 客户端会尝试直连和中转。画面只经当前线路传输，备用线路交换探测消息。观看端在悬浮窗选择「自动」或指定已连通的线路，切换时沿用原 ID。
- **切换地区**　双方先保存目标节点。观看时在底部点击地球图标或节点名称，选择目标地区。验证通过并收到可解码画面后，工具栏显示新节点。切换失败时，只要原线路仍可用，就继续走原线路。
- **返回直连**　选择地区后会使用该节点中转。要切回直连，在悬浮窗的线路菜单选择可用的直连线路。观看时的选择仅影响本次会话。

## 常见问题

| 现象 | 建议检查 |
| --- | --- |
| 无法生成分享 ID | 对照日志核对公钥，检查基础端口的 UDP 转发和防火墙 |
| 直连可用，中转失败 | 检查第二个 TCP 端口是否可达，以及两个主机端口是否连续 |
| 日志出现 `Relay paired`，客户端却显示直连 | 中转可能是备用线路。以观看端悬浮窗显示的线路为准 |
| 手机打不开邀请链接 | 检查节点的「网页地址」、HTTPS 证书、站点根路径和 `/ws` 代理 |
| 网页能观看，无法发起分享 | 核对 `MESH_WEB_SHARE_TOKEN`、服务端启用日志和浏览器的屏幕捕获权限 |
| 网页获批后没有画面 | 确认分享者未暂停，点击「重新请求画面」。浏览器会尝试关键帧、软件解码和降档。双方均为新版网页时还可回退到最高 720p、10 FPS 的 JPEG 模式 |
| 高帧率时画面卡顿 | 先用单屏、单人、1080p 测试，核对实际编解码设备和上行带宽，再逐步提高画质与帧率 |
| 观看中切换节点失败 | 核对双方保存的目标地址和公钥，确认观看端能访问目标节点的基础 UDP 端口和两个 TCP 端口 |

## 开发与测试

| 路径 | 职责 |
| --- | --- |
| [client/lib](client/lib) · [client/windows](client/windows) | Flutter 界面、Windows 窗口与安装程序 |
| [client/core](client/core) | Rust 屏幕采集、视频编解码、授权与会话管理 |
| [server/src](server/src) · [server/web](server/web) | 注册、协商、中转、分享鉴权与内置网页 |
| [protocol](protocol) | 共用消息定义与编解码 |
| [deploy](deploy) | Dockerfile、Compose 和服务端发布脚本 |

### 构建 Windows 客户端

使用 Flutter 3.24.5、Rust 1.89.0 MSVC x64、Visual Studio 2022 的「使用 C++ 的桌面开发」工作负载和 Windows SDK。将 Flutter 的 `bin` 和 NASM 2.16.03 加入 `PATH`。NASM 用于 OpenH264 的 x64 汇编优化。

在仓库根目录用 PowerShell 执行以下命令。Windows CMake 会编译 Rust DLL 并复制运行库，输出位于 `client/build/windows/x64/runner/Release/`。

```powershell
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
Set-Location client
flutter config --enable-windows-desktop
flutter pub get --enforce-lockfile
flutter analyze
flutter test
flutter build windows --release
Set-Location ..
```

要测试直连失败后的回退，请在本机默认端口启动服务端，使用 `ALWAYS_USE_RELAY=N`，把日志中的公钥赋给环境变量 `MESH_TEST_PUBLIC_KEY`，在解锁的 Windows 桌面执行 `cargo test -p pictrelmesh-core direct_unavailable -- --ignored`。该测试通过本机中转主屏的加密画面，收到首帧后断开。

### 打包和检测安装程序

安装 .NET 10 SDK 和 PowerShell 7.3+。首次打包时安装固定版本的 `vpk`，随后在仓库根目录运行构建脚本。

```powershell
dotnet tool install --global vpk --version 1.2.161
pwsh -File client/windows/installer/Build.ps1
```

`dist/vpk/` 包含便携 ZIP、通过 `vpk pack --msi` 生成并定制的 MSI，以及内嵌同一份 MSI 的 `Setup.exe`。两种安装方式共用 Windows Installer 的卸载记录。

在未安装 PictrelMesh、没有个人配置的测试账户中运行 `pwsh -File client/windows/installer/Test.ps1`。脚本会实际安装和卸载两个包，检查目录补全、快捷方式、文件哈希、配置保留与可选清理。

<details>
<summary>静默安装和卸载示例</summary>

在安装包所在目录运行，文件名请替换为实际名称。以下示例显式指定完整路径，适用于 `v0.10.7` 和主分支构建。安装时选择 EXE 或 MSI 其中一种。

```powershell
.\PictrelMesh-0.10.7-Windows-x64-Setup.exe --silent --installto "D:\Apps\PictrelMesh"
```

```powershell
msiexec.exe /i "PictrelMesh-0.10.7-Windows-x64.msi" /qn VELOPACK_INSTALLDIR="D:\Apps\PictrelMesh"
```

静默卸载默认保留配置。需要同时删除当前用户的三项配置时，在下列命令末尾追加 `DELETECONFIG=1`。

```powershell
msiexec.exe /x "PictrelMesh-0.10.7-Windows-x64.msi" /qn
```

</details>

### GitHub Actions 与发布

**只做检测**　打开 [Windows release](https://github.com/nulijiazaizhong/pictrelmesh/actions/workflows/windows-release.yml)，点击 **Run workflow**，选择 `main`，**将 `tag` 留空**。工作流会检查版本、运行 Flutter 分析和测试、编译客户端、打包并验证安装与卸载，最后上传 `PictrelMesh-Windows-x64` 产物。

**发布 Windows 正式版**　同步更新 `client/pubspec.yaml`、`client/core/Cargo.toml`、`Cargo.lock` 和 `client/lib/updates.dart` 中的客户端版本，更新 `NOTICE` 和本文下载链接。测试通过并推送到 `main` 后，推送对应的小写 `v` 标签，例如 `v0.10.8`。手动发布时 `tag` 必须是远程已存在、尚未发布的标签，大小写和版本号须完全一致。

**发布服务端**　网页资源随 Rust 二进制编译，修改网页后需重建镜像。更新 `server/Cargo.toml`、锁文件、`deploy/.env.example`、`NOTICE` 和下载链接。在已登录 Docker Hub、工作区干净且与 `origin/main` 一致的环境中，用 PowerShell 7.4+ 执行 `pwsh -File deploy/publish-server.ps1`。脚本构建并验证镜像，推送 `server-v<版本>` 标签，等 [服务端工作流](.github/workflows/server-release.yml) 发布源码和 `compose.yml` 后再推送 Docker Hub 的 `latest`。

## 源码与许可

PictrelMesh 使用 [GNU AGPL v3](LICENSE)。项目基于 RustDesk 的消息定义扩展了只读授权和配对流程，请配套使用 PictrelMesh 客户端和服务端。上游版本、修改说明和第三方许可见 [NOTICE](NOTICE) 与 [licenses](licenses)。浏览器客户端随包提供 `libsodium` 和 `libsodium-wrappers` 0.8.2。

可从 Windows「关于与源码」、网页页脚「本版源码」或 [GitHub Releases](https://github.com/nulijiazaizhong/pictrelmesh/releases) 打开对应版本，在 **Assets** 下载 `Source code (zip)` 或 `Source code (tar.gz)`。自行修改并分发时，请将源码入口指向所分发版本的对应源码。
