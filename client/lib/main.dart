import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'appearance.dart';
import 'engine.dart';
import 'stream_panel.dart';

class ShareScreen {
  const ShareScreen(
      this.handle, this.label, this.position, this.resolution, this.bounds);
  final int handle;
  final String label, position, resolution;
  final Rect bounds;
  String get description =>
      position.isEmpty ? resolution : '$position · $resolution';

  static List<ShareScreen> parse(String layout, {bool remote = false}) {
    final screens = <ShareScreen>[];
    var primaryWidth = 0, primaryHeight = 0;
    for (final line in const LineSplitter().convert(layout)) {
      final fields = line.split(' ');
      final values = fields.take(6).map(int.tryParse).whereType<int>().toList();
      if (fields.length < 7 || values.length != 6) return [];
      final [handle, x, y, width, height, primary] = values;
      if (handle == 0 || width <= 0 || height <= 0) return [];
      if (remote &&
          (handle != screens.length + 1 ||
              primary != (screens.isEmpty ? 1 : 0))) return [];
      final number =
          RegExp(r'DISPLAY(\d+)$').firstMatch(fields.last)?.group(1) ??
              '${screens.length + 1}';
      if (primary == 1) {
        primaryWidth = width;
        primaryHeight = height;
      } else if (screens.isEmpty) {
        return [];
      }
      final position = primary == 1
          ? '主屏'
          : x + width <= 0
              ? '左侧'
              : x >= primaryWidth
                  ? '右侧'
                  : y >= primaryHeight
                      ? '下方'
                      : y + height <= 0
                          ? '上方'
                          : '副屏';
      screens.add(ShareScreen(
          handle,
          '屏幕 $number',
          position,
          '$width × $height',
          Rect.fromLTWH(x.toDouble(), y.toDouble(), width.toDouble(),
              height.toDouble())));
    }
    if (remote && screens.length < 2) return [];
    if (screens.length > 1) {
      final desktop =
          screens.map((s) => s.bounds).reduce((a, b) => a.expandToInclude(b));
      screens
          .add(ShareScreen(0, '全部屏幕', '', '合并 ${screens.length} 块屏幕', desktop));
    }
    return screens;
  }
}

class ScreenDiagram extends StatelessWidget {
  const ScreenDiagram(this.screens, this.highlight,
      {super.key, this.large = false});
  final List<ShareScreen> screens;
  final ShareScreen highlight;
  final bool large;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final area = screens.last.bounds;
    final size = large ? const Size(86, 46) : const Size(46, 32);
    final scale =
        (size.width / area.width).clamp(0.0, size.height / area.height);
    final offset = size.center(Offset.zero) - area.center * scale;
    Widget monitor(ShareScreen item) {
      final active = highlight.handle == 0 || item == highlight;
      final r = item.bounds;
      final bounds = Rect.fromPoints(
          r.topLeft * scale + offset, r.bottomRight * scale + offset);
      return Positioned.fromRect(
        rect: bounds.deflate((bounds.shortestSide / 8).clamp(0.0, 1.25)),
        child: DecoratedBox(
            decoration: BoxDecoration(
          color: active
              ? colors.primary.withOpacity(.2)
              : colors.surfaceContainerHighest,
          border: Border.all(
              color: active ? colors.primary : colors.outline,
              width: active && large ? 1.6 : 1),
          borderRadius: BorderRadius.circular(large ? 4 : 2),
        )),
      );
    }

    return SizedBox.fromSize(
        size: size,
        child: Stack(children: [
          for (final s in screens)
            if (s.handle != 0) monitor(s)
        ]));
  }
}

class ServerProfile {
  const ServerProfile(
      {required this.name,
      required this.host,
      required this.key,
      this.webOrigin = ''});
  final String name, host, key, webOrigin;

  static String? parseOrigin(String address) {
    final input = address.trim();
    if (input.isEmpty) return '';
    final uri = Uri.tryParse(input.contains('://') ? input : 'https://$input');
    if (uri == null ||
        !uri.hasAuthority ||
        uri.host.isEmpty ||
        !RegExp(r'^[a-zA-Z0-9.-]+$').hasMatch(uri.host) ||
        uri.userInfo.isNotEmpty ||
        uri.hasQuery ||
        uri.hasFragment ||
        (uri.path.isNotEmpty && uri.path != '/') ||
        (uri.scheme != 'https' &&
            !(uri.scheme == 'http' && isLocal(uri.host))) ||
        uri.port < 1 ||
        uri.port > 65535) return null;
    return uri.origin;
  }

  static bool isLocal(String host) =>
      host == 'localhost' || host == '127.0.0.1';

  String roomUrl(String id) {
    final parts = host.toLowerCase().split(':');
    final origin = webOrigin.isNotEmpty
        ? webOrigin
        : isLocal(parts.first)
            ? 'http://${parts.first}:${parts.length == 1 ? '21116' : parts.last}'
            : 'https://${parts.first}';
    return '$origin/room/$id';
  }

  Map<String, String> toJson() => {
        'name': name,
        'host': host,
        'key': key,
        if (webOrigin.isNotEmpty) 'webOrigin': webOrigin
      };
  factory ServerProfile.fromJson(Map<String, dynamic> json) {
    final name = (json['name'] as String?)?.trim() ?? '';
    final host = (json['host'] as String).trim();
    final key = (json['key'] as String).trim();
    if (host.isEmpty || key.isEmpty) throw const FormatException();
    return ServerProfile(
        name: name.isEmpty ? '默认服务器' : name,
        host: host,
        key: key,
        webOrigin: parseOrigin(json['webOrigin'] as String? ?? '') ?? '');
  }
}

void main() => runApp(
    PictrelMesh(Directory('${Platform.environment['APPDATA']}\\PictrelMesh')));

