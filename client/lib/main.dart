import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'appearance.dart';
import 'engine.dart';
import 'stream_panel.dart';

class ServerProfile {
  const ServerProfile(
      {required this.name, required this.host, required this.key});
  final String name, host, key;

  Map<String, String> toJson() => {'name': name, 'host': host, 'key': key};
  factory ServerProfile.fromJson(Map<String, dynamic> json) {
    final name = (json['name'] as String?)?.trim() ?? '';
    final host = (json['host'] as String).trim();
    final key = (json['key'] as String).trim();
    if (host.isEmpty || key.isEmpty) throw const FormatException();
    return ServerProfile(
        name: name.isEmpty ? '默认服务器' : name, host: host, key: key);
  }
}

void main() => runApp(
    PictrelMesh(Directory('${Platform.environment['APPDATA']}\\PictrelMesh')));

class PictrelMesh extends StatefulWidget {
  const PictrelMesh(this.directory, {super.key});
  final Directory directory;
  @override
  State<PictrelMesh> createState() => _PictrelMeshState();
}

class _PictrelMeshState extends State<PictrelMesh> {
  late final preference =
      File.fromUri(widget.directory.uri.resolve('theme.txt'));
  late ThemeMode mode = readAppearance(preference);
  final light = clientTheme(Brightness.light);
  final dark = clientTheme(Brightness.dark);
  final messenger = GlobalKey<ScaffoldMessengerState>();

  @override
  void initState() {
    super.initState();
    unawaited(window.invokeMethod<void>('theme', mode.name));
  }

  void changeTheme(ThemeMode next) {
    setState(() => mode = next);
    unawaited(window.invokeMethod<void>('theme', mode.name));
    try {
      widget.directory.createSync(recursive: true);
      final tmp = File('${preference.path}.$pid.tmp');
      tmp.writeAsStringSync(mode.name, flush: true);
      tmp.renameSync(preference.path);
    } on FileSystemException {
      messenger.currentState?.showSnackBar(
          const SnackBar(content: Text('已切换主题，但无法保存。请检查应用数据目录权限。')));
    }
  }

  @override
  Widget build(BuildContext context) => MaterialApp(
        title: 'PictrelMesh',
        debugShowCheckedModeBanner: false,
        scaffoldMessengerKey: messenger,
        theme: light,
        darkTheme: dark,
        themeMode: mode,
        home: Home(
            config: File.fromUri(widget.directory.uri.resolve('server.json')),
            appearance: AppearanceMenu(mode: mode, onChanged: changeTheme)),
      );
}

class Home extends StatefulWidget {
  const Home({super.key, required this.config, required this.appearance});
  final File config;
  final AppearanceMenu appearance;
  @override
  State<Home> createState() => _HomeState();
}

class _HomeState extends State<Home> {
  final engine = Engine();
  final name = TextEditingController(),
      host = TextEditingController(),
      key = TextEditingController(),
      id = TextEditingController();
  File get config => widget.config;
  List<ServerProfile> profiles = [];
  int selectedProfile = 0;
  int sessionNode = 0;
  int? switchingTo;
  bool canSwitch = false;
  String nodeState = '';
  int? editingProfile;
  ServerProfile? get selected =>
      profiles.isEmpty ? null : profiles[selectedProfile];
  String get savedHost => selected?.host ?? '';
  ColorScheme get colors => Theme.of(context).colorScheme;
  Color get muted => colors.onSurfaceVariant;
  final zoom = TransformationController();
  String state = 'home', detail = '', error = '';
  bool watching = false, full = false;
  int generation = 0;
  bool showPanel = true;
  String metrics = '';
  int preferredRoute = 0, quality = 2, targetFps = 30;
  int? textureId;
  double? aspect;
  Timer? timer;
  String get route => detail == 'direct' ? '直连' : '中转';
  @override
  void initState() {
    super.initState();
    if (config.existsSync()) {
      try {
        final values =
            jsonDecode(config.readAsStringSync()) as Map<String, dynamic>;
        final stored = values['profiles'];
        if (stored is List) {
          final loaded = stored
              .cast<Map<String, dynamic>>()
              .map(ServerProfile.fromJson)
              .toList();
          if (loaded.isNotEmpty) {
            selectedProfile =
                (values['selected'] as int? ?? 0).clamp(0, loaded.length - 1);
          }
          profiles = loaded;
        } else {
          profiles = [ServerProfile.fromJson(values)];
        }
      } catch (_) {
        error = '读取服务器配置失败，请重新设置';
      }
    }
    if (profiles.isEmpty) state = 'settings';
  }

