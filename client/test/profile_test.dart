import 'dart:convert';
import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:pictrelmesh/appearance.dart';
import 'package:pictrelmesh/main.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late Directory directory;
  late File config;
  final eastKey = base64Encode(List<int>.filled(32, 1));
  final southKey = base64Encode(List<int>.filled(32, 2));
  setUp(() {
    directory = Directory.systemTemp.createTempSync('pictrelmesh-profiles-');
    config = File.fromUri(directory.uri.resolve('server.json'));
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(window, (_) async => null);
  });
  tearDown(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(window, null);
    directory.deleteSync(recursive: true);
  });
  Future<void> tap(WidgetTester tester, Finder target) async {
    await tester.ensureVisible(target);
    await tester.tap(target);
    await tester.pumpAndSettle();
  }

  Future<void> enter(WidgetTester tester, String label, String value) async =>
      tester.enterText(
          find.byWidgetPredicate((widget) =>
              widget is TextField && widget.decoration?.labelText == label),
          value);
  Future<void> add(
      WidgetTester tester, String name, String host, String key) async {
    await enter(tester, '服务器名称', name);
    await enter(tester, '服务器地址', host);
    await enter(tester, '服务器公钥', key);
    await tap(tester, find.text('保存设置'));
  }

  Future<void> restart(WidgetTester tester) async {
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(PictrelMesh(directory));
    await tester.pumpAndSettle();
  }

  testWidgets('节点独立保存网页地址，生成统一房间路径', (tester) async {
    await restart(tester);
    await enter(tester, '网页地址（选填）', 'https://watch.example.com:8443/');
    await add(tester, '华东', '192.0.2.5:21116', eastKey);
    await restart(tester);
    await tap(tester, find.byTooltip('服务器设置'));
    await tap(tester, find.byTooltip('编辑 华东'));
    expect(find.text('https://watch.example.com:8443'), findsOneWidget);
    final profile = ServerProfile.fromJson(
        jsonDecode(config.readAsStringSync())['profiles'][0]);
    expect(profile.roomUrl('123456789'),
        'https://watch.example.com:8443/room/123456789');
    await enter(tester, '网页地址（选填）', 'https://watch.example.com/room/123456789');
    await tap(tester, find.text('保存设置'));
    expect(find.textContaining('请填写网页的 HTTPS 地址'), findsOneWidget);
  });

  test('网页链接区分公网与本地端口，拒绝非站点地址', () {
    String url(String host) =>
        ServerProfile(name: '上海', host: host, key: eastKey)
            .roomUrl('123456789');
    expect(url('east.example.com:21116'),
        'https://east.example.com/room/123456789');
    expect(url('127.0.0.1:32500'), 'http://127.0.0.1:32500/room/123456789');
    expect(url('localhost'), 'http://localhost:21116/room/123456789');
    expect(ServerProfile.parseOrigin('watch.example.com'),
        'https://watch.example.com');
    for (final bad in [
      'http://example.com',
      'https://user@example.com',
      'https://watch.example.com?key=123',
      'https://example.com:65536',
      'file:///test'
    ]) {
      expect(ServerProfile.parseOrigin(bad), isNull);
    }
  });

  testWidgets('添加和切换独立服务器，重启后仍使用上次选择', (tester) async {
    await restart(tester);
    await add(tester, '华东中转', 'east.example.com:21116', eastKey);
    await tap(tester, find.textContaining('华东中转'));
    await tap(tester, find.text('添加服务器'));
    await add(tester, '华南中转', 'south.example.com:32000', southKey);
    await restart(tester);
    expect(find.text('华南中转 · south.example.com:32000'), findsOneWidget);
    await tap(tester, find.byTooltip('切换服务器'));
    expect(find.text('中转服务器'), findsNothing);
    expect(find.text('华南中转'), findsOneWidget);
    expect(find.text('east.example.com:21116'), findsOneWidget);
    await tap(tester, find.text('华东中转'));
    expect(find.text('开始分享'), findsOneWidget);
    expect(find.text('华东中转 · east.example.com:21116'), findsOneWidget);
    await restart(tester);
    expect(find.text('华东中转 · east.example.com:21116'), findsOneWidget);
    final saved = jsonDecode(config.readAsStringSync());
    expect(saved['selected'], 0);
    expect(saved['profiles'][0]['key'], eastKey);
    expect(saved['profiles'][1]['key'], southKey);
  });
  testWidgets('迁移旧配置，重命名及删除其他项时保留当前服务器', (tester) async {
    config.writeAsStringSync(
        jsonEncode({'host': 'east.example.com', 'key': eastKey}));
    await restart(tester);
    expect(find.text('默认服务器 · east.example.com'), findsOneWidget);
    await tap(tester, find.byTooltip('服务器设置'));
    await tap(tester, find.byTooltip('编辑 默认服务器'));
    expect(find.text(eastKey), findsOneWidget);
    await enter(tester, '服务器名称', '上海');
    await tap(tester, find.text('保存设置'));
    await tap(tester, find.text('添加服务器'));
    await add(tester, '广州', 'south.example.com', southKey);
    await tap(tester, find.byTooltip('服务器设置'));
    await tap(tester, find.text('添加服务器'));
    await add(tester, '北京', 'north.example.com', eastKey);
    await tap(tester, find.byTooltip('服务器设置'));
    await tap(tester, find.text('广州'));
    await tap(tester, find.byTooltip('服务器设置'));
    await tap(tester, find.byTooltip('删除 上海'));
    await tap(tester, find.text('取消'));
    expect(find.text('上海'), findsOneWidget);
    await tap(tester, find.byTooltip('删除 上海'));
    await tap(tester, find.text('删除'));
    expect(find.text('上海'), findsNothing);
    await restart(tester);
    expect(find.text('广州 · south.example.com'), findsOneWidget);
    await tap(tester, find.byTooltip('服务器设置'));
    await tap(tester, find.byTooltip('删除 广州'));
    await tap(tester, find.text('删除'));
    await restart(tester);
    expect(find.text('北京 · north.example.com'), findsOneWidget);
    await tap(tester, find.byTooltip('服务器设置'));
    await tap(tester, find.byTooltip('删除 北京'));
    await tap(tester, find.text('删除'));
    await restart(tester);
    expect(find.text('添加服务器'), findsOneWidget);
    expect(jsonDecode(config.readAsStringSync())['profiles'], isEmpty);
  });
  testWidgets('观看首页取消选择保留 ID，切换服务器清空旧 ID 并保持观看模式', (tester) async {
    await restart(tester);
    await add(tester, '上海', 'east.example.com', eastKey);
    await tap(tester, find.byTooltip('切换服务器'));
    await tap(tester, find.text('添加服务器'));
    await add(tester, '广州', 'south.example.com', southKey);
    await tap(tester, find.text('观看'));
    await tester.enterText(find.byType(TextField), '482-913 5076');
    await tap(tester, find.byTooltip('切换服务器'));
    await tester.tapAt(const Offset(4, 4));
    await tester.pumpAndSettle();
    expect(find.text('482 913 507'), findsOneWidget);
    await tap(tester, find.text('广州 · south.example.com'));
    await tap(tester, find.text('上海'));
    expect(find.text('请求观看'), findsOneWidget);
    expect(find.text('上海 · east.example.com'), findsOneWidget);
    expect(find.text('482 913 507'), findsNothing);
    expect(jsonDecode(config.readAsStringSync())['selected'], 0);
  });

  testWidgets('保存失败时仍保留旧配置，重试只添加一次', (tester) async {
    await restart(tester);
    await add(tester, '上海', 'east.example.com', eastKey);
    final before = config.readAsStringSync();
    await tap(tester, find.byTooltip('服务器设置'));
    await tap(tester, find.text('添加服务器'));
    final block = Directory('${config.path}.$pid.tmp')..createSync();
    await add(tester, '广州', 'south.example.com', southKey);
    expect(find.textContaining('无法写入设置'), findsOneWidget);
    expect(config.readAsStringSync(), before);
    block.deleteSync();
    await tap(tester, find.text('保存设置'));
    expect(jsonDecode(config.readAsStringSync())['profiles'], hasLength(2));
  });
}