class RoomLink extends StatelessWidget {
  const RoomLink(this.url, {super.key});
  final String url;

  @override
  Widget build(BuildContext context) => Row(children: [
        const SizedBox(width: 8),
        Expanded(
            child: Tooltip(
                message: url,
                child: Text(url,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                        color: Theme.of(context).colorScheme.onSurfaceVariant,
                        fontSize: 13)))),
        TextButton.icon(
            icon: const Icon(Icons.link, size: 18),
            label: const Text('复制网页链接'),
            onPressed: () async {
              try {
                await Clipboard.setData(ClipboardData(text: url));
                if (!context.mounted) return;
                ScaffoldMessenger.of(context).showSnackBar(const SnackBar(
                    content: Text('已复制网页链接'), duration: Duration(seconds: 1)));
              } on PlatformException {
                if (!context.mounted) return;
                await showDialog<void>(
                    context: context,
                    builder: (context) => AlertDialog(
                        title: const Text('请手动复制网页链接'),
                        content: SelectableText(url)));
              }
            }),
      ]);
}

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
      webOrigin = TextEditingController(),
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
  bool watching = false, full = false, paused = false;
  int generation = 0;
  bool showPanel = true;
  String metrics = '';
  int preferredRoute = 0, quality = 2, targetFps = 30;
  int? textureId;
  double? aspect;
  Timer? timer;
  static const sizes = ['540p', '720p', '1080p', '1440p', '4K'];
  static const rates = [15, 24, 30, 60, 90, 120, 144];
  int shareQuality = 4, shareFps = 144, capacity = 1;
  bool automatic = false, gameMode = false;
  int gameFps = 60;
  int encodeAdapter = 0, decodeAdapter = 0;
  static const devices = ['自动', '核显', '独显'];

  int gameOption(bool enabled, int rate) => !enabled
      ? 0
      : rate == 30
          ? 2
          : 1;
  String roster = '';
  List<List<String>> get people => const LineSplitter()
      .convert(roster)
      .map((line) => line.split(' '))
      .where((row) => row.length == 13)
      .toList();
  String layout = '';
  List<ShareScreen> screens = [];
  ShareScreen? screen;
  String remoteLayout = '';
  List<ShareScreen> remoteScreens = [];
  int viewingScreen = 0;

  Future<void> refreshScreens() async {
    final next = await window.invokeMethod<String>('displays') ?? '';
    if (!mounted || next == layout) return;
    if (!watching && (timer?.isActive ?? false)) {
      end('屏幕布局已变化，请重新选择屏幕并开始分享');
    }
    setState(() {
      layout = next;
      screens = ShareScreen.parse(next);
      screen = screens.firstOrNull;
    });
  }

  bool applyScreen(ShareScreen target) {
    if (engine.selectDisplay(layout, target.handle)) return true;
    end('屏幕布局已变化，请重新选择屏幕并开始分享');
    unawaited(refreshScreens());
    return false;
  }

  void togglePause() {
    if (state != 'sharing') return;
    if (paused) {
      if (screen == null || !applyScreen(screen!)) return;
    } else {
      engine.pause();
    }
    setState(() => paused = !paused);
  }

  @override
  void initState() {
    super.initState();
    window.setMethodCallHandler((call) async {
      if (call.method == 'displaysChanged') await refreshScreens();
    });
    unawaited(refreshScreens());
    readShareSettings();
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
    webOrigin.text = profile?.webOrigin ?? '';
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
    final origin = ServerProfile.parseOrigin(webOrigin.text);
    if (origin == null) {
      setState(() => error = '请填写网页的 HTTPS 地址，可含端口，请去掉路径和参数');
      return;
    }
    final profile = ServerProfile(
        name: profileName, host: h, key: publicKey, webOrigin: origin);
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
    engine.adapters(encodeAdapter, decodeAdapter);
    if (!watching) {
      if (!applyScreen(screen!)) return;
      engine.shareSettings(shareQuality, shareFps, capacity, automatic ? 1 : 0,
          gameOption(gameMode, gameFps));
    }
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
    remoteLayout = '';
    remoteScreens = [];
    viewingScreen = 0;
    aspect = null;
    zoom.value = Matrix4.identity();
    setState(() {
      state = 'home';
      roster = '';
      paused = false;
      screen = screens.firstOrNull;
      error = message;
      detail = '';
    });
  }

  Future<void> poll() async {
    final status = engine.status();
    final phase = status.split(' ').first;
    final remotePaused = phase == 'viewing' && status.endsWith(' paused');
    final info = phase == 'viewing'
        ? status.split(' ')[1]
        : status.length > phase.length
            ? status.substring(phase.length + 1)
            : '';
    if (phase == 'error' || phase == 'ended') {
      end(info);
      return;
    }
    final nextMetrics = phase == 'viewing' ? engine.stats() : '';
    final nextLayout = phase == 'viewing' ? engine.remoteLayout() : '';
    final entering = phase == 'viewing' && state != 'viewing';
    final nodes = phase == 'viewing' ? engine.nodeStatus() : '';
    final nextRoster = phase == 'sharing' ? engine.viewers() : '';
    if (phase != state ||
        (phase == 'viewing' && paused != remotePaused) ||
        info != detail ||
        metrics != nextMetrics ||
        nextLayout != remoteLayout ||
        nextRoster != roster ||
        nodes != nodeState) {
      if (nextRoster != roster &&
          const LineSplitter().convert(nextRoster).any(
              (line) => line.contains(' request ') && !roster.contains(line))) {
        unawaited(window.invokeMethod<void>('request'));
      }
      if (nodes != nodeState) updateNode(nodes, phase == 'viewing');
      setState(() {
        state = phase;
        detail = info;
        metrics = nextMetrics;
        roster = nextRoster;
        if (nextLayout != remoteLayout) {
          remoteLayout = nextLayout;
          remoteScreens = ShareScreen.parse(nextLayout, remote: true);
          viewingScreen = 0;
          zoom.value = Matrix4.identity();
        }
        if (phase == 'viewing') paused = remotePaused;
        final stats = StreamStats.parse(metrics);
        if (stats != null && !stats.game) {
          targetFps = stats.requestedFps ?? targetFps;
        }
        final nextAspect = paused ? null : stats?.aspect;
        if (nextAspect != null) {
          if (aspect != null && (aspect! - nextAspect).abs() > 0.01) {
            zoom.value = Matrix4.identity();
          }
          aspect = nextAspect;
        }
      });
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
    window.setMethodCallHandler(null);
    if (timer?.isActive ?? false) engine.stop();
    timer?.cancel();
    engine.dispose();
    name.dispose();
    host.dispose();
    webOrigin.dispose();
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

  static const repository = 'https://github.com/nulijiazaizhong/pictrelmesh';

  void about() => showDialog<void>(
      context: context,
      builder: (context) => AlertDialog(
              scrollable: true,
              title: const Text('PictrelMesh  0.10.1'),
              content: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    const Text(
                        '基于 RustDesk 与 RustDesk Server OSS 二次开发。\n本项目采用 GNU AGPL-3.0 许可。'),
                    const SizedBox(height: 18),
                    const Text('GitHub 源码仓库',
                        style: TextStyle(fontWeight: FontWeight.w600)),
                    const SizedBox(height: 4),
                    SelectableText(repository,
                        style: TextStyle(color: colors.primary)),
                    Wrap(spacing: 8, children: [
                      TextButton.icon(
                          onPressed: () async {
                            final opened = await window
                                .invokeMethod<bool>('openRepository');
                            if (opened != true && context.mounted) {
                              ScaffoldMessenger.of(context).showSnackBar(
                                  const SnackBar(
                                      content: Text('无法打开浏览器，请复制地址后访问')));
                            }
                          },
                          icon: const Icon(Icons.open_in_new, size: 17),
                          label: const Text('打开 GitHub')),
                      TextButton.icon(
                          onPressed: () async {
                            await Clipboard.setData(
                                const ClipboardData(text: repository));
                            if (context.mounted) {
                              ScaffoldMessenger.of(context).showSnackBar(
                                  const SnackBar(
                                      content: Text('已复制 GitHub 地址'),
                                      duration: Duration(seconds: 2)));
                            }
                          },
                          icon: const Icon(Icons.copy_outlined, size: 17),
                          label: const Text('复制地址')),
                    ]),
                    const SizedBox(height: 8),
                    SelectableText('当前版本对应源码\n$source',
                        style: TextStyle(fontSize: 13, color: muted)),
                  ]),
              actions: [
                TextButton(
                    onPressed: () => showLicensePage(
                        context: context, applicationName: 'PictrelMesh'),
                    child: const Text('第三方许可')),
                FilledButton(
                    onPressed: () => Navigator.pop(context),
                    child: const Text('关闭'))
              ]));
  Widget heading(String title, String hint, {IconData? icon}) =>
      Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Row(children: [
          if (icon != null) ...[
            Icon(icon, size: 26, color: colors.primary),
            const SizedBox(width: 10)
          ],
          Expanded(
              child: Text(title,
                  style: const TextStyle(
                      fontSize: 24, height: 1.3, fontWeight: FontWeight.w700))),
        ]),
        const SizedBox(height: 6),
        Text(hint, style: TextStyle(fontSize: 14, height: 1.5, color: muted)),
        SizedBox(height: MediaQuery.sizeOf(context).height < 470 ? 12 : 18)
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
            textInputAction: TextInputAction.next),
        const SizedBox(height: 18),
        TextField(
            controller: webOrigin,
            keyboardType: TextInputType.url,
            decoration: const InputDecoration(
                labelText: '网页地址（选填）',
                hintText: 'https://share.example.com',
                helperText: '留空使用服务器同名 HTTPS 地址。独立域名或端口请填写实际网页地址。',
                helperMaxLines: 2,
                prefixIcon: Icon(Icons.link)),
            onSubmitted: (_) => save()),
        const SizedBox(height: 24),
        Wrap(spacing: 12, runSpacing: 8, children: [
          FilledButton(onPressed: save, child: const Text('保存设置')),
          if (profiles.isNotEmpty)
            TextButton(
                onPressed: () => openPage('profiles'), child: const Text('取消'))
        ])
      ]);
  Widget screenSelector({bool viewer = false}) {
    final choices = viewer ? remoteScreens : screens;
    final chosen = viewer
        ? choices.firstWhere((s) => s.handle == viewingScreen,
            orElse: () => choices.last)
        : screen;
    if (chosen == null) {
      return TextButton.icon(
          onPressed: refreshScreens,
          icon: const Icon(Icons.refresh),
          label: const Text('未识别到屏幕，点击重新检测'));
    }
    final session = generation;
    final previousLayout = layout;
    final live = state == 'sharing';
    final multiple = choices.length > 1;
    final compact = viewer && MediaQuery.sizeOf(context).width < 660;
    Widget row(ShareScreen item, {bool menu = false}) => Row(children: [
          ScreenDiagram(choices, item),
          const SizedBox(width: 12),
          Expanded(
              child: Wrap(
                  spacing: 12,
                  runSpacing: 2,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                Text(item.label,
                    style: TextStyle(
                        color: colors.onSurface,
                        fontWeight: FontWeight.w600,
                        fontSize: 15)),
                Text(item.description,
                    style: TextStyle(fontSize: 13, color: muted)),
              ])),
          if (menu && chosen == item)
            Icon(Icons.check, size: 19, color: colors.primary),
          if (!menu && multiple)
            Icon(Icons.expand_more, size: 20, color: muted),
        ]);
    return Padding(
        padding: viewer ? EdgeInsets.zero : const EdgeInsets.only(bottom: 20),
        child: PopupMenuButton<ShareScreen>(
          tooltip: viewer
              ? '切换观看屏幕'
              : live
                  ? '切换分享屏幕'
                  : '选择分享屏幕',
          enabled: multiple,
          constraints: const BoxConstraints.tightFor(width: 380),
          onSelected: (target) {
            if (!mounted || session != generation || chosen == target) return;
            if (viewer) {
              if (state != 'viewing' || paused || choices != remoteScreens) {
                return;
              }
              if (engine.viewScreen(target.handle) == 1) {
                zoom.value = Matrix4.identity();
                setState(() => viewingScreen = target.handle);
              }
              return;
            }
            if (previousLayout != layout ||
                watching ||
                (live && state != 'sharing')) return;
            if (live && !paused && !applyScreen(target)) return;
            setState(() {
              screen = target;
              error = '';
            });
          },
          itemBuilder: (_) => [
            for (final item in choices)
              PopupMenuItem(
                  value: item,
                  height: 52,
                  child: Semantics(
                      selected: chosen == item, child: row(item, menu: true)))
          ],
          child: viewer
              ? Padding(
                  padding: const EdgeInsets.all(12),
                  child: Row(mainAxisSize: MainAxisSize.min, children: [
                    Icon(
                        chosen.handle == 0
                            ? Icons.devices_outlined
                            : Icons.desktop_windows_outlined,
                        color: colors.primary,
                        size: 20,
                        semanticLabel: compact ? chosen.label : null),
                    if (!compact) ...[
                      const SizedBox(width: 8),
                      Text(chosen.label,
                          style:
                              TextStyle(color: colors.onSurface, fontSize: 13)),
                      const SizedBox(width: 4),
                      const Icon(Icons.expand_more, size: 18),
                    ],
                  ]),
                )
              : InputDecorator(
                  decoration: InputDecoration(
                      labelText: live ? '切换分享屏幕' : '分享范围',
                      isDense: true,
                      contentPadding: const EdgeInsets.symmetric(
                          horizontal: 14, vertical: 16),
                      enabledBorder: OutlineInputBorder(
                          borderRadius: BorderRadius.circular(10),
                          borderSide:
                              BorderSide(color: colors.outlineVariant))),
                  child: row(chosen)),
        ));
  }

  Widget screenOptions() {
    final size = MediaQuery.sizeOf(context);
    if (screens.length < 3 ||
        screens.length > 4 ||
        size.width < 600 ||
        size.height < 470 ||
        MediaQuery.textScalerOf(context).scale(14) > 16) {
      return screenSelector();
    }
    Widget option(ShareScreen item) {
      final active = screen == item;
      final shape = RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(12),
          side: BorderSide(
              color: active ? colors.primary : colors.outlineVariant,
              width: active ? 1.5 : 1));
      return Expanded(
          child: Semantics(
              selected: active,
              button: true,
              child: Material(
                color: active
                    ? Color.alphaBlend(
                        colors.primary.withOpacity(.075), colors.surface)
                    : colors.surface,
                shape: shape,
                clipBehavior: Clip.antiAlias,
                child: InkWell(
                    onTap: () => setState(() {
                          screen = item;
                          error = '';
                        }),
                    child: Stack(children: [
                      Padding(
                          padding: const EdgeInsets.symmetric(
                              vertical: 14, horizontal: 6),
                          child: Column(
                              crossAxisAlignment: CrossAxisAlignment.stretch,
                              children: [
                                Center(
                                    child: ScreenDiagram(screens, item,
                                        large: true)),
                                const SizedBox(height: 10),
                                Text(item.label,
                                    textAlign: TextAlign.center,
                                    style: TextStyle(
                                        fontSize: 15,
                                        fontWeight: FontWeight.w600,
                                        color: active
                                            ? colors.primary
                                            : colors.onSurface)),
                                const SizedBox(height: 4),
                                FittedBox(
                                    fit: BoxFit.scaleDown,
                                    child: Text(item.description,
                                        style: TextStyle(
                                            color: muted,
                                            fontSize: 12,
                                            fontFeatures: const [
                                              ui.FontFeature.tabularFigures()
                                            ]))),
                              ])),
                      if (active)
                        Positioned(
                            top: 8,
                            right: 8,
                            child: Icon(Icons.check_circle,
                                size: 17, color: colors.primary)),
                    ])),
              )));
    }

    return Padding(
        padding: const EdgeInsets.only(bottom: 20),
        child: Row(children: [
          for (final item in screens) ...[
            if (item != screens.first) const SizedBox(width: 10),
            option(item)
          ]
        ]));
  }

  Widget homePage() {
    Widget tab(bool view, String label, IconData icon) {
      final active = view == watching;
      return Expanded(
          child: Semantics(
              selected: active,
              child: TextButton.icon(
                  style: TextButton.styleFrom(
                      backgroundColor:
                          active ? colors.surface : Colors.transparent,
                      foregroundColor: active ? colors.primary : muted,
                      minimumSize: const Size(0, 42),
                      padding: const EdgeInsets.symmetric(horizontal: 6),
                      shape: RoundedRectangleBorder(
                          borderRadius: BorderRadius.circular(8),
                          side: BorderSide(
                              color: active
                                  ? colors.outlineVariant
                                  : Colors.transparent))),
                  icon: Icon(icon, size: 19),
                  label: Text(label,
                      style: TextStyle(
                          fontWeight:
                              active ? FontWeight.w700 : FontWeight.w500)),
                  onPressed: () => setState(() {
                        watching = view;
                        error = '';
                      }))));
    }

    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Container(
          padding: const EdgeInsets.all(4),
          decoration: BoxDecoration(
              color: colors.surfaceContainerHighest,
              borderRadius: BorderRadius.circular(12)),
          child: Row(children: [
            tab(false, '分享我的屏幕', Icons.screen_share_outlined),
            tab(true, '观看屏幕', Icons.desktop_windows_outlined)
          ])),
      SizedBox(height: MediaQuery.sizeOf(context).height < 470 ? 6 : 26),
      if (watching) ...[
        heading('输入分享 ID', '输入对方发来的 9 位数字，对方允许后即可观看。'),
        TextField(
            controller: id,
            autofocus: true,
            onSubmitted: (_) => begin(),
            keyboardType: TextInputType.number,
            textAlign: TextAlign.center,
            inputFormatters: [
              FilteringTextInputFormatter.digitsOnly,
              LengthLimitingTextInputFormatter(9)
            ],
            style: const TextStyle(
                fontSize: 26,
                fontWeight: FontWeight.w600,
                letterSpacing: 5,
                fontFeatures: [ui.FontFeature.tabularFigures()]),
            decoration: const InputDecoration(
                hintText: '9 位分享 ID',
                hintStyle: TextStyle(
                    fontSize: 16,
                    letterSpacing: 0,
                    fontWeight: FontWeight.w400))),
        const SizedBox(height: 20)
      ] else ...[
        Row(children: [
          const Expanded(
              child: Text('选择分享范围',
                  style: TextStyle(fontSize: 22, fontWeight: FontWeight.w700))),
          sharingButton(),
        ]),
        Padding(
            padding: const EdgeInsets.only(bottom: 12),
            child: Text(policy,
                style: TextStyle(
                    fontSize: 13, color: automatic ? colors.error : muted))),
        screenOptions(),
      ],
      FilledButton.icon(
          onPressed: watching || screen != null ? begin : null,
          icon: Icon(
              watching ? Icons.arrow_forward : Icons.screen_share_outlined,
              size: 20),
          label: Text(watching ? '请求观看' : '开始分享'))
    ]);
  }

  Widget sessionActions(Widget first, Widget second) =>
      LayoutBuilder(builder: (context, box) {
        if (box.maxWidth < 320 ||
            MediaQuery.textScalerOf(context).scale(15) > 20) {
          return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [first, const SizedBox(height: 10), second]);
        }
        return Row(children: [
          Expanded(child: first),
          const SizedBox(width: 12),
          Expanded(child: second)
        ]);
      });

  File get shareFile => File.fromUri(config.parent.uri.resolve('share.json'));

  void readShareSettings() {
    try {
      if (!shareFile.existsSync()) return;
      final data = jsonDecode(shareFile.readAsStringSync());
      if (data
          case {
            'quality': int q,
            'fps': int fps,
            'capacity': int limit,
            'automatic': bool auto
          }
          when q >= 0 &&
              q < sizes.length &&
              rates.contains(fps) &&
              limit >= 1 &&
              limit <= 8) {
        shareQuality = q;
        shareFps = fps;
        capacity = limit;
        automatic = auto;
        gameMode = data['gameMode'] == true;
        gameFps = switch (data['gameTier']) {
          'low' => 30,
          'high' => 60,
          _ => data['gameFps'] == 60 ? 30 : 60,
        };
        int adapter(dynamic value) =>
            value is int && value >= 0 && value < devices.length ? value : 0;
        encodeAdapter = adapter(data['encodeAdapter']);
        decodeAdapter = adapter(data['decodeAdapter']);
      } else {
        throw const FormatException();
      }
    } on FormatException {
      error = '分享设置格式有误，已恢复默认值';
    } on FileSystemException {
      error = '无法读取分享设置，已恢复默认值';
    }
  }

  void saveShareSettings() {
    try {
      config.parent.createSync(recursive: true);
      final tmp = File('${shareFile.path}.$pid.tmp');
      tmp.writeAsStringSync(
          jsonEncode({
            'quality': shareQuality,
            'fps': shareFps,
            'capacity': capacity,
            'gameMode': gameMode,
            'gameTier': gameFps == 30 ? 'low' : 'high',
            'encodeAdapter': encodeAdapter,
            'decodeAdapter': decodeAdapter,
            'automatic': automatic
          }),
          flush: true);
      tmp.renameSync(shareFile.path);
    } on FileSystemException {
      nodeNotice('设置已应用，但无法保存。请检查应用数据目录权限。');
    }
  }

  String get policy {
    final video = gameMode
        ? '游戏模式 · 1080p · $gameFps FPS'
        : '${sizes[shareQuality]} · $shareFps FPS';
    return '$video · 最多 $capacity 人 · ${automatic ? '自动同意新请求' : '逐人批准'}';
  }

  Widget adapterMenu() => PopupMenuButton<int>(
        tooltip: '编解码显卡',
        icon: const Icon(Icons.memory_outlined),
        onSelected: (value) {
          setState(() {
            if (value < 3) {
              encodeAdapter = value;
            } else {
              decodeAdapter = value - 3;
            }
          });
          if (state == 'sharing' ||
              state == 'viewing' ||
              state == 'connecting') {
            engine.adapters(encodeAdapter, decodeAdapter);
          }
          saveShareSettings();
        },
        itemBuilder: (_) => [
          for (final encoding in [true, false]) ...[
            if (!encoding) const PopupMenuDivider(),
            PopupMenuItem<int>(
                enabled: false,
                height: 32,
                child: Text(encoding ? '分享端编码' : '观看端解码')),
            for (final (index, name) in devices.indexed)
              CheckedPopupMenuItem<int>(
                  value: (encoding ? 0 : 3) + index,
                  height: 38,
                  checked: (encoding ? encodeAdapter : decodeAdapter) == index,
                  child: Text(name)),
          ],
          const PopupMenuDivider(),
          const PopupMenuItem<int>(
              enabled: false,
              child: Text('所选显卡不可用时使用 CPU', style: TextStyle(fontSize: 12))),
        ],
      );

  Widget sharingButton() => TextButton.icon(
      onPressed: sharingSettings,
      icon: const Icon(Icons.tune, size: 18),
      label: const Text('分享设置'));

  Future<void> sharingSettings() async {
    final session = generation;
    var q = shareQuality, fps = shareFps, limit = capacity, auto = automatic;
    var game = gameMode, rate = gameFps;
    String warning = '';
    await showDialog<void>(
        context: context,
        builder: (dialog) => StatefulBuilder(builder: (context, refresh) {
              Widget choice(String label, int value, Map<int, String> options,
                      ValueChanged<int> onChange) =>
                  Row(children: [
                    Expanded(child: Text(label)),
                    DropdownButton<int>(
                        value: value,
                        items: [
                          for (final item in options.entries)
                            DropdownMenuItem(
                                value: item.key, child: Text(item.value))
                        ],
                        onChanged: (v) {
                          if (v != null) refresh(() => onChange(v));
                        }),
                  ]);
              return AlertDialog(
                  scrollable: true,
                  title: const Text('分享设置'),
                  content: SizedBox(
                      width: 340,
                      child: Column(
                          mainAxisSize: MainAxisSize.min,
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            SwitchListTile(
                                contentPadding: EdgeInsets.zero,
                                title: const Text('游戏模式'),
                                subtitle: const Text('锁定 1080p，优先使用低负载硬编码'),
                                value: game,
                                onChanged: (v) => refresh(() => game = v)),
                            if (game) ...[
                              SizedBox(
                                  width: double.infinity,
                                  child: SegmentedButton<int>(
                                      showSelectedIcon: false,
                                      segments: const [
                                        ButtonSegment(
                                            value: 30,
                                            label: Text('低帧率 · 30 FPS')),
                                        ButtonSegment(
                                            value: 60,
                                            label: Text('高帧率 · 60 FPS'))
                                      ],
                                      selected: {rate},
                                      onSelectionChanged: (values) =>
                                          refresh(() => rate = values.single))),
                              const SizedBox(height: 8),
                              Text(
                                  '建议分享单个屏幕。新版 Windows 观看端将同步锁定，网页请手选 1080p、$rate FPS。',
                                  style: TextStyle(fontSize: 13, color: muted)),
                            ] else ...[
                              choice('画质上限', q, sizes.asMap(), (v) => q = v),
                              choice(
                                  '帧率上限',
                                  fps,
                                  {for (final n in rates) n: '$n FPS'},
                                  (v) => fps = v),
                            ],
                            choice(
                                '观看人数上限',
                                limit,
                                {for (int n = 1; n <= 8; n++) n: '$n 人'},
                                (v) => limit = v),
                            const Divider(),
                            SwitchListTile(
                                contentPadding: EdgeInsets.zero,
                                title: const Text('自动同意新请求'),
                                value: auto,
                                onChanged: (v) => refresh(() => auto = v)),
                            Text(
                                auto
                                    ? '知道分享 ID 的人可直接观看。下次分享会继续自动同意。'
                                    : '每个请求需在 30 秒内批准，等待期间占用名额。',
                                style: TextStyle(
                                    fontSize: 13,
                                    color: auto ? colors.error : muted)),
                            if (warning.isNotEmpty)
                              Text(warning,
                                  style: TextStyle(color: colors.error)),
                          ])),
                  actions: [
                    TextButton(
                        onPressed: () => Navigator.pop(dialog),
                        child: const Text('取消')),
                    FilledButton(
                        onPressed: () {
                          if (session == generation && mounted) {
                            if (state == 'sharing' &&
                                engine.shareSettings(q, fps, limit,
                                        auto ? 1 : 0, gameOption(game, rate)) !=
                                    1) {
                              refresh(
                                  () => warning = '请先处理待审批请求或断开多余连接，再降低人数上限。');
                              return;
                            }
                            setState(() {
                              shareQuality = q;
                              shareFps = fps;
                              capacity = limit;
                              automatic = auto;
                              gameMode = game;
                              gameFps = rate;
                            });
                            saveShareSettings();
                          }
                          Navigator.pop(dialog);
                        },
                        child: const Text('应用'))
                  ]);
            }));
  }

  Widget audienceRow(List<String> row) {
    final [
      number,
      phase,
      address,
      seconds,
      width,
      height,
      fps,
      rtt,
      codec,
      source,
      captureMs,
      scaleMs,
      encodeMs
    ] = row;
    final encoder = switch (codec) {
      'igpu' => '核显 · H.264 硬编码',
      'dgpu' => '独显 · H.264 硬编码',
      'nv12' => '独显 · NVENC · 异步 NV12',
      'async' => '独显 · NVENC · 异步 GPU 缩放',
      'gpu' => '独显 · NVENC · GPU 缩放',
      'nvenc' => '独显 · NVENC 硬编码',
      'cpu' => 'OpenH264 软编码',
      _ => '准备编码',
    };
    final pending = phase == 'request';
    final duration =
        Duration(seconds: int.parse(seconds)).toString().split('.').first;
    final delay = rtt == '65535' ? '—' : '$rtt ms';
    final size = width == '0' ? '—' : '$width×$height';
    final label = source == 'sent' ? '发送' : '观看';
    final video = paused
        ? '已暂停'
        : width == '0'
            ? '正在测量'
            : '$label $size · ${fps == '65535' ? '测量中' : '$fps FPS'}';
    final route = phase == 'direct' ? '直连' : '中转';
    void act(int action) => engine.viewerAction(int.parse(number), action);
    return Column(
        key: ValueKey(number),
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Divider(),
          Row(children: [
            Expanded(
                child: Text('观看者 $number · $address',
                    style: const TextStyle(fontWeight: FontWeight.w600))),
            if (pending) ...[
              TextButton(onPressed: () => act(0), child: const Text('拒绝')),
              FilledButton(onPressed: () => act(1), child: const Text('允许观看'))
            ] else
              TextButton(
                  onPressed: () => act(2),
                  child: Text('断开连接', style: TextStyle(color: colors.error)))
          ]),
          Text(
              pending
                  ? '请求观看 · 30 秒后过期'
                  : phase == 'connecting'
                      ? '正在连接…'
                      : '$route · $encoder\n$video · 延迟 $delay · 观看 $duration',
              style: TextStyle(
                  fontSize: 13,
                  color: muted,
                  fontFeatures: const [ui.FontFeature.tabularFigures()])),
          if (!paused && const {'igpu', 'dgpu'}.contains(codec) && width != '0')
            Text('采集 $captureMs ms · 转换与编码 $encodeMs ms',
                style: TextStyle(fontSize: 12, color: muted)),
          if (!paused &&
              const {'gpu', 'async', 'nv12'}.contains(codec) &&
              width != '0')
            Text('采集 $captureMs ms · 缩放提交 $scaleMs ms · 编码含排队 $encodeMs ms',
                style: TextStyle(fontSize: 12, color: muted)),
          const SizedBox(height: 10),
        ]);
  }

  Widget sessionPage() {
    final live = state == 'sharing';
    final viewers = people;
    final count =
        viewers.where((row) => row[1] == 'direct' || row[1] == 'relay').length;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      if (live) ...[
        Row(children: [
          Expanded(
              child: Text(paused ? '已暂停分享' : '正在分享',
                  style: const TextStyle(
                      fontSize: 22, fontWeight: FontWeight.bold))),
          sharingButton()
        ]),
        Text(policy,
            style: TextStyle(
                fontSize: 13, color: automatic ? colors.error : muted)),
        const SizedBox(height: 10),
        if (detail == 'legacy')
          const Text('当前服务器仅支持单人观看，请升级到 0.3.0。')
        else if (detail == 'offline')
          const Text('服务器注册中断，暂时无法接收新请求。')
        else
          Container(
              padding: const EdgeInsets.fromLTRB(18, 12, 10, 12),
              decoration: BoxDecoration(
                  color: colors.surfaceContainer,
                  borderRadius: BorderRadius.circular(12),
                  border: Border.all(color: colors.outlineVariant)),
              child: Row(children: [
                Expanded(
                    child: FittedBox(
                        fit: BoxFit.scaleDown,
                        alignment: Alignment.centerLeft,
                        child: SelectableText(
                            detail
                                .replaceAllMapped(
                                    RegExp(r'\d{3}'), (m) => '${m[0]} ')
                                .trim(),
                            style: TextStyle(
                                fontSize: 38,
                                letterSpacing: 2,
                                color: colors.primary,
                                fontWeight: FontWeight.w700,
                                fontFeatures: const [
                                  ui.FontFeature.tabularFigures()
                                ])))),
                TextButton.icon(
                    onPressed: () {
                      Clipboard.setData(ClipboardData(text: detail));
                      ScaffoldMessenger.of(context).showSnackBar(const SnackBar(
                          content: Text('已复制分享 ID'),
                          duration: Duration(seconds: 1)));
                    },
                    icon: const Icon(Icons.copy_outlined, size: 18),
                    label: const Text('复制分享 ID'))
              ])),
        if (RegExp(r'^\d{9}$').hasMatch(detail))
          RoomLink(selected!.roomUrl(detail)),
        const SizedBox(height: 14),
        screenSelector(),
      ] else ...[
        const LinearProgressIndicator(),
        const SizedBox(height: 28),
        heading(state == 'asking' ? '等待分享者确认' : '正在建立连接',
            state == 'asking' ? '对方允许后将自动显示画面。' : savedHost)
      ],
      if (live)
        sessionActions(
            paused
                ? FilledButton.icon(
                    onPressed: togglePause,
                    icon: const Icon(Icons.play_arrow),
                    label: const Text('继续分享'))
                : OutlinedButton.icon(
                    onPressed: togglePause,
                    icon: const Icon(Icons.pause),
                    label: const Text('暂停分享')),
            FilledButton.icon(
                style: FilledButton.styleFrom(
                    backgroundColor: const Color(0xffbd303c),
                    foregroundColor: Colors.white),
                onPressed: () => end(),
                icon: const Icon(Icons.stop),
                label: const Text('停止分享')))
      else
        FilledButton.icon(
            onPressed: () => end(),
            icon: const Icon(Icons.close),
            label: const Text('取消连接')),
      if (live) ...[
        const SizedBox(height: 18),
        Text(
            '正在观看 $count / $capacity${viewers.length > count ? ' · ${viewers.length - count} 人等待中' : ''}',
            style: const TextStyle(fontSize: 16, fontWeight: FontWeight.w600)),
        for (final row in viewers.reversed) audienceRow(row),
      ]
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
                      if (paused)
                        const Center(
                            child: Column(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                              Icon(Icons.pause_circle_outline,
                                  size: 48, color: Colors.white70),
                              SizedBox(height: 14),
                              Text('对方已暂停分享',
                                  style: TextStyle(
                                      color: Colors.white,
                                      fontSize: 20,
                                      fontWeight: FontWeight.w600)),
                              SizedBox(height: 8),
                              Text('对方继续分享后，画面会自动恢复',
                                  style: TextStyle(color: Colors.white70)),
                            ]))
                      else if (textureId == null || aspect == null)
                        const Center(child: CircularProgressIndicator())
                      else
                        InteractiveViewer(
                            transformationController: zoom,
                            maxScale: 6,
                            child: Center(
                                child: AspectRatio(
                                    aspectRatio: aspect!,
                                    child: Texture(
                                        textureId: textureId!,
                                        filterQuality: FilterQuality.low)))),
                      if (StreamStats.parse(metrics)
                          case final StreamStats stats
                          when showPanel && !paused)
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
                    viewerToolbar()
                  ]))));

  Widget viewerToolbar() {
    final width = MediaQuery.sizeOf(context).width;
    final small = width < 500;
    final tools = Row(mainAxisSize: MainAxisSize.min, children: [
      adapterMenu(),
      widget.appearance,
      if (!paused) ...[
        IconButton(
            tooltip: showPanel ? '隐藏悬浮窗' : '显示悬浮窗',
            isSelected: showPanel,
            style: IconButton.styleFrom(
                foregroundColor: showPanel ? colors.primary : muted,
                backgroundColor:
                    showPanel ? colors.primary.withOpacity(.1) : null),
            icon: const Icon(Icons.monitor_heart_outlined),
            onPressed: () => setState(() => showPanel = !showPanel)),
        IconButton(
            tooltip: '适应窗口',
            onPressed: () => zoom.value = Matrix4.identity(),
            icon: const Icon(Icons.fit_screen_outlined)),
      ],
      IconButton(
          tooltip: full ? '退出全屏 Esc' : '全屏 F11',
          onPressed: () => fullscreen(!full),
          icon: Icon(full ? Icons.fullscreen_exit : Icons.fullscreen)),
      if (small)
        IconButton(
            tooltip: '退出观看',
            color: colors.error,
            onPressed: () => end(),
            icon: const Icon(Icons.logout))
      else ...[
        const SizedBox(width: 10),
        TextButton.icon(
            style: TextButton.styleFrom(
                foregroundColor: colors.error,
                backgroundColor: colors.error.withOpacity(.1),
                shape: RoundedRectangleBorder(
                    borderRadius: BorderRadius.circular(8))),
            onPressed: () => end(),
            icon: const Icon(Icons.logout, size: 17),
            label: const Text('退出观看'))
      ]
    ]);
    return Material(
        color: colors.surface,
        child: Container(
          decoration: BoxDecoration(
              border: Border(top: BorderSide(color: colors.outlineVariant))),
          padding:
              EdgeInsets.symmetric(horizontal: small ? 6 : 14, vertical: 4),
          child: Column(children: [
            Row(children: [
              if (remoteScreens.isNotEmpty && !paused) ...[
                screenSelector(viewer: true),
                Container(
                    height: 18,
                    width: 1,
                    color: colors.outlineVariant,
                    margin: const EdgeInsets.only(right: 10)),
              ],
              Expanded(
                  child: Align(
                      alignment: Alignment.centerLeft,
                      child:
                          serverSelector(profiles[sessionNode], live: true))),
              if (width >= 520) tools,
            ]),
            if (width < 520) FittedBox(fit: BoxFit.scaleDown, child: tools)
          ]),
        ));
  }

  @override
  Widget build(BuildContext context) {
    if (state == 'viewing') return viewer();
    return Scaffold(
        body: Column(children: [
      Container(
          color: colors.surface,
          padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 4),
          child: Row(children: [
            Icon(Icons.airplay_rounded, color: colors.primary, size: 26),
            const SizedBox(width: 9),
            const Expanded(
                child: Text('PictrelMesh',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style:
                        TextStyle(fontSize: 18, fontWeight: FontWeight.w700))),
            IconButton(
                onPressed: about,
                tooltip: '关于与源码',
                icon: const Icon(Icons.info_outline)),
            if (state == 'home' || state == 'sharing') adapterMenu(),
            widget.appearance,
            if (state == 'home')
              IconButton(
                  tooltip: '服务器设置',
                  icon: const Icon(Icons.settings_outlined),
                  onPressed: () => openPage('profiles'))
          ])),
      const Divider(),
      Expanded(
          child: Center(
              child: SingleChildScrollView(
                  padding:
                      const EdgeInsets.symmetric(horizontal: 24, vertical: 12),
                  child: ConstrainedBox(
                      constraints:
                          BoxConstraints(maxWidth: state == 'home' ? 520 : 468),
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
      if (selected case final ServerProfile server
          when state != 'settings' && state != 'profiles')
        Container(
            decoration: BoxDecoration(
                color: colors.surface,
                border: Border(top: BorderSide(color: colors.outlineVariant))),
            padding: const EdgeInsets.symmetric(horizontal: 12),
            constraints: const BoxConstraints(minHeight: 48),
            child: Row(children: [
              Expanded(
                  child: Align(
                      alignment: Alignment.centerLeft,
                      child: state == 'home'
                          ? serverSelector(server)
                          : Padding(
                              padding: const EdgeInsets.only(left: 8),
                              child: Text('${server.name} · ${server.host}',
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style:
                                      TextStyle(fontSize: 13, color: muted))))),
              const SizedBox(width: 8),
              Tooltip(
                  message: '仅供观看，键盘和鼠标由分享者操作',
                  child: Row(mainAxisSize: MainAxisSize.min, children: [
                    Icon(Icons.visibility_outlined, size: 16, color: muted),
                    const SizedBox(width: 6),
                    Text('仅供观看', style: TextStyle(color: muted, fontSize: 13)),
                    const SizedBox(width: 8)
                  ]))
            ]))
    ]));
  }
}
