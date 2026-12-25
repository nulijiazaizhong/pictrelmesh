import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:pictrelmesh/appearance.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:pictrelmesh/main.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late Directory directory;
  final titleModes = <String>[];
  setUp(() {
    directory = Directory.systemTemp.createTempSync('pictrelmesh-theme-');
    titleModes.clear();
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(window, (MethodCall call) async {
      if (call.method == 'theme') titleModes.add(call.arguments as String);
      return null;
    });
  });
  tearDown(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(window, null);
    directory.deleteSync(recursive: true);
  });

  testWidgets('最小窗口放大到 125% 仍可选屏、调整分享条件和输入 ID', (tester) async {
    File.fromUri(directory.uri.resolve('server.json'))
        .writeAsStringSync('{"host":"localhost","key":"test"}');
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(944, 601);
    tester.platformDispatcher.textScaleFactorTestValue = 1.25;
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(
            window,
            (call) async => call.method == 'displays'
                ? '1 0 0 1920 1080 1 DISPLAY1\n2 1920 0 1920 1080 0 DISPLAY2\n'
                : null);
    await tester.pumpWidget(PictrelMesh(directory));
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(find.text('本次分享')).dx,
        greaterThan(tester.getTopRight(find.text('分享范围')).dx));
    expect(find.text('开始分享').hitTestable(), findsOneWidget);
    await tester.tap(find.text('修改'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(SwitchListTile, '游戏模式'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('取消'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('观看'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), '01234');
    await tester.tap(find.text('请求观看'));
    await tester.pumpAndSettle();
    expect(find.text('012 34'), findsOneWidget);
    expect(find.text('请输入 9 位分享 ID'), findsOneWidget);
  });

  testWidgets('关于页显示 GitHub Release 地址，可复制、打开并查看源码位置', (tester) async {
    final version = File('pubspec.yaml')
        .readAsLinesSync()
        .singleWhere((line) => line.startsWith('version: '))
        .split(' ')
        .last;
    final url =
        'https://github.com/nulijiazaizhong/pictrelmesh/releases/tag/v$version';
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    var opened = false;
    String? copied;
    messenger.setMockMethodCallHandler(window, (call) async {
      if (call.method == 'openRelease') return opened = call.arguments == url;
      return null;
    });
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') {
        copied = call.arguments['text'] as String;
      }
      return null;
    });
    addTearDown(() =>
        messenger.setMockMethodCallHandler(SystemChannels.platform, null));
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(524, 391);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    await tester.pumpWidget(PictrelMesh(directory));
    await tester.tap(find.byTooltip('关于与源码'));
    await tester.pumpAndSettle();
    expect(find.text(url), findsOneWidget);
    expect(find.text('检查更新').hitTestable(), findsOneWidget);
    expect(find.textContaining('Source code'), findsOneWidget);
    await tester.ensureVisible(find.text('打开 Release'));
    await tester.tap(find.text('打开 Release'));
    await tester.pumpAndSettle();
    expect(opened, isTrue);
    await tester.tap(find.text('复制地址'));
    await tester.pumpAndSettle();
    expect(copied, url);
    await tester.tap(find.text('关闭'));
    await tester.pumpAndSettle();
    expect(find.text(url), findsNothing);
  });

  testWidgets('分享范围支持上方副屏和全部屏幕，仅在分享页显示', (tester) async {
    File.fromUri(directory.uri.resolve('server.json'))
        .writeAsStringSync('{"host":"localhost","key":"test"}');
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(
            window,
            (call) async => call.method == 'displays'
                ? '123 0 0 2560 1440 1 DISPLAY1\n789 3 -1600 2560 1600 0 DISPLAY2\n'
                : null);
    await tester.pumpWidget(PictrelMesh(directory));
    await tester.pumpAndSettle();
    expect(find.text('主屏 · 2560 × 1440'), findsOneWidget);
    expect(find.byType(ScreenDiagram), findsNWidgets(3));
    for (final label in ['屏幕 2', '全部屏幕', '屏幕 1']) {
      await tester.tap(find.text(label));
      await tester.pumpAndSettle();
      final selected = find
          .ancestor(of: find.text(label), matching: find.byType(InkWell))
          .first;
      expect(
          find.descendant(
              of: selected, matching: find.byIcon(Icons.check_circle)),
          findsOneWidget);
    }
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(524, 391);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    await tester.pumpAndSettle();
    final start = find.ancestor(
        of: find.text('开始分享'), matching: find.bySubtype<FilledButton>());
    expect(tester.getBottomLeft(start).dy,
        lessThanOrEqualTo(tester.getTopLeft(find.byTooltip('切换服务器')).dy));
    expect(
        find
            .descendant(of: start, matching: find.byType(InkWell))
            .hitTestable(),
        findsOneWidget);
    for (final label in ['屏幕 2', '全部屏幕', '屏幕 1']) {
      await tester.tap(find.byTooltip('选择分享屏幕'));
      await tester.pumpAndSettle();
      expect(find.text('上方 · 2560 × 1600'), findsWidgets);
      await tester.tap(find.text(label));
      await tester.pumpAndSettle();
      expect(find.text(label), findsOneWidget);
    }
    await tester.tap(find.text('观看屏幕'));
    await tester.pumpAndSettle();
    expect(find.byTooltip('选择分享屏幕'), findsNothing);
  });

  testWidgets('分享者在开始前调整画质、帧率、人数和审批方式', (tester) async {
    File.fromUri(directory.uri.resolve('server.json'))
        .writeAsStringSync('{"host":"localhost","key":"test"}');
    await tester.pumpWidget(PictrelMesh(directory));
    await tester.pumpAndSettle();
    expect(find.textContaining('最多 1 人 · 逐人批准'), findsOneWidget);
    await tester.tap(find.text('分享设置'));
    await tester.pumpAndSettle();
    for (final (index, value) in [(0, '720p'), (1, '24 FPS'), (2, '3 人')]) {
      await tester.tap(find.byType(DropdownButton<int>).at(index));
      await tester.pumpAndSettle();
      await tester.tap(find.text(value).last);
      await tester.pumpAndSettle();
    }
    await tester.tap(find.text('自动同意新请求'));
    await tester.pumpAndSettle();
    expect(find.textContaining('可直接观看'), findsOneWidget);
    await tester.tap(find.text('应用'));
    await tester.pumpAndSettle();
    expect(find.text('720p · 24 FPS · 最多 3 人 · 自动同意新请求'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(PictrelMesh(directory));
    await tester.pumpAndSettle();
    expect(find.text('720p · 24 FPS · 最多 3 人 · 自动同意新请求'), findsOneWidget);
    await tester.tap(find.text('分享设置'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('自动同意新请求'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('应用'));
    await tester.pumpAndSettle();
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(PictrelMesh(directory));
    await tester.pumpAndSettle();
    expect(find.text('720p · 24 FPS · 最多 3 人 · 逐人批准'), findsOneWidget);
  });

  testWidgets('分享编码与观看解码可独立选择并保存', (tester) async {
    File.fromUri(directory.uri.resolve('server.json'))
        .writeAsStringSync('{"host":"localhost","key":"test"}');
    await tester.pumpWidget(PictrelMesh(directory));
    await tester.pumpAndSettle();
    for (final item in [1, 5]) {
      await tester.tap(find.byTooltip('编解码显卡'));
      await tester.pumpAndSettle();
      await tester.tap(find.byType(CheckedPopupMenuItem<int>).at(item));
      await tester.pumpAndSettle();
    }
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(PictrelMesh(directory));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('编解码显卡'));
    await tester.pumpAndSettle();
    final entries = tester.widgetList<CheckedPopupMenuItem<int>>(
        find.byType(CheckedPopupMenuItem<int>));
    expect(entries.where((e) => e.checked).map((e) => e.value), [1, 5]);
  });

  testWidgets('旧游戏设置按档位迁移，新高档重启后仍为 60 FPS', (tester) async {
    File.fromUri(directory.uri.resolve('server.json'))
        .writeAsStringSync('{"host":"localhost","key":"test"}');
    for (final (extra, fps) in [
      ('', 60),
      (',"gameFps":90', 60),
      (',"gameFps":60', 30)
    ]) {
      await tester.pumpWidget(const SizedBox());
      File.fromUri(directory.uri.resolve('share.json')).writeAsStringSync(
          '{"quality":1,"fps":24,"capacity":2,"automatic":false,"gameMode":true$extra}');
      await tester.pumpWidget(PictrelMesh(directory));
      await tester.pumpAndSettle();
      expect(find.textContaining('游戏模式 · 1080p · $fps FPS'), findsOneWidget);
    }
    await tester.tap(find.text('分享设置'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('高帧率 · 60 FPS'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('应用'));
    await tester.pumpAndSettle();
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(PictrelMesh(directory));
    await tester.pumpAndSettle();
    expect(find.textContaining('游戏模式 · 1080p · 60 FPS'), findsOneWidget);
  });

  testWidgets('游戏模式记住开关，退出后恢复原有上限和审批设置', (tester) async {
    File.fromUri(directory.uri.resolve('server.json'))
        .writeAsStringSync('{"host":"localhost","key":"test"}');
    File.fromUri(directory.uri.resolve('share.json')).writeAsStringSync(
        '{"quality":1,"fps":24,"capacity":2,"automatic":false}');
    for (final enable in [true, false]) {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(PictrelMesh(directory));
      await tester.pumpAndSettle();
      expect(
          find.textContaining(
              enable ? '720p · 24 FPS' : '游戏模式 · 1080p · 30 FPS'),
          findsOneWidget);
      await tester.tap(find.text('分享设置'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('游戏模式'));
      await tester.pumpAndSettle();
      if (enable) {
        expect(find.text('高帧率 · 60 FPS'), findsOneWidget);
        await tester.tap(find.text('低帧率 · 30 FPS'));
        await tester.pumpAndSettle();
      }
      expect(find.text('帧率上限'), enable ? findsNothing : findsOneWidget);
      await tester.tap(find.text('应用'));
      await tester.pumpAndSettle();
      expect(find.textContaining('最多 2 人 · 逐人批准'), findsOneWidget);
    }
    expect(find.textContaining('720p · 24 FPS'), findsOneWidget);
  });

  testWidgets('在窄窗口复制完整网页房间链接', (tester) async {
    const profile = ServerProfile(
        name: '节点',
        host: 'mesh.example.com:21116',
        key: 'test',
        webOrigin: 'https://watch.example.com:8443');
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    String? copied;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') {
        copied = call.arguments['text'] as String;
      }
      return null;
    });
    addTearDown(() =>
        messenger.setMockMethodCallHandler(SystemChannels.platform, null));
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(
            body: SizedBox(
                width: 300, child: RoomLink(profile.roomUrl('123456789'))))));
    await tester.tap(find.text('复制网页链接'));
    await tester.pumpAndSettle();
    expect(copied, 'https://watch.example.com:8443/room/123456789');
    expect(find.text('已复制网页链接'), findsOneWidget);
  });

  test('单屏只显示主屏，失效的屏幕布局不提供分享范围', () {
    expect(ShareScreen.parse('32 0 0 1920 1080 1 DISPLAY2\n').single.label,
        '屏幕 2');
    expect(ShareScreen.parse('44 0 0 1920 1080 0 DISPLAY2\n'), isEmpty);
    expect(ShareScreen.parse(''), isEmpty);
  });

  test('观看菜单只使用授权屏幕序号，支持多屏和总览', () {
    const layout =
        '1 0 0 2560 1440 1 DISPLAY4\n2 -1080 0 1080 1920 0 DISPLAY2\n3 2560 0 1920 1080 0 DISPLAY8\n';
    final screens = ShareScreen.parse(layout, remote: true);
    expect(screens.map((s) => s.handle), [1, 2, 3, 0]);
    expect(screens.map((s) => s.label), ['屏幕 4', '屏幕 2', '屏幕 8', '全部屏幕']);
    expect(screens[1].description, '左侧 · 1080 × 1920');
    expect(
        ShareScreen.parse(layout.replaceFirst('2 -1080', '1 -1080'),
            remote: true),
        isEmpty);
    expect(ShareScreen.parse('1 0 0 1920 1080 1 DISPLAY1\n', remote: true),
        isEmpty);
  });

  testWidgets('服务器设置拒绝无效端口和公钥', (tester) async {
    await tester.pumpWidget(PictrelMesh(directory));
    final settings = find.byTooltip('服务器设置');
    if (settings.evaluate().isNotEmpty) {
      await tester.tap(settings);
      await tester.pumpAndSettle();
    }
    await tester.enterText(
        find.byWidgetPredicate((widget) =>
            widget is TextField && widget.decoration?.labelText == '服务器名称'),
        '测试服务器');
    final host = find.byWidgetPredicate((widget) =>
        widget is TextField && widget.decoration?.labelText == '服务器地址');
    await tester.enterText(host, 'localhost:65535');
    await tester.tap(find.text('保存设置'));
    await tester.pumpAndSettle();
    expect(find.textContaining('65534'), findsOneWidget);
    await tester.enterText(host, 'localhost:21116');
    await tester.enterText(
        find.byWidgetPredicate((widget) =>
            widget is TextField && widget.decoration?.labelText == '服务器公钥'),
        'bad');
    await tester.tap(find.text('保存设置'));
    await tester.pumpAndSettle();
    expect(find.textContaining('完整公钥'), findsOneWidget);
    expect(find.text('允许观看'), findsNothing);
  });

  testWidgets('深浅主题即时切换，保留输入并在重启后恢复，跟随系统响应亮度变化', (tester) async {
    final platform = tester.binding.platformDispatcher;
    addTearDown(platform.clearPlatformBrightnessTestValue);
    platform.platformBrightnessTestValue = Brightness.light;
    Brightness brightness() =>
        Theme.of(tester.element(find.byType(Scaffold).first)).brightness;
    Future<void> select(String label) async {
      await tester.tap(find.byTooltip('切换主题'));
      await tester.pumpAndSettle();
      await tester.tap(find.text(label));
      await tester.pumpAndSettle();
    }

    await tester.pumpWidget(PictrelMesh(directory));
    expect(brightness(), Brightness.light);
    await tester.enterText(
        find.byWidgetPredicate((widget) =>
            widget is TextField && widget.decoration?.labelText == '服务器地址'),
        'host.example.com');
    await tester.enterText(
        find.byWidgetPredicate((widget) =>
            widget is TextField && widget.decoration?.labelText == '服务器名称'),
        '测试服务器');
    await select('深色模式');
    expect(brightness(), Brightness.dark);
    final theme = Theme.of(tester.element(find.byType(Scaffold).first));
    expect(theme.scaffoldBackgroundColor, Colors.black);
    expect(theme.colorScheme.surface, const Color(0xff0b0d0d));
    expect(find.text('host.example.com'), findsOneWidget);
    expect(titleModes.last, 'dark');
    expect(File.fromUri(directory.uri.resolve('server.json')).existsSync(),
        isFalse);
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(PictrelMesh(directory));
    await tester.pumpAndSettle();
    expect(brightness(), Brightness.dark);
    await select('浅色模式');
    platform.platformBrightnessTestValue = Brightness.dark;
    await tester.pumpAndSettle();
    expect(brightness(), Brightness.light);
    await select('跟随系统');
    expect(brightness(), Brightness.dark);
    platform.platformBrightnessTestValue = Brightness.light;
    await tester.pumpAndSettle();
    expect(brightness(), Brightness.light);
    expect(titleModes, ['system', 'dark', 'dark', 'light', 'system']);
  });
}
