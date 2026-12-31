# PictrelMesh

PictrelMesh 是一款可自建服务的只读屏幕分享工具。Windows 客户端和浏览器可以互相分享与观看，手机也能通过房间链接加入。分享者决定谁能看、能看哪些屏幕，键盘和鼠标始终由分享者操作。

[下载 Windows 客户端](#下载与安装) · [开始分享](#第一次分享) · [部署服务器](#部署服务器) · [排查问题](#常见问题) · [从源码构建](#开发与测试)

- **已有房间链接**　直接用浏览器打开，等待分享者批准即可。观看免登录。
- **已有服务器**　向管理员获取节点地址和公钥，或使用管理员提供的 HTTPS 网页地址。
- **自行搭建**　一个 Linux x64 容器即可提供网页、设备注册、连接协商和中转服务。

## 下载与安装

### Windows 10 / 11 x64

[Windows 正式版 v0.10.10](https://github.com/nulijiazaizhong/pictrelmesh/releases/tag/v0.10.10) 提供两种下载，任选一种即可。

| 下载 | 使用方式 |
| --- | --- |
| [EXE 安装包](https://github.com/nulijiazaizhong/pictrelmesh/releases/download/v0.10.10/PictrelMesh-0.10.10-Windows-x64-Setup.exe) | Inno Setup 安装向导，从开始菜单启动 |
| [ZIP 便携版](https://github.com/nulijiazaizhong/pictrelmesh/releases/download/v0.10.10/PictrelMesh-0.10.10-Windows-x64.zip) | 完整解压到独立目录，运行 `pictrelmesh.exe` |

EXE 为当前用户安装，默认目录为 `%LOCALAPPDATA%\PictrelMesh`。

**从旧版升级**　自 `v0.10.9` 起，Windows 正式版使用 Inno Setup。从 `v0.10.9` 升级时，退出客户端后运行新版安装包，沿用原目录即可。如果之前安装了 `v0.10.8` 或更早正式版的 EXE 或 MSI，请先退出客户端，卸载旧版并保留个人配置，再运行新版安装包。便携版用户可将 ZIP 解压到新目录。

**自定义安装目录**　在安装目录选择页输入路径或点击「浏览」。选择 `E:\Apps` 后，安装向导会自动补全并创建 `E:\Apps\PictrelMesh`。如果文件夹已经名为 `PictrelMesh`，无需再加一层。从 `0.10.10` 起，首次安装请选择空目录或新目录，升级请使用原安装目录。要更换位置，请先卸载并保留个人配置。

### 更新、卸载与配置

- **更新**　从 `0.10.10` 起，Windows 安装版启动时会向 [GitHub](https://github.com/nulijiazaizhong/pictrelmesh/releases/latest) 检查新版本。结束分享或观看后，点击「查看更新 → 下载并退出安装」。客户端会核对 GitHub 发布的文件大小和 SHA-256，校验通过后退出并打开安装向导。也可在「关于与源码」中手动检查。便携版请下载 ZIP 并解压到新目录。
- **卸载**　在 Windows「设置 → 应用」中找到 PictrelMesh，选择卸载。也可以直接打开开始菜单或安装目录中的「卸载 PictrelMesh」快捷方式。
- **保留配置**　卸载默认保留个人配置。使用卸载程序的 `/DELETECONFIG=1` 参数才会删除下表中的三个配置文件。安装版和便携版共用这些配置。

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
| 浏览器打开房间链接 | 打开 `https://watch.example.com/room/123456789` 这类链接，网页自动识别房间号并请求观看 |
| 浏览器输入 ID | 打开分享者所在节点的网页，输入 9 位 ID，点击「请求观看」 |
| Windows 输入 ID | 选择与分享者相同的节点，在观看页输入 ID，点击「请求观看」 |
| [Android 原生观看端](#android-原生观看端) | 保存服务器后，输入 ID 或粘贴房间链接，核对站点并请求观看 |

Windows 支持滚轮缩放、拖动平移、`F11` 全屏和 `Esc` 退出全屏。手机浏览器可点击「横屏全屏」，浏览器无法锁定方向时可手动旋转屏幕。点击「退出观看」会释放当前名额。

### Android 原生观看端

Android `0.7.0` 开发版可[从源码构建](#在-windows-构建-android-观看端)，适用于 Android 12（API 31）及以上。免登录，只能观看。每次加入默认请求 1080p、60 FPS，实际画质和帧率受分享端上限、设备和网络影响。

新配置默认优先 P2P。升级后保留 0.3 的连接设置，0.2 及更早版本的配置沿用网页中转，可在「服务器」中编辑并打开「优先 P2P 直连」开关。Android 17 及以上在首次请求 P2P 观看时会申请本地网络权限。拒绝后仍可使用可达的公网节点。网页中转模式使用仅限局域网访问的 HTTPS 站点时，请先在系统应用权限设置中允许 PictrelMesh 访问附近设备。

- **优先 P2P** 使用节点地址和公钥申请观看。Windows 分享者批准后，两端并行尝试 IPv4 TCP 直连和节点中转。同一出口优先尝试局域网地址，跨网尝试 TCP 打洞。直连成功时备用线路只传心跳。若直连断开或连续约 3 秒没有收到数据，已建立的备用中转将接管，客户端重新请求关键帧。网页分享和强制中转节点使用中转。
- **网页中转** 适用于只开放 HTTPS 的站点，沿用 0.2 的 WSS 通道。原生节点认证失败时，请核对节点地址和公钥。切换至网页中转需要手动修改配置并重新申请。

1. 在「服务器」中点击「添加服务器」，填写名称、服务器地址（域名或 IPv4，默认端口 `21116`）和节点公钥（32 字节的 Base64 文本）。「网页地址」留空时使用服务器主机名和 HTTPS 端口 `443`。若站点域名或端口不同，填写完整站点地址，例如 `https://watch.example.com:8443`。点击「保存」。
2. 在「观看」中输入 9 位分享 ID，或粘贴完整的 HTTPS 房间链接。也可从其他应用将链接以纯文本分享给 PictrelMesh。使用 ID 时请选择与分享者相同的节点。使用链接时请核对房间号、站点和端口，当前节点不匹配或有多个匹配项时需手动选择，缺少匹配项时先添加服务器。
3. 点击「请求观看」，等待分享者批准后才会显示画面。等待时可点「取消请求」。观看结束点「退出观看」释放名额。

**切回前台**　切到后台后手机暂停拉取画面。返回时，连接仍有效就沿用原审批并请求新画面。如果后台断线或在恢复画面时检测到断线，应用会向原节点、原房间自动重新申请一次。手动审批的房间需要分享者再次允许。主动退出、取消或被拒绝后不会自动重试。系统已结束应用进程时，需要手动加入。

**观看中换线路与节点**　使用原生连接时，默认自动优先直连，可在「线路」选择当前可用的直连或中转。竖屏时直接在画面下方操作，横屏时打开「线路与节点」或「设置」。Windows 分享端支持换节点时，还可以选择另一台双方都保存的服务器。两端的域名或 IPv4、端口、公钥须一致，名称可以不同。Android 端目标配置需开启「优先 P2P 直连」。目标服务器需放行基础端口的 UDP、TCP 和下一个 TCP 端口。

切换沿用本次审批。建立新连接时原画面继续播放，试播时会短暂等待关键帧。确认解码成功后使用新节点中转，失败时退回仍可用的原线路。建议分享端使用包含本次修正的 Windows 构建，避免旧版在候选请求晚于回退请求时结束观看。原直连可用时可再选直连。观看中的选择只影响本次会话，退出后仍使用首页所选的服务器。网页中转模式使用固定线路。

观看时可在「画质」和「目标帧率」切换档位，分享者授权多块屏幕时还可选择单屏或全部屏幕。切换后会重新请求关键帧。暂停期间遮挡画面并暂时停用切换。

点击「全屏」进入沉浸式横屏，轻触画面可收起或显示工具栏。按系统返回键先退出全屏。双指缩放至多 6 倍，放大后可拖动平移，点击「重置缩放」恢复适应窗口。横屏时可拖动统计窗标题栏，点击箭头收起或展开。

观看端自动尝试设备支持的 H.264 低延迟硬解模式。若初始化失败，会先重试普通硬解，再尝试系统软解。画面积压时，客户端会为在途帧预留缓冲空间，并在收到自带参数集的关键帧后从该帧继续播放。

播放器优先将视频交给独立的 SurfaceView 图层，按目标帧率、分享端上限与屏幕能力向系统建议刷新率。播放器按帧间隔为解码输出指定呈现时间，最多提前 20 ms 提交，帧率变化或画面停顿后重新计算。首次出帧后 1.5 秒仍收不到对应的渲染回调，本次观看会自动切换到 TextureView 兼容模式。

「解码 / 渲染 FPS」分别统计每秒解码输出和 MediaCodec 报告的不同渲染帧。系统可能延迟或合并回调，首次收到有效回调前显示「—」，此后按每个采样窗口的回调数计算。屏幕实际呈现频率还受系统合成和屏幕刷新率影响。「码率」统计压缩视频数据。「解码」显示使用的硬解或软解，以及从提交到取出解码结果的平均耗时，包含排队时间。「RTT」为当前线路到分享端的往返时间。客户端按最近 8 次有效 RTT 的中位数和抖动调整在途请求数，分享端帧率上限同时生效。网络恢复后，已发出的请求可能集中返回，播放器会短暂保留这些帧，优先排空积压。切换线路后重新测量。

Android 0.7 在竖屏统计区和横屏展开的浮窗中显示「端到端」。配套 Windows 分享端从采集提交前开始计时，手机按帧时间戳匹配 MediaCodec 渲染回调，显示最近一个统计窗口的平均估算值，包含采集、编码、传输、解码和渲染等待。两端按当前线路近期往返时间较短的探测估算时钟差，上下行延迟不对称会影响精度。系统合成与面板实际发光还可能有额外延迟。旧版分享端、未完成校时或没有可匹配的回调时显示「—」。需要同时更新 Windows 分享端才能使用跨端测时，服务器沿用现有版本。

请通过可信渠道核对节点公钥和网页地址。优先 P2P 模式使用保存的节点公钥验证配对响应，网页中转模式使用 HTTPS 证书验证站点。两种模式都使用临时媒体密钥加密观看会话。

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

分享者授权多块屏幕时，Windows、Android 和网页观看者可以在「全部屏幕」与已授权的单屏之间切换。选择单屏后，分享端按该屏幕单独编码。只授权一块屏幕时，观看端自动跟随分享者。

## 画质与性能

普通模式下，分享者设置画质和帧率上限，默认是 4K、144 FPS。Windows、Android 和网页观看者独立选择目标，默认是 1080p、60 FPS。实际编码取双方设置中较低的值，画面保持原始比例，小尺寸画面不会被放大。

| 画质 | 分辨率上限 | 每路 30 FPS 目标码率 |
| --- | --- | --- |
| 540p | 960 × 540 | 0.9 Mbps |
| 720p | 1280 × 720 | 2 Mbps |
| 1080p | 1920 × 1080 | 5 Mbps |
| 1440p | 2560 × 1440 | 9 Mbps |
| 4K | 3840 × 2160 | 18 Mbps |

目标帧率可选 15、24、30、60、90、120 或 144 FPS。Windows 观看端可在悬浮窗调整画质、帧率和线路。Android 原生观看端也可在观看设置中选择线路。实际流畅度还取决于源画面的更新频率、显示器刷新率、两端编解码能力和网络带宽。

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

保留客户端的 `Host`（含非默认端口）、`Origin` 和 WebSocket 升级头。服务端要求 HTTPS 请求的 `Origin` 等于 `https://` 加 `Host`。经过代理后，请求来源可能显示为代理地址，分享者应通过可信渠道核对观看者。

Android 原生模式需要能访问节点 TCP 端口（默认 `21116`）及中转端口（默认 `21117`）。网页中转模式通过 HTTPS 站点对应的 WSS 地址连接，例如 `https://watch.example.com:8443` 对应 `wss://watch.example.com:8443/ws`。请部署主机名匹配、证书链完整且由应用内置 `webpki-roots` 信任的公共 CA 签发的证书。自签名证书和仅在手机上安装的私有 CA 均无法通过验证。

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
| [client/Android](client/Android) | Kotlin / Compose 观看端、MediaCodec 解码与 Rust 直连及中转会话 |
| [server/src](server/src) · [server/web](server/web) | 注册、协商、中转、分享鉴权与内置网页 |
| [protocol](protocol) | 共用消息定义与编解码 |
| [deploy](deploy) | Dockerfile、Compose 和服务端发布脚本 |

### 在 Windows 构建 Android 观看端

1. 安装 Rust 1.89.0 MSVC x64、Visual Studio 2022 的「使用 C++ 的桌面开发」工作负载和 Windows SDK。安装 PowerShell 7（`pwsh`），确保 Gradle 能从 `PATH` 找到 `pwsh`、`cargo` 和 `cargo-ndk`。
2. 用 Android Studio 的 SDK Manager 安装 Android SDK Platform 37、Build-Tools、Platform-Tools 和 NDK (Side by side) `29.0.14206865`。将 `JAVA_HOME` 指向 JDK 25（工程指定的 Gradle 守护进程版本），`ANDROID_HOME` 指向 SDK，或用 `client/Android/local.properties` 的 `sdk.dir` 指定 SDK。将 SDK 的 `platform-tools` 加入 `PATH`。
3. 在仓库根目录用 PowerShell 7 安装两个 Rust 目标和 `cargo-ndk`，然后进入 Android 工程。安装 APK 前连接已授权 USB 调试的 ARM64 手机或启动 x86_64 模拟器。

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk --version 4.1.2 --locked
Set-Location client/Android
.\gradlew.bat :app:assembleDebug
adb install -r .\app\build\outputs\apk\debug\app-debug.apk
```

工程使用 Gradle Wrapper 9.6.0、Android Gradle Plugin 9.5.3，编译和目标 SDK 均为 37。Gradle 调用 [build-android.ps1](client/Android/native/build-android.ps1)，按架构用 NDK 编译 `libsodium-sys` 随附的 libsodium，再通过 `cargo ndk --platform 31` 构建 `android-native`，将 `libandroid_native.so` 打入 APK。`debug` 包含 ARM64 和 x86_64，`release` 仅含 ARM64。应用 ID 为 `io.github.nulijiazaizhong.pictrelmesh`，版本码为 `7`。

#### 可选的 Android App Links

默认构建支持粘贴链接和系统文本分享。要让系统将某个站点的 HTTPS `/room/` 链接交给应用，请在 `client/Android` 运行以下命令。将 `watch.example.com` 换成自己管理的域名，`roomHost` 只填域名。

```powershell
.\gradlew.bat -ProomHost=watch.example.com :app:assembleDebug :app:signingReport
```

在 `https://watch.example.com/.well-known/assetlinks.json` 直接提供以下 JSON，使用 `application/json`，避免重定向。把占位符换成实际安装包签名证书的 SHA-256 指纹。调试时可从 `signingReport` 的 `debug` 项取得指纹，建议使用专用测试域名。

```json
[{
  "relation": ["delegate_permission/common.handle_all_urls"],
  "target": {
    "namespace": "android_app",
    "package_name": "io.github.nulijiazaizhong.pictrelmesh",
    "sha256_cert_fingerprints": ["<SHA-256 指纹>"]
  }
}]
```

重新安装带域名的 APK 后，执行 `adb shell pm verify-app-links --re-verify io.github.nulijiazaizhong.pictrelmesh`。稍等后用 `adb shell pm get-app-links io.github.nulijiazaizhong.pictrelmesh` 检查该域名是否为 `verified`，再从其他应用打开房间链接。打开后仍需核对站点并点击「请求观看」。

#### Android 联调

多机协作请使用 [Android 真机验证文档](docs/Android-Device-Testing.md)。先复制[分工与记录模板](docs/Android-Device-Testing.md#分工与记录模板)，每台手机完成基本流程和观看名额交接，再按设备条件分配线路、网页、性能与兼容性用例。

在 `client/Android` 中可运行 `.\gradlew.bat test lintDebug assembleDebug assembleRelease connectedCheck`，其中 `connectedCheck` 需要已连接的设备。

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

安装 Inno Setup 6.7.3 或 7 和 PowerShell 7.3+，随后在仓库根目录运行构建脚本。脚本优先使用 `PATH` 中的 `ISCC.exe`，也会从注册表查找自定义安装位置。GitHub Actions 从 Inno Setup 官方 GitHub 发布页下载 6.7.3 并校验 SHA-256。

```powershell
pwsh -File client/windows/installer/Build.ps1
```

`dist/vpk/` 包含 Inno Setup 生成的 `PictrelMesh-<version>-Windows-x64-Setup.exe` 和便携版 `PictrelMesh-<version>-Windows-x64.zip`。

在未安装 PictrelMesh、没有个人配置的测试账户中运行 `pwsh -File client/windows/installer/Test.ps1`。脚本会实际安装和卸载安装包两次，检查目录补全、快捷方式、文件哈希、配置保留与可选清理。

<details>
<summary>静默安装和卸载示例</summary>

在安装包所在目录运行，文件名请替换为实际名称。以下命令会安装到 `D:\Apps\PictrelMesh`。

```powershell
.\PictrelMesh-0.10.10-Windows-x64-Setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR="D:\Apps"
```

静默卸载默认保留配置。需要同时删除当前用户的三项配置时，在卸载命令末尾追加 `/DELETECONFIG=1`。

```powershell
& "D:\Apps\PictrelMesh\unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DELETECONFIG=1
```

</details>

### GitHub Actions 与发布

[Release 工作流](.github/workflows/release.yml) 检查推送到 `main` 的每条提交。发布提交的**第一行**必须完整写成 `[release]bump X.Y.Z`，区分大小写，`bump` 后有一个空格。版本号使用三段数字，说明写在正文。普通推送可能在 Actions 里显示为已跳过，单独推送标签或手动运行都不会启动发布。

例如，准备好 Android `0.7.1` 的版本改动并暂存后，执行以下命令。

```sh
git commit -m "[release]bump 0.7.1"
git push origin main
```

工作流按**带标记提交**中的版本文件选择发布目标，构建该提交并自动创建标签。同一次推送可以包含多条发布提交。多个端版本相同时，只选择相对第一父提交修改了版本号的端。版本不匹配、同一推送重复指定同一标签或已有标签指向其他提交时，筛选会失败。

| 发布目标 | 发布前同步版本 | 标签和 GitHub Release 附件 |
| --- | --- | --- |
| [Windows](.github/workflows/windows-release.yml) | `client/pubspec.yaml`、`client/core/Cargo.toml`、`Cargo.lock`、`client/lib/updates.dart` | `vX.Y.Z`，安装 EXE 和便携 ZIP，设为 `Latest` 供 Windows 检查更新 |
| [Android](.github/workflows/android-release.yml) | `client/Android/app/build.gradle.kts` 的 `versionName`，每次升级递增 `versionCode` | `android-vX.Y.Z`，签名的 ARM64 APK 和 `.sha256` 校验文件 |
| [服务端](.github/workflows/server-release.yml) | `server/Cargo.toml`、`Cargo.lock`、`deploy/.env.example` | `server-vX.Y.Z`，`compose.yml` 和对应源码 |

发布前同步 `NOTICE` 和下载链接，按上面的本地命令完成测试。Windows 工作流还会验证安装、重装与卸载。Android 工作流执行 Rust 和 Gradle 测试、Lint、Release 构建，检查 APK 的包名、版本、ABI、签名和 16 KiB 对齐。

**首次发布 Android**　维护者在仓库 `Settings → Secrets and variables → Actions` 配置以下四个 Repository secrets。使用专用的正式签名密钥，妥善备份并在后续版本沿用。调试包与正式包若签名不同，Android 会拒绝覆盖安装。

| Secret | 内容 |
| --- | --- |
| `ANDROID_KEYSTORE_BASE64` | 正式签名密钥库文件的单行 Base64 编码 |
| `ANDROID_KEYSTORE_PASSWORD` | 密钥库密码 |
| `ANDROID_KEY_ALIAS` | 签名密钥别名 |
| `ANDROID_KEY_PASSWORD` | 签名密钥密码，与密钥库密码相同时也填入 |

**发布服务端镜像**　等 GitHub Release 发布后，在已登录 Docker Hub、工作区干净且与 `origin/main` 一致的环境中，用 PowerShell 7.4+ 执行 `pwsh -File deploy/publish-server.ps1`。脚本核对远端发布标签，使用该标签的提交构建并验证镜像，再推送 Docker Hub 的 `latest`。

## 源码与许可

PictrelMesh 使用 [GNU AGPL v3](LICENSE)。项目基于 RustDesk 的消息定义扩展了只读授权和配对流程，请配套使用 PictrelMesh 客户端和服务端。上游版本、修改说明和第三方许可见 [NOTICE](NOTICE) 与 [licenses](licenses)。浏览器客户端随包提供 `libsodium` 和 `libsodium-wrappers` 0.8.2。

可从 Windows「关于与源码」、网页页脚「本版源码」或 [GitHub Releases](https://github.com/nulijiazaizhong/pictrelmesh/releases) 打开对应版本，在 **Assets** 下载 `Source code (zip)` 或 `Source code (tar.gz)`。自行修改并分发时，请将源码入口指向所分发版本的对应源码。