  void openPage(String page) => setState(() {
        state = page;
        error = '';
      });

  void editProfile([int? index]) {
    editingProfile = index;
    final profile = index == null ? null : profiles[index];
    name.text = profile?.name ?? '';
    host.text = profile?.host ?? '';
    key.text = profile?.key ?? '';
    openPage('settings');
  }

  void store(List<ServerProfile> next, int index, {String page = 'home'}) {
    try {
      config.parent.createSync(recursive: true);
      final tmp = File('${config.path}.$pid.tmp');
      tmp.writeAsStringSync(jsonEncode({'selected': index, 'profiles': next}),
          flush: true);
      tmp.renameSync(config.path);
    } on FileSystemException {
      setState(() => error = '无法写入设置，请检查应用数据目录权限');
      return;
    }
    if (next.isEmpty ||
        selected?.host != next[index].host ||
        selected?.key != next[index].key) {
      id.clear();
    }
    profiles = next;
    selectedProfile = index;
    if (next.isEmpty) {
      editProfile();
    } else {
      openPage(page);
    }
  }

  void save() {
    final profileName = name.text.trim();
    final h = host.text.trim(), k = key.text.trim();
    if (profileName.isEmpty) {
      setState(() => error = '请输入服务器名称');
      return;
    }
    final parts = h.split(':');
    final port = parts.length == 1 ? 21116 : int.tryParse(parts.last) ?? 0;
    if (parts.length > 2 ||
        !RegExp(r'^[a-zA-Z0-9.-]+$').hasMatch(parts.first) ||
        port < 1 ||
        port >= 65535) {
      setState(() => error = '请输入域名或 IPv4 地址，可附加 1 至 65534 的端口');
      return;
    }
    final String publicKey;
    try {
      final bytes = base64Decode(k);
      if (bytes.length != 32) throw const FormatException();
      publicKey = base64Encode(bytes);
    } on FormatException {
      setState(() => error = '请复制服务器日志中 Public key 后面的完整公钥');
      return;
    }
    if (profiles.asMap().entries.any((e) =>
        e.key != editingProfile &&
        e.value.name.toLowerCase() == profileName.toLowerCase())) {
      setState(() => error = '已有同名服务器，请换一个名称');
      return;
    }
    final profile = ServerProfile(name: profileName, host: h, key: publicKey);
    final next = [...profiles];
    if (editingProfile == null) {
      next.add(profile);
      store(next, next.length - 1);
    } else {
      next[editingProfile!] = profile;
      store(next, selectedProfile, page: 'profiles');
    }
  }

