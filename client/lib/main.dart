import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'appearance.dart';
import 'engine.dart';
import 'stream_panel.dart';
import 'updates.dart';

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
    final size = large ? const Size(116, 52) : const Size(46, 32);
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
              ? colors.secondaryContainer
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

String groupedId(String digits) =>
    digits.replaceAllMapped(RegExp(r'\d{3}(?=\d)'), (m) => '${m[0]} ');

TextEditingValue formatId(TextEditingValue old, TextEditingValue next) {
  String digits(String text) => text.replaceAll(RegExp(r'\D'), '');
  final raw = digits(next.text);
  final text = groupedId(raw.substring(0, raw.length.clamp(0, 9)));
  int offset(int end) {
    final count =
        digits(next.text.substring(0, end.clamp(0, next.text.length))).length;
    var index = groupedId('0' * count.clamp(0, 9)).length;
    if (old.text.length > next.text.length &&
        text == old.text &&
        end > 0 &&
        next.text[end - 1] == ' ') index++;
    return index.clamp(0, text.length);
  }

  return TextEditingValue(
      text: text,
      selection: TextSelection(
          baseOffset: offset(next.selection.baseOffset),
          extentOffset: offset(next.selection.extentOffset)));
}

Future<void> copyValue(BuildContext context, String value, String label) async {
  try {
    await Clipboard.setData(ClipboardData(text: value));
    if (context.mounted) {
      ScaffoldMessenger.of(context)
        ..removeCurrentSnackBar()
        ..showSnackBar(SnackBar(
            content: Text('已复制$label'), duration: const Duration(seconds: 1)));
    }
  } on PlatformException {
    if (context.mounted) {
      await showDialog<void>(
          context: context,
          builder: (context) => AlertDialog(
              title: Text('请手动复制$label'), content: SelectableText(value)));
    }
  }
}

class RoomLink extends StatelessWidget {
  const RoomLink(this.url, {super.key});
  final String url;
  @override
  Widget build(BuildContext context) {
    final c = Theme.of(context).colorScheme;
    return Container(
        padding: const EdgeInsets.fromLTRB(14, 8, 8, 8),
        decoration: BoxDecoration(
            color: c.surfaceContainer,
            border: Border.all(color: c.outlineVariant),
            borderRadius: BorderRadius.circular(10)),
        child: Row(children: [
          Icon(Icons.link, size: 18, color: c.onSurfaceVariant),
          const SizedBox(width: 10),
          Expanded(
              child: Tooltip(
                  message: url,
                  child: Text(url,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                          fontFamily: monoFont,
                          fontFamilyFallback: monoFallback,
                          color: c.onSurfaceVariant,
                          fontSize: 13)))),
          const SizedBox(width: 8),
          OutlinedButton.icon(
              style: smallButton(),
              icon: const Icon(Icons.copy_outlined, size: 16),
              label: const Text('复制网页链接'),
              onPressed: () => copyValue(context, url, '网页链接'))
        ]));
  }
}

class Countdown extends StatefulWidget {
  const Countdown(this.start, {super.key});
  final DateTime start;
  @override
  State<Countdown> createState() => _CountdownState();
}

class _CountdownState extends State<Countdown> {
  late final Timer timer;
  int get left =>
      (30 - DateTime.now().difference(widget.start).inSeconds).clamp(0, 30);
  @override
  void initState() {
    super.initState();
    timer = Timer.periodic(const Duration(seconds: 1), (t) {
      if (left == 0) t.cancel();
      setState(() {});
    });
  }

