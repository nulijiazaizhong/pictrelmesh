import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'engine.dart';

const green = Color(0xff006b59);
const ink = Color(0xff142e2b);
const muted = Color(0xff526765);
const red = Color(0xffb02d35);
const window = MethodChannel('pictrelmesh/window');

void main() => runApp(MaterialApp(
    title: 'PictrelMesh',
    debugShowCheckedModeBanner: false,
    theme: ThemeData(
      useMaterial3: true,
      fontFamily: 'Microsoft YaHei UI',
      colorScheme: ColorScheme.fromSeed(seedColor: green)
          .copyWith(primary: green, onSurface: ink),
      scaffoldBackgroundColor: const Color(0xfff7faf9),
      filledButtonTheme: FilledButtonThemeData(
          style: FilledButton.styleFrom(
              minimumSize: const Size(128, 48),
              shape: RoundedRectangleBorder(
                  borderRadius: BorderRadius.circular(10)))),
      inputDecorationTheme: InputDecorationTheme(
          filled: true,
          fillColor: Colors.white,
          border: OutlineInputBorder(borderRadius: BorderRadius.circular(10))),
    ),
    home: const Home()));

class Home extends StatefulWidget {
  const Home({super.key});
  @override
  State<Home> createState() => _HomeState();
}

class _HomeState extends State<Home> {
  final engine = Engine();
  final host = TextEditingController(),
      key = TextEditingController(),
      id = TextEditingController();
  final config =
      File('${Platform.environment['APPDATA']}\\PictrelMesh\\server.json');
  final zoom = TransformationController();
  String state = 'home', detail = '', error = '', savedHost = '', savedKey = '';
  bool watching = false, full = false, decoding = false;
  int generation = 0;
  ui.Image? image;
  Timer? timer;
  String get route => detail == 'direct' ? '直连' : '中转';
  @override
  void initState() {
    super.initState();
    if (config.existsSync()) {
      try {
        final values =
            jsonDecode(config.readAsStringSync()) as Map<String, dynamic>;
        savedHost = values['host'] as String;
        savedKey = values['key'] as String;
      } catch (e) {
        error = '读取配置失败，请重新设置服务器';
        savedHost = '';
      }
    }
    if (savedHost.isEmpty) settings();
  }

  void settings() {
    host.text = savedHost;
    key.text = savedKey;
    state = 'settings';
  }

  Future<void> save() async {
    final h = host.text.trim(), k = key.text.trim();
    final parts = h.split(':');
    final port = parts.length == 1 ? 21116 : int.tryParse(parts.last) ?? 0;
    if (parts.length > 2 ||
        !RegExp(r'^[a-zA-Z0-9.-]+$').hasMatch(parts.first) ||
        port < 1 ||
        port >= 65535) {
      setState(() => error = '请输入域名或 IPv4 地址，可附加 1 至 65534 的端口');
      return;
    }
    try {
      if (base64Decode(k).length != 32) throw const FormatException();
    } on FormatException {
      setState(() => error = '请复制服务器日志中 Public key 后面的完整公钥');
      return;
    }
    try {
      config.parent.createSync(recursive: true);
      final tmp = File('${config.path}.$pid.tmp');
      tmp.writeAsStringSync(jsonEncode({'host': h, 'key': k}), flush: true);
      tmp.renameSync(config.path);
      setState(() {
        savedHost = h;
        savedKey = k;
        state = 'home';
        error = '';
      });
    } on FileSystemException {
      setState(() => error = '无法写入设置，请检查应用数据目录权限');
    }
  }

  void begin() {
    if (watching && id.text.length != 9) {
      setState(() => error = '请输入 9 位分享 ID');
      return;
    }
    generation++;
    engine.start(savedHost, savedKey, watching ? id.text : '');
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
    image?.dispose();
    image = null;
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
    if (phase != state || info != detail) {
      setState(() {
        state = phase;
        detail = info;
      });
      if (phase == 'request') unawaited(window.invokeMethod<void>('request'));
    }
    if (phase != 'viewing' || decoding) return;
    final current = generation;
    decoding = true;
    try {
      final frame = await engine.frame();
      if (frame == null) return;
      if (!mounted || generation != current) {
        frame.dispose();
        return;
      }
      final old = image;
      setState(() => image = frame);
      old?.dispose();
    } catch (e) {
      if (mounted && generation == current) end('画面显示失败，请重新连接');
    } finally {
      decoding = false;
    }
  }

