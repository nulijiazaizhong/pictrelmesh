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
    expect(theme.colorScheme.surface, Colors.black);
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