  @override
  void dispose() {
    timer.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final c = Theme.of(context).colorScheme;
    final seconds = left;
    return Row(mainAxisSize: MainAxisSize.min, children: [
      SizedBox.square(
          dimension: 20,
          child: CircularProgressIndicator(
              value: seconds / 30,
              color: c.warning,
              backgroundColor: c.outlineVariant,
              strokeWidth: 4)),
      const SizedBox(width: 8),
      Text('$seconds 秒',
          style: TextStyle(
              fontSize: 13, fontWeight: FontWeight.w600, color: c.warning))
    ]);
  }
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
  TextEditingController? invalidField;
  ServerProfile? get selected =>
      profiles.isEmpty ? null : profiles[selectedProfile];
  String get savedHost => selected?.host ?? '';
  final viewerTheme = clientTheme(Brightness.dark);
  ColorScheme get colors => state == 'viewing'
      ? viewerTheme.colorScheme
      : Theme.of(context).colorScheme;
  Color get muted => colors.onSurfaceVariant;
  final zoom = TransformationController();
  String state = 'home', detail = '', error = '';
  bool watching = false, full = false, paused = false;
  int generation = 0;
  bool showPanel = true;
  String metrics = '';
  int preferredRoute = 0, quality = 2, targetFps = 60;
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
  final requests = <String, DateTime>{};
  DateTime? askedAt;
  final panelKey = GlobalKey();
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
    if (Platform.isWindows &&
        isInstalledWindows(File(Platform.resolvedExecutable).uri)) {
      unawaited(checkAtStartup());
    }
  }

  String? availableVersion;

  Future<void> checkAtStartup() async {
    try {
      final version = await checkForUpdate();
      if (!mounted || version == null) return;
      availableVersion = version;
      ScaffoldMessenger.of(context).showSnackBar(SnackBar(
        content: Text('发现新版本 $version'),
        action: SnackBarAction(label: '查看更新', onPressed: about),
      ));
    } on Exception catch (error) {
      debugPrint('启动检查更新失败 $error');
    }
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
    invalidField = null;
    if (profiles.isEmpty) {
      openPage('settings');
      return;
    }
    setState(() => error = '');
    showDialog<void>(
        context: context,
        barrierColor: colors.scrim,
        builder: (dialog) => StatefulBuilder(builder: (context, refresh) {
              void submit() {
                save();
                if (error.isEmpty) {
                  Navigator.pop(dialog);
                } else {
                  refresh(() {});
                }
              }

              return AlertDialog(
                  scrollable: true,
                  title: Text(index == null ? '添加服务器' : '编辑服务器'),
                  content: SizedBox(width: 372, child: settingsPage(submit)),
                  actions: [
                    OutlinedButton(
                        onPressed: () => Navigator.pop(dialog),
                        child: const Text('取消')),
                    FilledButton(onPressed: submit, child: const Text('保存设置'))
                  ]);
            })).then((_) {
      if (mounted) {
        setState(() {
          error = '';
          invalidField = null;
        });
      }
    });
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
    invalidField = name;
    final profileName = name.text.trim();
    final h = host.text.trim(), k = key.text.trim();
    if (profileName.isEmpty) {
      setState(() => error = '请输入服务器名称');
      return;
    }
    invalidField = host;
    final parts = h.split(':');
    final port = parts.length == 1 ? 21116 : int.tryParse(parts.last) ?? 0;
    if (parts.length > 2 ||
        !RegExp(r'^[a-zA-Z0-9.-]+$').hasMatch(parts.first) ||
        port < 1 ||
        port >= 65535) {
      setState(() => error = '请输入域名或 IPv4 地址，可附加 1 至 65534 的端口');
      return;
    }
    invalidField = key;
    final String publicKey;
    try {
      final bytes = base64Decode(k);
      if (bytes.length != 32) throw const FormatException();
      publicKey = base64Encode(bytes);
    } on FormatException {
      setState(() => error = '请复制服务器日志中 Public key 后面的完整公钥');
      return;
    }
    invalidField = name;
    if (profiles.asMap().entries.any((e) =>
        e.key != editingProfile &&
        e.value.name.toLowerCase() == profileName.toLowerCase())) {
      setState(() => error = '已有同名服务器，请换一个名称');
      return;
    }
    invalidField = webOrigin;
    final origin = ServerProfile.parseOrigin(webOrigin.text);
    if (origin == null) {
      setState(() => error = '请填写网页的 HTTPS 地址，可含端口，请去掉路径和参数');
      return;
    }
    invalidField = null;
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
        if (state != 'home' && state != 'profiles') return;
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
        padding: EdgeInsets.symmetric(horizontal: live ? 10 : 0, vertical: 8),
        child: Row(mainAxisSize: MainAxisSize.min, children: [
          if (switching)
            const SizedBox.square(
                dimension: 16, child: CircularProgressIndicator(strokeWidth: 2))
          else
            Icon(live ? Icons.public : Icons.dns_outlined,
                color: colors.primary, size: 18),
          if (!live ||
              MediaQuery.sizeOf(context).width >= 660 ||
              switching) ...[
            const SizedBox(width: 8),
            Flexible(
                child: Text(live ? label : '${server.name} · ${server.host}',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(color: colors.onSurface, fontSize: 13))),
            const SizedBox(width: 6),
            Icon(Icons.expand_more, size: 18, color: colors.primary)
          ],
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
        heading('中转服务器', '分享者和观看者需要选择同一台服务器，地址和公钥必须一致。',
            action: FilledButton.icon(
                style: smallButton(),
                onPressed: () => editProfile(),
                icon: const Icon(Icons.add, size: 16),
                label: const Text('添加服务器'))),
        card(
            Column(children: [
              for (final (i, profile) in profiles.indexed) ...[
                if (i > 0) const Divider(),
                ListTile(
                    contentPadding: const EdgeInsets.symmetric(horizontal: 8),
                    shape: RoundedRectangleBorder(
                        borderRadius: BorderRadius.circular(10)),
                    selected: i == selectedProfile,
                    selectedTileColor: colors.selection,
                    leading: Icon(
                        i == selectedProfile ? Icons.check : Icons.dns_outlined,
                        size: 20),
                    title: Text(profile.name,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                            fontWeight: FontWeight.w600, fontSize: 15)),
                    subtitle: Text(profile.host,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                            color: muted,
                            fontFamily: monoFont,
                            fontFamilyFallback: monoFallback,
                            fontSize: 13)),
                    onTap: () => store(profiles, i),
                    trailing: Row(mainAxisSize: MainAxisSize.min, children: [
                      if (i == selectedProfile &&
                          MediaQuery.sizeOf(context).width > 620) ...[
                        const StatusChip('当前', active: true),
                        const SizedBox(width: 12)
                      ],
                      IconButton(
                          tooltip: '编辑 ${profile.name}',
                          icon: const Icon(Icons.edit_outlined, size: 17),
                          onPressed: () => editProfile(i)),
                      const SizedBox(width: 8),
                      IconButton(
                          tooltip: '删除 ${profile.name}',
                          icon: const Icon(Icons.delete_outline, size: 17),
                          onPressed: () => _deleteProfile(i))
                    ]))
              ]
            ]),
            padding: 8),
        const SizedBox(height: 20),
        card(
            note(
                Icons.key_outlined, '首次配置请通过可信渠道核对公钥。观看中切换节点时，双方都要保存同一台目标服务器。'),
            inset: true)
      ]);

  void begin() {
    final digits = id.text.replaceAll(' ', '');
    if (watching && digits.length != 9) {
      setState(() => error = '请输入 9 位分享 ID');
      return;
    }
    generation++;
    metrics = '';
    showPanel = true;
    preferredRoute = 0;
    quality = 2;
    targetFps = 60;
    final server = selected!;
    sessionNode = selectedProfile;
    switchingTo = null;
    nodeState = '';
    canSwitch = false;
    engine.start(server.host, server.key, watching ? digits : '');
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
      requests.clear();
      askedAt = null;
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
      if (nextRoster != roster) {
        final pending = const LineSplitter()
            .convert(nextRoster)
            .where((line) => line.contains(' request '))
            .map((line) => line.split(' ').first)
            .toSet();
        requests.removeWhere((id, _) => !pending.contains(id));
        if (pending.length > requests.length) {
          for (final id in pending) {
            requests.putIfAbsent(id, DateTime.now);
          }
          unawaited(window.invokeMethod<void>('request'));
        }
      }
      if (phase == 'asking') askedAt ??= DateTime.now();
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

  static const releaseUrl = '$releasesUrl/tag/v$appVersion';

  void about() => showDialog<void>(
      context: context,
      builder: (context) => AlertDialog(
              scrollable: true,
              title: const Text('PictrelMesh  $appVersion'),
              content: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    UpdateCheck(
                        initialVersion: availableVersion,
                        activeSession: timer?.isActive ?? false),
                    const SizedBox(height: 16),
                    const Text(
                        '基于 RustDesk 与 RustDesk Server OSS 二次开发。\n本项目采用 GNU AGPL-3.0 许可。'),
                    const SizedBox(height: 18),
                    const Text('GitHub Release 源码',
                        style: TextStyle(fontWeight: FontWeight.w600)),
                    const SizedBox(height: 4),
                    SelectableText(releaseUrl,
                        style: TextStyle(color: colors.primary)),
                    Wrap(spacing: 8, children: [
                      TextButton.icon(
                          onPressed: () async {
                            final opened = await window.invokeMethod<bool>(
                                'openRelease', releaseUrl);
                            if (opened != true && context.mounted) {
                              ScaffoldMessenger.of(context).showSnackBar(
                                  const SnackBar(
                                      content: Text('无法打开浏览器，请复制地址后访问')));
                            }
                          },
                          icon: const Icon(Icons.open_in_new, size: 17),
                          label: const Text('打开 Release')),
                      TextButton.icon(
                          onPressed: () async {
                            await Clipboard.setData(
                                const ClipboardData(text: releaseUrl));
                            if (context.mounted) {
                              ScaffoldMessenger.of(context).showSnackBar(
                                  const SnackBar(
                                      content: Text('已复制 Release 地址'),
                                      duration: Duration(seconds: 2)));
                            }
                          },
                          icon: const Icon(Icons.copy_outlined, size: 17),
                          label: const Text('复制地址')),
                    ]),
                    const SizedBox(height: 8),
                    Text('在 Release 的 Assets 中选择 Source code 下载本版源码。',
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
  bool get short => MediaQuery.sizeOf(context).height < 470;
  bool get wide =>
      MediaQuery.sizeOf(context).width >= 900 &&
      MediaQuery.textScalerOf(context).scale(16) <= 20;
  Widget card(Widget child,
          {double padding = 20,
          bool inset = false,
          bool pending = false,
          Key? key}) =>
      Container(
          key: key,
          decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(14),
              boxShadow: colors.dark || inset
                  ? null
                  : [
                      BoxShadow(
                          color: colors.onSurface.withOpacity(.06),
                          offset: const Offset(0, 1),
                          blurRadius: 2),
                      BoxShadow(
                          color: colors.onSurface.withOpacity(.04),
                          offset: const Offset(0, 1),
                          blurRadius: 1)
                    ]),
          child: Material(
              color: pending
                  ? colors.selection
                  : inset
                      ? colors.surfaceContainer
                      : colors.surface,
              shape: RoundedRectangleBorder(
                  borderRadius: BorderRadius.circular(14),
                  side: BorderSide(
                      color: pending ? colors.primary : colors.outlineVariant)),
              child: Padding(padding: EdgeInsets.all(padding), child: child)));
  Widget note(IconData icon, String text) => Row(children: [
        Icon(icon, size: 16, color: muted),
        const SizedBox(width: 8),
        Expanded(
            child: Text(text, style: TextStyle(fontSize: 13, color: muted)))
      ]);
  Widget heading(String title, String hint, {Widget? action}) => Padding(
      padding: EdgeInsets.only(bottom: short ? 8 : 20),
      child: Row(children: [
        Expanded(
            child:
                Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text(title,
              style: const TextStyle(
                  fontSize: 24, height: 1.33, fontWeight: FontWeight.w700)),
          if (!short) ...[
            const SizedBox(height: 8),
            Text(hint, style: TextStyle(color: muted))
          ]
        ])),
        if (action != null) ...[const SizedBox(width: 12), action]
      ]));
  Widget settingsPage([VoidCallback? submit]) {
    Widget field(TextEditingController controller, String label, String hint,
            IconData icon) =>
        Padding(
            padding: const EdgeInsets.only(top: 16),
            child: TextField(
                controller: controller,
                autofocus: controller == name,
                textInputAction: controller == webOrigin
                    ? TextInputAction.done
                    : TextInputAction.next,
                onSubmitted:
                    controller == webOrigin ? (_) => (submit ?? save)() : null,
                decoration: InputDecoration(
                    labelText: label,
                    floatingLabelBehavior: FloatingLabelBehavior.always,
                    hintText: hint,
                    prefixIcon: Icon(icon, size: 18),
                    errorText: controller == invalidField && error.isNotEmpty
                        ? error
                        : null)));
    return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (submit == null) const Text('添加服务器', style: headingStyle),
          Text('名称仅在本机显示。分享和观看时，请使用同一台服务器。',
              style: TextStyle(color: muted, fontSize: 13)),
          field(name, '服务器名称', '例如：华东中转', Icons.label_outline),
          field(host, '服务器地址', 'share.example.com:21116', Icons.dns_outlined),
          field(key, '服务器公钥', '粘贴服务端日志中的 Public key', Icons.key_outlined),
          field(webOrigin, '网页地址（选填）', 'https://share.example.com', Icons.link),
          const SizedBox(height: 6),
          Text('留空使用服务器同名 HTTPS 地址，用于生成房间链接。',
              style: TextStyle(fontSize: 13, color: muted)),
          if (error.isNotEmpty && invalidField == null) errorMessage(),
          if (submit == null) ...[
            const SizedBox(height: 16),
            Align(
                alignment: Alignment.centerRight,
                child: FilledButton(onPressed: save, child: const Text('保存设置')))
          ]
        ]);
  }

  Widget errorMessage() => Padding(
      padding: const EdgeInsets.symmetric(vertical: 6),
      child: Semantics(
          liveRegion: true,
          child: Text(error,
              style: TextStyle(color: colors.error, fontSize: 13))));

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
        padding: EdgeInsets.zero,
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
                      labelText: live ? (paused ? '待分享的屏幕' : '切换屏幕') : '分享范围',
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
    if (screens.isEmpty || screens.length > 4 || size.width < 600 || short) {
      return screenSelector();
    }
    Widget option(ShareScreen item) {
      final active = item == screen;
      return Semantics(
          selected: active,
          button: true,
          child: Material(
              color: active ? colors.selection : colors.surface,
              shape: RoundedRectangleBorder(
                  borderRadius: BorderRadius.circular(14),
                  side: BorderSide(
                      color: active ? colors.primary : colors.outlineVariant,
                      width: active ? 1.5 : 1)),
              clipBehavior: Clip.antiAlias,
              child: InkWell(
                  onTap: () => setState(() {
                        screen = item;
                        error = '';
                      }),
                  child: Stack(children: [
                    Padding(
                        padding: EdgeInsets.all(wide ? 14 : 10),
                        child: Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              Container(
                                  height: wide ? 74 : 60,
                                  alignment: Alignment.center,
                                  decoration: BoxDecoration(
                                      color: colors.surfaceContainer,
                                      borderRadius: BorderRadius.circular(6),
                                      border: Border.all(
                                          color: colors.outlineVariant)),
                                  child: ScreenDiagram(screens, item,
                                      large: true)),
                              const SizedBox(height: 10),
                              Text(item.label,
                                  style: TextStyle(
                                      fontWeight: FontWeight.w700,
                                      color: active
                                          ? colors.primary
                                          : colors.onSurface)),
                              const SizedBox(height: 4),
                              Text(item.description,
                                  style: TextStyle(color: muted, fontSize: 13))
                            ])),
                    if (active)
                      Positioned(
                          top: 8,
                          right: 8,
                          child: Icon(Icons.check_circle,
                              size: 18, color: colors.primary))
                  ]))));
    }

    return LayoutBuilder(builder: (context, box) {
      final columns = screens.length == 1
          ? 1
          : wide
              ? 2
              : screens.length;
      return Wrap(spacing: 12, runSpacing: 12, children: [
        for (final item in screens)
          SizedBox(
              width: (box.maxWidth - 12 * (columns - 1)) / columns,
              child: option(item))
      ]);
    });
  }

  Widget summary({bool live = false}) {
    final q = gameMode ? '1080p' : sizes[shareQuality];
    final fps = gameMode ? gameFps : shareFps;
    Widget line(String label, String value, {bool alert = false}) => Padding(
        padding: const EdgeInsets.symmetric(vertical: 3),
        child: Row(children: [
          Text(label, style: TextStyle(color: muted, fontSize: 13)),
          const SizedBox(width: 12),
          Expanded(
              child: Text(value,
                  textAlign: TextAlign.end,
                  style: TextStyle(
                      fontWeight: FontWeight.w600,
                      fontSize: 13,
                      color: alert ? colors.error : colors.onSurface)))
        ]));
    return Column(children: [
      if (!live) ...[
        Row(mainAxisAlignment: MainAxisAlignment.spaceBetween, children: [
          const Text('本次分享', style: headingStyle),
          TextButton.icon(
              onPressed: sharingSettings,
              icon: const Icon(Icons.tune, size: 16),
              label: const Text('修改'))
        ]),
        const SizedBox(height: 12),
        line('画质上限', q),
        line('帧率上限', '$fps FPS'),
        line('观看人数', '最多 $capacity 人')
      ] else
        line('画质 / 帧率上限', '$q · $fps FPS'),
      line('审批方式', automatic ? '自动同意新请求' : '逐人批准', alert: automatic),
      line('游戏模式', gameMode ? '开启' : '关闭'),
      if (!live) line('编码显卡', devices[encodeAdapter])
    ]);
  }

  Widget homePage() {
    if (watching) {
      return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        heading('输入分享 ID', '输入对方发来的 9 位数字，对方允许后即可观看。'),
        card(Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Text('分享 ID',
              style: TextStyle(
                  color: muted, fontWeight: FontWeight.w600, fontSize: 13)),
          const SizedBox(height: 6),
          TextField(
              controller: id,
              autofocus: true,
              onSubmitted: (_) => begin(),
              onChanged: (_) {
                if (error.isNotEmpty) setState(() => error = '');
              },
              keyboardType: TextInputType.number,
              textAlign: TextAlign.center,
              inputFormatters: const [
                TextInputFormatter.withFunction(formatId)
              ],
              style: numberStyle.copyWith(
                  fontSize: MediaQuery.sizeOf(context).width < 600 ? 28 : 40),
              decoration: InputDecoration(
                  hintText: '123 456 789',
                  hintStyle: numberStyle.copyWith(
                      color: colors.tertiaryText,
                      fontSize:
                          MediaQuery.sizeOf(context).width < 600 ? 28 : 40))),
          if (error.isNotEmpty) errorMessage(),
          const SizedBox(height: 12),
          FilledButton(onPressed: begin, child: const Text('请求观看')),
          const SizedBox(height: 12),
          note(Icons.lock_outline, '无需登录。画面经端到端加密，服务器只转发密文。')
        ])),
        const SizedBox(height: 20),
        card(
            Row(children: [
              Expanded(
                  child: note(Icons.dns_outlined,
                      '${selected!.name}  ${selected!.host}')),
              TextButton(
                  onPressed: () => openPage('profiles'),
                  child: const Text('切换'))
            ]),
            inset: true)
      ]);
    }
    final start = FilledButton.icon(
        onPressed: screen != null ? begin : null,
        icon: const Icon(Icons.screen_share_outlined, size: 20),
        label: const Text('开始分享'));
    final options = screenOptions();
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      heading('分享我的屏幕', '选择要分享的屏幕，确认本次分享的条件。', action: sharingButton()),
      if (error.isNotEmpty) errorMessage(),
      if (wide)
        Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Expanded(
              flex: 115,
              child: card(Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Row(
                        mainAxisAlignment: MainAxisAlignment.spaceBetween,
                        children: [
                          const Text('分享范围', style: headingStyle),
                          StatusChip(
                              '${screens.where((s) => s.handle != 0).length} 块屏幕')
                        ]),
                    const SizedBox(height: 16),
                    options,
                    if (screens.length > 1) ...[
                      const SizedBox(height: 12),
                      Text('「全部屏幕」需要主动选择，画面按实际布局合成，屏幕之间的空隙显示为黑色。',
                          style: TextStyle(fontSize: 13, color: muted))
                    ]
                  ]))),
          const SizedBox(width: 24),
          Expanded(
              flex: 100,
              child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    card(summary()),
                    const SizedBox(height: 12),
                    start,
                    const SizedBox(height: 12),
                    note(Icons.visibility_outlined, '观看者只能查看画面和光标，键盘与鼠标由你操作。')
                  ]))
        ])
      else ...[
        Text(policy,
            style: TextStyle(
                fontSize: 13, color: automatic ? colors.error : muted)),
        const SizedBox(height: 10),
        options,
        const SizedBox(height: 12),
        start
      ]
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

  Widget sharingButton() => OutlinedButton.icon(
      style: smallButton(),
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
        barrierColor: colors.scrim,
        builder: (dialog) => StatefulBuilder(builder: (context, refresh) {
              Widget choice(String label, int value, Map<int, String> options,
                      ValueChanged<int> onChange) =>
                  Row(children: [
                    Expanded(child: Text(label)),
                    Container(
                        margin: const EdgeInsets.symmetric(vertical: 6),
                        height: 44,
                        padding: const EdgeInsets.symmetric(horizontal: 12),
                        decoration: BoxDecoration(
                            borderRadius: BorderRadius.circular(10),
                            border: Border.all(color: colors.outline)),
                        child: DropdownButton<int>(
                            underline: const SizedBox.shrink(),
                            borderRadius: BorderRadius.circular(10),
                            menuWidth: 248,
                            dropdownColor: colors.surface,
                            value: value,
                            items: [
                              for (final item in options.entries)
                                DropdownMenuItem(
                                    value: item.key, child: Text(item.value))
                            ],
                            onChanged: (v) {
                              if (v != null) refresh(() => onChange(v));
                            })),
                  ]);
              return AlertDialog(
                  scrollable: true,
                  title: const Wrap(
                      alignment: WrapAlignment.spaceBetween,
                      children: [Text('分享设置'), StatusChip('应用后自动保存')]),
                  content: SizedBox(
                      width: 372,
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
                                      style: SegmentedButton.styleFrom(
                                          backgroundColor:
                                              colors.surfaceContainerHighest,
                                          selectedBackgroundColor:
                                              colors.surface,
                                          selectedForegroundColor:
                                              colors.primary,
                                          side: BorderSide(
                                              color: colors.outlineVariant),
                                          padding: const EdgeInsets.symmetric(
                                              horizontal: 4),
                                          shape: RoundedRectangleBorder(
                                              borderRadius:
                                                  BorderRadius.circular(10))),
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
                            const Divider(height: 20),
                            choice(
                                '观看人数上限',
                                limit,
                                {for (int n = 1; n <= 8; n++) n: '$n 人'},
                                (v) => limit = v),
                            const Divider(height: 20),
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
                    OutlinedButton(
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
    final connecting = phase == 'connecting';
    final elapsed = int.parse(seconds);
    final duration = Duration(seconds: elapsed).toString().split('.').first;
    final delay = int.parse(rtt);
    final route = phase == 'direct' ? '直连' : '中转';
    void act(int action) => engine.viewerAction(int.parse(number), action);
    Widget metric(String name, String value, [Color? color]) => Expanded(
        child: Semantics(
            label: '$name $value',
            excludeSemantics: true,
            child: Container(
                margin: const EdgeInsets.symmetric(horizontal: 2),
                padding:
                    const EdgeInsets.symmetric(horizontal: 5, vertical: 10),
                decoration: BoxDecoration(
                    color: colors.surfaceContainer,
                    borderRadius: BorderRadius.circular(10),
                    border: Border.all(color: colors.outlineVariant)),
                child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      SizedBox(
                          height: 25,
                          child: FittedBox(
                              fit: BoxFit.scaleDown,
                              child: Text(value,
                                  style: headingStyle.copyWith(color: color)))),
                      Text(name, style: TextStyle(color: muted, fontSize: 12))
                    ]))));
    return card(
        Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Row(children: [
            CircleAvatar(
                radius: 17,
                backgroundColor: colors.secondaryContainer,
                foregroundColor: colors.onSecondaryContainer,
                child: Text(number,
                    style: const TextStyle(
                        fontSize: 13, fontWeight: FontWeight.bold))),
            const SizedBox(width: 12),
            Expanded(
                child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                  Text('观看者 $number · $address',
                      style: const TextStyle(fontWeight: FontWeight.w700)),
                  Text(
                      pending
                          ? '请求观看'
                          : connecting
                              ? '正在连接…'
                              : '已连接 · $route',
                      style: TextStyle(color: muted, fontSize: 13))
                ])),
            const SizedBox(width: 8),
            if (pending)
              Countdown(requests[number]!)
            else ...[
              if (!connecting) ...[
                StatusChip(
                    paused
                        ? '暂停'
                        : source == 'sent'
                            ? '发送'
                            : '观看',
                    active: true,
                    warning: paused),
                const SizedBox(width: 8)
              ],
              TextButton(
                  style: smallButton(
                      foreground: colors.error,
                      background: colors.errorContainer),
                  onPressed: () => act(2),
                  child: const Text('断开连接'))
            ]
          ]),
          if (pending) ...[
            const SizedBox(height: 12),
            sessionActions(
                OutlinedButton(
                    style: smallButton(),
                    onPressed: () => act(0),
                    child: const Text('拒绝')),
                FilledButton(
                    style: smallButton(),
                    onPressed: () => act(1),
                    child: const Text('允许观看')))
          ] else if (!connecting && !paused) ...[
            const SizedBox(height: 12),
            Row(children: [
              metric('分辨率', width == '0' ? '—' : '$width × $height'),
              metric('帧率', fps == '65535' ? '测量中' : '$fps FPS'),
              metric('往返延迟', delay == 65535 ? '测量中' : '$rtt ms',
                  colors.latency(delay)),
              metric('观看时长', elapsed < 3600 ? duration.substring(2) : duration)
            ]),
            const SizedBox(height: 12),
            Text(
                [
                  encoder,
                  if (width != '0' && const {'igpu', 'dgpu'}.contains(codec))
                    '采集 $captureMs ms · 转换与编码 $encodeMs ms',
                  if (width != '0' &&
                      const {'gpu', 'async', 'nv12'}.contains(codec))
                    '采集 $captureMs ms · 缩放提交 $scaleMs ms · 编码含排队 $encodeMs ms'
                ].join('　'),
                style: TextStyle(fontSize: 13, color: muted))
          ]
        ]),
        key: ValueKey(number),
        pending: pending,
        padding: 16);
  }

  Widget waitingPage() {
    final step = askedAt == null
        ? 0
        : state == 'asking'
            ? 1
            : 2;
    final steps = ['连接节点', '等待分享者允许', '协商加密通道'];
    return card(
        Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Semantics(
          liveRegion: true,
          child: Text(watching ? steps[step] : '正在建立连接', style: headingStyle)),
      const SizedBox(height: 12),
      Text(savedHost, style: TextStyle(color: muted)),
      const SizedBox(height: 16),
      for (var i = 0; i < (watching ? 3 : 1); i++)
        Padding(
            padding: const EdgeInsets.symmetric(vertical: 8),
            child: Row(children: [
              if (i == step)
                const SizedBox.square(
                    dimension: 18,
                    child: CircularProgressIndicator(strokeWidth: 2))
              else
                Icon(i < step ? Icons.check_circle : Icons.circle_outlined,
                    color: i < step ? colors.primary : muted, size: 18),
              const SizedBox(width: 12),
              Expanded(
                  child: Text(!watching
                      ? '注册分享房间'
                      : i == 0 && step > 0
                          ? '已连接节点'
                          : steps[i])),
              if (i == 1 && step == 1) Countdown(askedAt!)
            ])),
      const SizedBox(height: 16),
      OutlinedButton(onPressed: () => end(), child: const Text('取消连接'))
    ]));
  }

  Widget sessionPage() {
    final viewers = people;
    final count =
        viewers.where((row) => row[1] == 'direct' || row[1] == 'relay').length;
    final wait = viewers.length - count;
    final actions = sessionActions(
        paused
            ? FilledButton.icon(
                onPressed: togglePause,
                icon: const Icon(Icons.play_arrow, size: 18),
                label: const Text('继续分享'))
            : OutlinedButton.icon(
                onPressed: togglePause,
                icon: const Icon(Icons.pause, size: 18),
                label: const Text('暂停分享')),
        FilledButton.icon(
            style: FilledButton.styleFrom(
                backgroundColor: colors.error, foregroundColor: colors.onError),
            onPressed: () => end(),
            icon: const Icon(Icons.stop, size: 18),
            label: const Text('停止分享')));
    final room = card(detail == 'legacy' || detail == 'offline'
        ? Text(
            detail == 'legacy'
                ? '当前服务器仅支持单人观看，请升级到 0.3.0。'
                : '服务器注册中断，暂时无法接收新请求。',
            style: TextStyle(color: colors.warning))
        : Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Expanded(
                child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                  Text('房间号 · 把这组数字告诉观看者',
                      style: TextStyle(fontSize: 13, color: muted)),
                  const SizedBox(height: 8),
                  Align(
                      alignment: Alignment.centerLeft,
                      child: FittedBox(
                          fit: BoxFit.scaleDown,
                          child: SelectableText(groupedId(detail),
                              style: numberStyle.copyWith(
                                  color: colors.primary)))),
                  const SizedBox(height: 8),
                  RoomLink(selected!.roomUrl(detail))
                ])),
            const SizedBox(width: 12),
            Column(crossAxisAlignment: CrossAxisAlignment.end, children: [
              OutlinedButton.icon(
                  style: smallButton(),
                  onPressed: () => copyValue(context, detail, '分享 ID'),
                  icon: const Icon(Icons.copy_outlined, size: 16),
                  label: const Text('复制分享 ID')),
              if (wide) ...[
                const SizedBox(height: 12),
                Text('链接打不开时请核对节点网页地址',
                    style: TextStyle(color: muted, fontSize: 13))
              ]
            ])
          ]));
    final audience =
        Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Wrap(
          alignment: WrapAlignment.spaceBetween,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            const Text('观看者', style: headingStyle),
            Semantics(
                liveRegion: true,
                child: Text(
                    '正在观看 $count / $capacity${wait > 0 ? ' · $wait 人等待中' : ''}',
                    style: TextStyle(fontSize: 13, color: muted)))
          ]),
      if (viewers.isEmpty) ...[
        const SizedBox(height: 12),
        card(
            Column(children: [
              Text('还没有观看者，把房间链接发给对方。', style: TextStyle(color: muted)),
              if (RegExp(r'^\d{9}$').hasMatch(detail))
                TextButton(
                    onPressed: () =>
                        copyValue(context, selected!.roomUrl(detail), '网页链接'),
                    child: const Text('复制邀请链接'))
            ]),
            inset: true)
      ],
      for (final row in viewers.reversed) ...[
        const SizedBox(height: 12),
        audienceRow(row)
      ]
    ]);
    final controls =
        Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      screenSelector(),
      const Divider(height: 24),
      summary(live: true),
      const SizedBox(height: 10),
      TextButton.icon(
          onPressed: sharingSettings,
          icon: const Icon(Icons.tune, size: 16),
          label: const Text('分享设置'))
    ]);
    Widget scroll(Widget child) => SingleChildScrollView(
        padding: const EdgeInsets.only(bottom: 4), child: child);
    if (!wide) {
      return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        actions,
        const SizedBox(height: 12),
        Expanded(
            child: scroll(Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
              room,
              const SizedBox(height: 16),
              card(controls),
              const SizedBox(height: 16),
              audience
            ])))
      ]);
    }
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      room,
      const SizedBox(height: 20),
      Expanded(
          child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Expanded(flex: 115, child: scroll(audience)),
        const SizedBox(width: 24),
        Expanded(
            flex: 100,
            child: card(Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  const Text('分享控制', style: headingStyle),
                  const SizedBox(height: 12),
                  actions,
                  const Divider(height: 28),
                  Flexible(child: scroll(controls)),
                ])))
      ]))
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
                  backgroundColor: colors.surfaceContainerLowest,
                  body: Column(children: [
                    Expanded(
                        child: Stack(fit: StackFit.expand, children: [
                      if (paused)
                        Center(
                            child: Column(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                              Icon(Icons.pause_circle_outline,
                                  size: 48, color: muted),
                              const SizedBox(height: 14),
                              Text('对方已暂停分享',
                                  style: TextStyle(
                                      color: colors.onSurface,
                                      fontSize: 20,
                                      fontWeight: FontWeight.w600)),
                              const SizedBox(height: 8),
                              Text('对方继续分享后，画面会自动恢复',
                                  style: TextStyle(color: muted)),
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
                          case final StreamStats stats)
                        Offstage(
                            offstage: !showPanel || paused,
                            child: StreamPanel(
                                key: panelKey,
                                switching: switchingTo != null,
                                stats: stats,
                                preferredRoute: preferredRoute,
                                quality: quality,
                                targetFps: targetFps,
                                onChange: (r, q, fps) {
                                  if (state != 'viewing') return;
                                  if (switchingTo != null &&
                                      r != preferredRoute) {
                                    nodeNotice('请等待节点切换完成');
                                    return;
                                  }
                                  engine.preferences(r, q, fps);
                                  setState(() {
                                    preferredRoute = r;
                                    quality = q;
                                    targetFps = fps;
                                  });
                                })),
                    ])),
                    viewerToolbar()
                  ]))));

  Widget viewerToolbar() {
    final width = MediaQuery.sizeOf(context).width;
    final small = width < 660;
    final tools = Row(mainAxisSize: MainAxisSize.min, children: [
      adapterMenu(),
      const SizedBox(width: 8),
      widget.appearance,
      const SizedBox(width: 8),
      if (!paused) ...[
        IconButton(
            tooltip: showPanel ? '隐藏悬浮窗' : '显示悬浮窗',
            isSelected: showPanel,
            style: IconButton.styleFrom(
                foregroundColor: showPanel ? colors.primary : muted,
                backgroundColor: showPanel ? colors.secondaryContainer : null),
            icon: const Icon(Icons.monitor_heart_outlined),
            onPressed: () => setState(() => showPanel = !showPanel)),
        const SizedBox(width: 8),
        IconButton(
            tooltip: '适应窗口',
            onPressed: () => zoom.value = Matrix4.identity(),
            icon: const Icon(Icons.fit_screen_outlined)),
      ],
      const SizedBox(width: 8),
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
                backgroundColor: colors.errorContainer,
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
              EdgeInsets.symmetric(horizontal: small ? 6 : 16, vertical: 8),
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
    if (state == 'viewing') return Theme(data: viewerTheme, child: viewer());
    final live = state == 'sharing';
    final setup = state == 'settings';
    final idle = state == 'home' || state == 'profiles';
    final narrow = MediaQuery.sizeOf(context).width < 600;
    final server = selected;
    final manage = state == 'profiles' || setup;
    Widget nav(String title, IconData icon, bool active, VoidCallback onTap) {
      final ink = active ? colors.onSecondaryContainer : muted;
      return Semantics(
          selected: active,
          child: TextButton(
              style: TextButton.styleFrom(
                  foregroundColor: ink,
                  backgroundColor: active ? colors.secondaryContainer : null,
                  padding: EdgeInsets.symmetric(
                      vertical: narrow ? 6 : 12, horizontal: 2)),
              onPressed: idle ? onTap : null,
              child: Column(mainAxisSize: MainAxisSize.min, children: [
                Icon(icon, size: 20, color: ink),
                const SizedBox(height: 4),
                Text(title,
                    style: TextStyle(
                        fontSize: 12, color: ink, fontWeight: FontWeight.w600))
              ])));
    }

    void home(bool view) {
      watching = view;
      openPage('home');
    }

    final content = live
        ? sessionPage()
        : SingleChildScrollView(
            key: ValueKey((state, watching)),
            child: Align(
                alignment: Alignment.topLeft,
                child: ConstrainedBox(
                    constraints: BoxConstraints(
                        maxWidth: state == 'home' && !watching
                            ? double.infinity
                            : setup
                                ? 420
                                : 540),
                    child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          if (state == 'home')
                            homePage()
                          else if (manage) ...[
                            if (setup) card(settingsPage()) else profileList(),
                            if (!setup &&
                                error.isNotEmpty &&
                                ModalRoute.of(context)?.isCurrent == true)
                              errorMessage()
                          ] else
                            waitingPage()
                        ]))));
    return Scaffold(
        body: Column(children: [
      Container(
          height: 56,
          color: colors.surface,
          padding: const EdgeInsets.symmetric(horizontal: 16),
          child: Row(children: [
            Container(
                width: 30,
                height: 30,
                decoration: BoxDecoration(
                    color: colors.primary,
                    borderRadius: BorderRadius.circular(8)),
                child: Icon(Icons.present_to_all_outlined,
                    size: 18, color: colors.onPrimary)),
            const SizedBox(width: 12),
            Expanded(
                child: Row(children: [
              const Flexible(
                  child: Text('PictrelMesh',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                          fontSize: 17, fontWeight: FontWeight.bold))),
              if (live) ...[
                const SizedBox(width: 12),
                Semantics(
                    liveRegion: true,
                    child: StatusChip(paused ? '已暂停分享' : '正在分享',
                        active: true, warning: paused, dot: true))
              ]
            ])),
            adapterMenu(),
            const SizedBox(width: 12),
            widget.appearance,
            const SizedBox(width: 12),
            IconButton(
                onPressed: about,
                tooltip: '关于与源码',
                icon: const Icon(Icons.info_outline))
          ])),
      const Divider(),
      Expanded(
          child: Row(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Container(
            width: narrow ? 76 : 96,
            padding:
                EdgeInsets.symmetric(horizontal: 8, vertical: short ? 6 : 16),
            decoration: BoxDecoration(
                color: colors.surface,
                border:
                    Border(right: BorderSide(color: colors.outlineVariant))),
            child: SingleChildScrollView(
                child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                  nav(narrow ? '分享屏幕' : '分享', Icons.screen_share_outlined,
                      !manage && !watching, () => home(false)),
                  const SizedBox(height: 4),
                  nav(narrow ? '观看屏幕' : '观看', Icons.ondemand_video_outlined,
                      !manage && watching, () => home(true)),
                  const SizedBox(height: 4),
                  Tooltip(
                      message: setup ? '请先保存服务器' : '服务器设置',
                      child: nav('服务器', Icons.dns_outlined, manage,
                          () => openPage('profiles')))
                ]))),
        Expanded(
            child: Padding(
                padding: EdgeInsets.symmetric(
                    horizontal: wide ? 40 : 16,
                    vertical: short
                        ? 10
                        : wide
                            ? 32
                            : 16),
                child: content))
      ])),
      Container(
          height: 40,
          padding: const EdgeInsets.symmetric(horizontal: 16),
          decoration: BoxDecoration(
              color: colors.surface,
              border: Border(top: BorderSide(color: colors.outlineVariant))),
          child: Row(children: [
            Expanded(
                child: Align(
                    alignment: Alignment.centerLeft,
                    child: server == null
                        ? Text('请先添加服务器',
                            style: TextStyle(color: muted, fontSize: 13))
                        : idle
                            ? serverSelector(server)
                            : Text('${server.name} · ${server.host}',
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: TextStyle(fontSize: 13, color: muted)))),
            const SizedBox(width: 8),
            Tooltip(
                message: '仅供观看，键盘和鼠标由分享者操作',
                child: Row(mainAxisSize: MainAxisSize.min, children: [
                  Icon(Icons.visibility_outlined, size: 16, color: muted),
                  const SizedBox(width: 6),
                  Text('仅供观看', style: TextStyle(color: muted, fontSize: 13))
                ]))
          ]))
    ]));
  }
}