  @override
  void dispose() {
    if (timer?.isActive ?? false) engine.stop();
    timer?.cancel();
    engine.dispose();
    host.dispose();
    key.dispose();
    id.dispose();
    image?.dispose();
    zoom.dispose();
    super.dispose();
  }

  String get source {
    if (savedHost.isEmpty) return '便携包内的 PictrelMesh-source.zip';
    final address = savedHost.contains(':') ? savedHost : '$savedHost:21116';
    return 'http://$address/source.tar.gz';
  }

  void about() => showDialog<void>(
      context: context,
      builder: (context) => AlertDialog(
              title: const Text('PictrelMesh  0.1.0'),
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
        Text(hint,
            style: const TextStyle(fontSize: 15, height: 1.55, color: muted)),
        const SizedBox(height: 25)
      ]);
  Widget settingsPage() =>
      Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        heading('连接自建服务器', '分享者与观看者需要使用相同的地址和公钥。'),
        TextField(
            controller: host,
            autofocus: true,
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
          if (savedHost.isNotEmpty)
            TextButton(
                onPressed: () => setState(() {
                      state = 'home';
                      error = '';
                    }),
                child: const Text('取消'))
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
        const Row(children: [
          Icon(Icons.visibility_outlined, size: 17, color: muted),
          SizedBox(width: 8),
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
                  style: const TextStyle(
                      fontSize: 38,
                      letterSpacing: 2,
                      color: green,
                      fontWeight: FontWeight.w700,
                      fontFeatures: [ui.FontFeature.tabularFigures()])),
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
        heading('正在共享主屏幕', '1 人正在观看 · $route · 加密传输')
      else ...[
        const LinearProgressIndicator(),
        const SizedBox(height: 28),
        heading(state == 'asking' ? '等待分享者确认' : '正在建立连接',
            state == 'asking' ? '对方允许后将自动显示画面。' : savedHost)
      ],
      FilledButton.icon(
          style: live ? FilledButton.styleFrom(backgroundColor: red) : null,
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
                  backgroundColor: const Color(0xff101817),
                  body: Column(children: [
                    Expanded(
                        child: image == null
                            ? const Center(child: CircularProgressIndicator())
                            : InteractiveViewer(
                                transformationController: zoom,
                                maxScale: 6,
                                child: SizedBox.expand(
                                    child: RawImage(
                                        image: image,
                                        fit: BoxFit.contain,
                                        filterQuality: FilterQuality.medium)))),
                    Material(
                        color: const Color(0xff172826),
                        child: IconTheme(
                            data: const IconThemeData(color: Colors.white),
                            child: Padding(
                                padding: const EdgeInsets.symmetric(
                                    horizontal: 12, vertical: 6),
                                child: Row(children: [
                                  Expanded(
                                      child: Text('仅观看 · $route',
                                          overflow: TextOverflow.ellipsis,
                                          style: const TextStyle(
                                              color: Colors.white))),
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
                                          backgroundColor: red),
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
          color: Colors.white,
          padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 10),
          child: Row(children: [
            const Icon(Icons.airplay_rounded, color: green, size: 28),
            const SizedBox(width: 10),
            const Expanded(
                child: Text('PictrelMesh',
                    style:
                        TextStyle(fontSize: 19, fontWeight: FontWeight.w700))),
            TextButton(onPressed: about, child: const Text('关于与源码')),
            if (state == 'home')
              IconButton(
                  tooltip: '服务器设置',
                  icon: const Icon(Icons.settings_outlined),
                  onPressed: () => setState(() {
                        settings();
                        error = '';
                      }))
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
                                          style: const TextStyle(color: red))))
                          ]))))),
      if (savedHost.isNotEmpty && state != 'settings')
        Padding(
            padding: const EdgeInsets.only(bottom: 14),
            child: Text('服务器  $savedHost',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(fontSize: 12, color: muted)))
    ]));
  }
}