  Future<void> _deleteProfile(int index) async {
    final confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
              title: const Text('删除服务器配置？'),
              content: Text('将删除“${profiles[index].name}”的本地配置。'),
              actions: [
                TextButton(
                    onPressed: () => Navigator.pop(context, false),
                    child: const Text('取消')),
                FilledButton(
                    onPressed: () => Navigator.pop(context, true),
                    child: const Text('删除'))
              ],
            ));
    if (!mounted || confirmed != true) return;
    final next = [...profiles]..removeAt(index);
    final current = next.indexOf(selected!);
    store(next, current < 0 ? 0 : current, page: 'profiles');
  }

  Widget serverSelector(ServerProfile server, {bool live = false}) {
    final current = live ? sessionNode : selectedProfile;
    final switching = live && switchingTo != null;
    final direct = detail == 'direct';
    final session = generation;
    final label = switching
        ? '正在切换到 ${profiles[switchingTo!].name}'
        : direct
            ? '直连 · 选择中转节点'
            : '中转 · ${server.name}';
    return PopupMenuButton<int>(
      enabled: !switching,
      tooltip: live ? '切换中转节点' : '切换服务器',
      constraints: const BoxConstraints.tightFor(width: 320),
      onSelected: (index) {
        if (session != generation) return;
        if (live) {
          if (state == 'viewing') changeNode(index);
          return;
        }
        if (state != 'home') return;
        if (index == -1) {
          editProfile();
        } else if (index != selectedProfile) {
          store(profiles, index);
        }
      },
      itemBuilder: (context) => [
        if (live)
          PopupMenuItem<int>(
              enabled: false,
              child: Text(
                  !canSwitch
                      ? '切换地区需要双方使用 0.4.0 或更新版本'
                      : profiles.length == 1
                          ? '双方需先在首页保存其他地区的服务器'
                          : '切换中转节点 · 仅本次观看',
                  style: TextStyle(color: muted, fontSize: 13))),
        for (final (index, profile) in profiles.indexed)
          PopupMenuItem<int>(
            value: index,
            enabled: !live ||
                canSwitch ||
                (index == current &&
                    StreamStats.parse(metrics)?.has(1) == true),
            height: 60,
            child: Semantics(
              selected: index == current && (!live || !direct),
              child: Row(children: [
                Icon(
                    index == current && (!live || !direct)
                        ? Icons.check
                        : Icons.dns_outlined,
                    color: index == current && (!live || !direct)
                        ? colors.primary
                        : muted,
                    size: 19),
                const SizedBox(width: 12),
                Expanded(
                    child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(profile.name,
                        maxLines: 1, overflow: TextOverflow.ellipsis),
                    Text(profile.host,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(fontSize: 12, color: muted)),
                  ],
                )),
              ]),
            ),
          ),
        if (!live) const PopupMenuDivider(),
        if (!live)
          const PopupMenuItem<int>(
              value: -1,
              child: Row(children: [
                Icon(Icons.add, size: 19),
                SizedBox(width: 12),
                Text('添加服务器'),
              ])),
      ],
      child: Padding(
        padding: EdgeInsets.symmetric(horizontal: live ? 4 : 12, vertical: 12),
        child: Row(mainAxisSize: MainAxisSize.min, children: [
          if (switching)
            const SizedBox.square(
                dimension: 16, child: CircularProgressIndicator(strokeWidth: 2))
          else
            Icon(live ? Icons.public : Icons.dns_outlined,
                color: colors.primary, size: 18),
          const SizedBox(width: 8),
          Flexible(
              child: Text(live ? label : '${server.name} · ${server.host}',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: colors.onSurface, fontSize: 13))),
          const SizedBox(width: 6),
          Icon(Icons.expand_more, size: 18, color: colors.primary),
        ]),
      ),
    );
  }

  void changeNode(int index) {
    if (switchingTo != null) return;
    if (index == sessionNode && StreamStats.parse(metrics)?.has(1) == true) {
      engine.preferences(2, quality, targetFps);
      setState(() => preferredRoute = 2);
      return;
    }
    if (engine.switchNode(index) == 1) {
      setState(() {
        switchingTo = index;
        nodeState = '';
      });
    } else {
      nodeNotice('当前无法切换节点，请确认双端版本和节点配置');
    }
  }

  void nodeNotice(String text) {
    ScaffoldMessenger.of(context)
      ..removeCurrentSnackBar()
      ..showSnackBar(SnackBar(
          content: Text(text),
          behavior: SnackBarBehavior.floating,
          margin: const EdgeInsets.fromLTRB(16, 0, 16, 62),
          duration: const Duration(seconds: 3)));
  }

  void updateNode(String value, bool viewer) {
    final parts = value.split(' ');
    if (parts.length < 3) return;
    final current = int.tryParse(parts[0]);
    final target = int.tryParse(parts[1]);
    if (current == null ||
        target == null ||
        current < 0 ||
        current >= profiles.length ||
        target >= profiles.length) return;
    final message = parts.skip(3).join(' ');
    if (viewer &&
        target < 0 &&
        (switchingTo != null || current != sessionNode || message.isNotEmpty)) {
      if (message.isNotEmpty) {
        nodeNotice(message);
      } else {
        preferredRoute = 2;
        nodeNotice('已切换到 ${profiles[current].name}');
      }
    }
    sessionNode = current;
    switchingTo = target < 0 ? null : target;
    canSwitch = parts[2] == '1';
    nodeState = value;
  }

  Widget profileList() =>
      Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Row(children: [
          TextButton.icon(
              onPressed: () => openPage('home'),
              icon: const Icon(Icons.arrow_back, size: 18),
              label: const Text('返回')),
          const Spacer(),
          TextButton.icon(
              onPressed: () => editProfile(),
              icon: const Icon(Icons.add, size: 18),
              label: const Text('添加服务器'))
        ]),
        const SizedBox(height: 14),
        heading('中转服务器', '点击名称切换服务器。分享者和观看者需选择相同的地址和公钥。'),
        for (var i = 0; i < profiles.length; i++) ...[
          ListTile(
            contentPadding: const EdgeInsets.symmetric(horizontal: 4),
            selected: i == selectedProfile,
            leading: Icon(i == selectedProfile
                ? Icons.check_circle_outline
                : Icons.dns_outlined),
            title: Text(profiles[i].name,
                maxLines: 1, overflow: TextOverflow.ellipsis),
            subtitle: Text(profiles[i].host,
                maxLines: 1, overflow: TextOverflow.ellipsis),
            onTap: () => store(profiles, i),
            trailing: Row(mainAxisSize: MainAxisSize.min, children: [
              IconButton(
                  tooltip: '编辑 ${profiles[i].name}',
                  icon: const Icon(Icons.edit_outlined),
                  onPressed: () => editProfile(i)),
              IconButton(
                  tooltip: '删除 ${profiles[i].name}',
                  icon: const Icon(Icons.delete_outline),
                  onPressed: () => _deleteProfile(i)),
            ]),
          ),
          const Divider(height: 1),
        ]
      ]);

  void begin() {
    if (watching && id.text.length != 9) {
      setState(() => error = '请输入 9 位分享 ID');
      return;
    }
    generation++;
    metrics = '';
    showPanel = true;
    preferredRoute = 0;
    quality = 2;
    targetFps = 30;
    final server = selected!;
    sessionNode = selectedProfile;
    switchingTo = null;
    nodeState = '';
    canSwitch = false;
    engine.start(server.host, server.key, watching ? id.text : '');
    for (final (i, node) in profiles.indexed) {
      engine.addNode(i, node.host, node.key, i == selectedProfile);
    }
    setState(() {
      state = 'connecting';
      error = '';
    });
    timer = Timer.periodic(const Duration(milliseconds: 32), (_) => poll());
  }

  void fullscreen(bool next) {
    if (full == next) return;
    unawaited(window.invokeMethod<void>(next ? 'enter' : 'exit'));
    setState(() => full = next);
  }

  void end([String message = '']) {
    generation++;
    timer?.cancel();
    engine.stop();
    fullscreen(false);
    if (state == 'viewing') {
      ScaffoldMessenger.of(context).removeCurrentSnackBar();
      unawaited(window.invokeMethod<void>('releaseTexture'));
    }
    textureId = null;
    aspect = null;
    zoom.value = Matrix4.identity();
    setState(() {
      state = 'home';
      error = message;
      detail = '';
    });
  }

  Future<void> poll() async {
    final status = engine.status();
    final phase = status.split(' ').first;
    final info =
        status.length > phase.length ? status.substring(phase.length + 1) : '';
    if (phase == 'error' || phase == 'ended') {
      end(info);
      return;
    }
    final nextMetrics = phase == 'viewing' ? engine.stats() : '';
    final entering = phase == 'viewing' && state != 'viewing';
    final nodes =
        (phase == 'viewing' || phase == 'sharing') ? engine.nodeStatus() : '';
    if (phase != state ||
        info != detail ||
        metrics != nextMetrics ||
        nodes != nodeState) {
      if (nodes != nodeState) updateNode(nodes, phase == 'viewing');
      setState(() {
        state = phase;
        detail = info;
        metrics = nextMetrics;
        aspect = StreamStats.parse(metrics)?.aspect ?? aspect;
      });
      if (phase == 'request') unawaited(window.invokeMethod<void>('request'));
    }
    if (!entering) return;
    final current = generation;
    try {
      final handle = await window.invokeMethod<int>('texture');
      if (!mounted || generation != current) return;
      if (handle == null) return end('无法初始化视频纹理');
      setState(() => textureId = handle);
    } on PlatformException {
      if (mounted && generation == current) end('画面显示失败，请重新连接');
    }
  }

  @override
  void dispose() {
    if (timer?.isActive ?? false) engine.stop();
    timer?.cancel();
    engine.dispose();
    name.dispose();
    host.dispose();
    key.dispose();
    id.dispose();
    zoom.dispose();
    super.dispose();
  }

  String get source {
    if (savedHost.isEmpty) return '便携包内的 PictrelMesh-source.zip';
    final address = savedHost.contains(':') ? savedHost : '$savedHost:21116';
    return '客户端 · 便携包内的 PictrelMesh-source.zip\n服务端 · http://$address/source.tar.gz';
  }

  void about() => showDialog<void>(
      context: context,
      builder: (context) => AlertDialog(
              title: const Text('PictrelMesh  0.4.0'),
              content: SelectableText(
                  '基于 RustDesk 与 RustDesk Server OSS 二次开发。\n本项目采用 GNU AGPL-3.0 许可。\n\n免费获取完整对应源码\n$source'),
              actions: [
                TextButton(
                    onPressed: () => showLicensePage(
                        context: context, applicationName: 'PictrelMesh'),
                    child: const Text('第三方许可')),
                FilledButton(
                    onPressed: () => Navigator.pop(context),
                    child: const Text('关闭'))
              ]));
  Widget heading(String title, String hint) =>
      Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Text(title,
            style: const TextStyle(fontSize: 28, fontWeight: FontWeight.w700)),
        const SizedBox(height: 10),
        Text(hint, style: TextStyle(fontSize: 15, height: 1.55, color: muted)),
        const SizedBox(height: 25)
      ]);
  Widget settingsPage() =>
      Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        heading(editingProfile == null ? '添加服务器' : '编辑服务器',
            '名称仅在本机显示。分享和观看时，请使用同一台服务器。'),
        TextField(
            controller: name,
            autofocus: true,
            decoration: const InputDecoration(
                labelText: '服务器名称',
                hintText: '例如：华东中转',
                prefixIcon: Icon(Icons.label_outline)),
            textInputAction: TextInputAction.next),
        const SizedBox(height: 18),
        TextField(
            controller: host,
            autofocus: false,
            decoration: const InputDecoration(
                labelText: '服务器地址',
                hintText: 'share.example.com:21116',
                prefixIcon: Icon(Icons.dns_outlined)),
            textInputAction: TextInputAction.next),
        const SizedBox(height: 18),
        TextField(
            controller: key,
            decoration: const InputDecoration(
                labelText: '服务器公钥',
                hintText: '粘贴服务端日志中的 Public key',
                prefixIcon: Icon(Icons.key_outlined)),
            onSubmitted: (_) => save()),
        const SizedBox(height: 24),
        Wrap(spacing: 12, runSpacing: 8, children: [
          FilledButton(onPressed: save, child: const Text('保存设置')),
          if (profiles.isNotEmpty)
            TextButton(
                onPressed: () => openPage('profiles'), child: const Text('取消'))
        ])
      ]);
  Widget homePage() =>
      Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Align(
            alignment: Alignment.centerLeft,
            child: SegmentedButton<bool>(
                showSelectedIcon: false,
                segments: const [
                  ButtonSegment(
                      value: false,
                      label: Text('分享我的屏幕'),
                      icon: Icon(Icons.screen_share_outlined)),
                  ButtonSegment(
                      value: true,
                      label: Text('观看屏幕'),
                      icon: Icon(Icons.desktop_windows_outlined))
                ],
                selected: {watching},
                onSelectionChanged: (s) => setState(() {
                      watching = s.first;
                      error = '';
                    }))),
        const SizedBox(height: 32),
        if (watching) ...[
          heading('输入分享 ID', '发送请求后，请等待分享者允许观看。'),
          TextField(
              controller: id,
              autofocus: true,
              onSubmitted: (_) => begin(),
              keyboardType: TextInputType.number,
              inputFormatters: [
                FilteringTextInputFormatter.digitsOnly,
                LengthLimitingTextInputFormatter(9)
              ],
              style: const TextStyle(fontSize: 23, letterSpacing: 3),
              decoration: const InputDecoration(
                  hintText: '9 位分享 ID',
                  hintStyle: TextStyle(fontSize: 16, letterSpacing: 0))),
          const SizedBox(height: 18)
        ] else
          heading('分享你的主屏幕', '先生成分享 ID。你确认观看请求后，对方才能看到画面和光标。'),
        FilledButton.icon(
            onPressed: begin,
            icon: Icon(
                watching ? Icons.arrow_forward : Icons.screen_share_outlined),
            label: Text(watching ? '请求观看' : '开始分享')),
        const SizedBox(height: 16),
        Row(children: [
          Icon(Icons.visibility_outlined, size: 17, color: muted),
          const SizedBox(width: 8),
          Flexible(
              child: Text('仅供观看，键盘和鼠标由分享者操作', style: TextStyle(color: muted)))
        ])
      ]);
  Widget sessionPage() {
    if (state == 'request') {
      return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        heading('允许对方观看主屏幕？', '请求来自 $detail。允许后，对方将看到主屏幕上的所有内容。请求在 30 秒后过期。'),
        Wrap(spacing: 16, runSpacing: 12, children: [
          OutlinedButton(
              onPressed: () => engine.decide(0), child: const Text('拒绝')),
          FilledButton(
              onPressed: () => engine.decide(1), child: const Text('允许观看'))
        ])
      ]);
    }
    final live = state == 'sharing';
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      if (state == 'waiting') ...[
        heading('等待观看请求', '将这个分享 ID 告诉对方。当前还没有发送画面。'),
        Wrap(
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: 16,
            children: [
              SelectableText(
                  detail
                      .replaceAllMapped(RegExp(r'\d{3}'), (m) => '${m[0]} ')
                      .trim(),
                  style: TextStyle(
                      fontSize: 38,
                      letterSpacing: 2,
                      color: colors.primary,
                      fontWeight: FontWeight.w700,
                      fontFeatures: const [ui.FontFeature.tabularFigures()])),
              IconButton(
                  tooltip: '复制分享 ID',
                  onPressed: () {
                    Clipboard.setData(ClipboardData(text: detail));
                    ScaffoldMessenger.of(context).showSnackBar(const SnackBar(
                        content: Text('已复制分享 ID'),
                        duration: Duration(seconds: 1)));
                  },
                  icon: const Icon(Icons.copy))
            ]),
        const SizedBox(height: 32)
      ] else if (live)
        heading(
            '正在共享主屏幕',
            switchingTo == null
                ? '1 人正在观看 · $route · 加密传输'
                : '正在切换到 ${profiles[switchingTo!].name} · 加密传输')
      else ...[
        const LinearProgressIndicator(),
        const SizedBox(height: 28),
        heading(state == 'asking' ? '等待分享者确认' : '正在建立连接',
            state == 'asking' ? '对方允许后将自动显示画面。' : savedHost)
      ],
      FilledButton.icon(
          style: live
              ? FilledButton.styleFrom(
                  backgroundColor: colors.error,
                  foregroundColor: colors.onError)
              : null,
          onPressed: () => end(),
          icon: Icon(live ? Icons.stop : Icons.close),
          label: Text(live
              ? '停止分享'
              : state == 'waiting'
                  ? '取消分享'
                  : '取消连接'))
    ]);
  }

  Widget viewer() => CallbackShortcuts(
          bindings: {
            const SingleActivator(LogicalKeyboardKey.escape): () =>
                fullscreen(false),
            const SingleActivator(LogicalKeyboardKey.f11): () =>
                fullscreen(!full)
          },
          child: Focus(
              autofocus: true,
              child: Scaffold(
                  backgroundColor: Colors.black,
                  body: Column(children: [
                    Expanded(
                        child: Stack(fit: StackFit.expand, children: [
                      textureId == null || aspect == null
                          ? const Center(child: CircularProgressIndicator())
                          : InteractiveViewer(
                              transformationController: zoom,
                              maxScale: 6,
                              child: Center(
                                  child: AspectRatio(
                                      aspectRatio: aspect!,
                                      child: Texture(
                                          textureId: textureId!,
                                          filterQuality: FilterQuality.low)))),
                      if (StreamStats.parse(metrics)
                          case final StreamStats stats when showPanel)
                        StreamPanel(
                            stats: stats,
                            preferredRoute: preferredRoute,
                            quality: quality,
                            targetFps: targetFps,
                            onChange: (r, q, fps) {
                              if (state != 'viewing') return;
                              if (switchingTo != null && r != preferredRoute) {
                                nodeNotice('请等待节点切换完成');
                                return;
                              }
                              engine.preferences(r, q, fps);
                              setState(() {
                                preferredRoute = r;
                                quality = q;
                                targetFps = fps;
                              });
                            }),
                    ])),
                    Material(
                        color: colors.surface,
                        child: IconTheme(
                            data: IconThemeData(color: colors.onSurface),
                            child: Padding(
                                padding: const EdgeInsets.symmetric(
                                    horizontal: 12, vertical: 6),
                                child: Row(children: [
                                  Expanded(
                                      child: Align(
                                          alignment: Alignment.centerLeft,
                                          child: serverSelector(
                                              profiles[sessionNode],
                                              live: true))),
                                  widget.appearance,
                                  IconButton(
                                      tooltip: showPanel ? '隐藏悬浮窗' : '显示悬浮窗',
                                      color: showPanel ? colors.primary : muted,
                                      icon: const Icon(
                                          Icons.monitor_heart_outlined),
                                      onPressed: () => setState(
                                          () => showPanel = !showPanel)),
                                  IconButton(
                                      tooltip: '适应窗口',
                                      onPressed: () =>
                                          zoom.value = Matrix4.identity(),
                                      icon: const Icon(
                                          Icons.fit_screen_outlined)),
                                  IconButton(
                                      tooltip: '全屏 F11',
                                      onPressed: () => fullscreen(!full),
                                      icon: Icon(full
                                          ? Icons.fullscreen_exit
                                          : Icons.fullscreen)),
                                  const SizedBox(width: 8),
                                  FilledButton(
                                      style: FilledButton.styleFrom(
                                          minimumSize: const Size(80, 38),
                                          foregroundColor: colors.onError,
                                          backgroundColor: colors.error),
                                      onPressed: () => end(),
                                      child: const Text('退出观看'))
                                ]))))
                  ]))));
  @override
  Widget build(BuildContext context) {
    if (state == 'viewing') return viewer();
    return Scaffold(
        body: Column(children: [
      Container(
          color: colors.surface,
          padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 10),
          child: Row(children: [
            Icon(Icons.airplay_rounded, color: colors.primary, size: 28),
            const SizedBox(width: 10),
            const Expanded(
                child: Text('PictrelMesh',
                    style:
                        TextStyle(fontSize: 19, fontWeight: FontWeight.w700))),
            TextButton(onPressed: about, child: const Text('关于与源码')),
            widget.appearance,
            if (state == 'home')
              IconButton(
                  tooltip: '服务器设置',
                  icon: const Icon(Icons.settings_outlined),
                  onPressed: () => openPage('profiles'))
          ])),
      Expanded(
          child: Center(
              child: SingleChildScrollView(
                  padding:
                      const EdgeInsets.symmetric(horizontal: 32, vertical: 24),
                  child: ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 468),
                      child: Column(
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            if (state == 'home')
                              homePage()
                            else if (state == 'profiles')
                              profileList()
                            else if (state == 'settings')
                              settingsPage()
                            else
                              sessionPage(),
                            if (error.isNotEmpty)
                              Padding(
                                  padding: const EdgeInsets.only(top: 16),
                                  child: Semantics(
                                      liveRegion: true,
                                      child: Text(error,
                                          style:
                                              TextStyle(color: colors.error))))
                          ]))))),
      if ((state == 'sharing' ? profiles[sessionNode] : selected)
          case final ServerProfile server
          when state != 'settings' && state != 'profiles')
        Padding(
            padding: const EdgeInsets.fromLTRB(22, 0, 22, 10),
            child: state == 'home'
                ? serverSelector(server)
                : Text('${server.name} · ${server.host}',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: 13, color: muted)))
    ]));
  }
}
