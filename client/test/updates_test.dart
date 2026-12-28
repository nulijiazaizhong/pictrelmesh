import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:pictrelmesh/appearance.dart';
import 'package:pictrelmesh/updates.dart';

void main() {
  test('Windows 正式版按主、次和修订版本数字比较', () {
    String? newer(String version) =>
        newerWindowsVersion('$releasesUrl/tag/v$version', '0.10.9');
    expect(newer('0.10.10'), '0.10.10');
    expect(newer('0.11.0'), '0.11.0');
    expect(newer('1.0.0'), '1.0.0');
    expect(newer('0.10.9'), isNull);
    expect(newer('0.9.99'), isNull);
  });

  test('拒绝服务端、预发布版和非官方地址', () {
    for (final url in [
      null,
      '$releasesUrl/tag/server-v9.0.0',
      '$releasesUrl/tag/v1.0.0-beta',
      '$releasesUrl/tag/v1.0.0/other',
      'https://example.com/releases/tag/v1.0.0'
    ]) {
      expect(() => newerWindowsVersion(url, appVersion), throwsFormatException);
    }
  });

  test('识别 Inno Setup 安装程序的卸载文件', () {
    final dir = Directory.systemTemp.createTempSync('pictrelmesh-');
    addTearDown(() => dir.deleteSync(recursive: true));
    final executable = dir.uri.resolve('PictrelMesh/pictrelmesh.exe');
    File.fromUri(dir.uri.resolve('unins000.exe')).createSync();
    expect(isInstalledWindows(executable), isFalse);
    File.fromUri(executable.resolve('unins000.exe'))
        .createSync(recursive: true);
    expect(isInstalledWindows(executable), isFalse);
    File.fromUri(executable.resolve('unins000.dat')).createSync();
    expect(isInstalledWindows(executable), isTrue);
  });

  test('更新只接受指定版本的正式安装包并验证内容', () async {
    const name = 'PictrelMesh-1.0.0-Windows-x64-Setup.exe';
    final asset = {
      'name': name,
      'id': 123,
      'size': 3,
      'digest':
          'sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
    };
    final release = {
      'tag_name': 'v1.0.0',
      'draft': false,
      'prerelease': false,
      'assets': [asset]
    };
    final info = installerInfo(release, '1.0.0');
    expect(() => installerInfo(release, '2.0.0'), throwsFormatException);
    expect(() => installerInfo({...release, 'prerelease': true}, '1.0.0'),
        throwsFormatException);
    asset['id'] = -1;
    expect(() => installerInfo(release, '1.0.0'), throwsFormatException);
    asset['id'] = 123;
    asset['digest'] = 'invalid';
    expect(() => installerInfo(release, '1.0.0'), throwsFormatException);
    final dir = Directory.systemTemp.createTempSync('pictrelmesh-');
    addTearDown(() => dir.deleteSync(recursive: true));
    final file = File.fromUri(dir.uri.resolve(name));
    for (final data in ['ab', 'abd', 'abcd']) {
      await expectLater(saveInstaller(Stream.value(data.codeUnits), file, info),
          throwsFormatException);
      expect(file.existsSync(), isFalse);
    }
    await saveInstaller(Stream.value('abc'.codeUnits), file, info);
    expect(file.readAsStringSync(), 'abc');
  });

  test('按 Windows HTTPS 代理设置访问发布页', () {
    expect(httpsProxy('127.0.0.1:7890'), 'PROXY 127.0.0.1:7890');
    expect(httpsProxy('http=one:80;https=two:8080'), 'PROXY two:8080');
    expect(httpsProxy('http=one:80;socks=local:1080'), isNull);
    expect(httpsProxy(''), isNull);
  });

  Widget host(Future<String?> Function() check) =>
      MaterialApp(home: Scaffold(body: UpdateCheck(check: check)));

  testWidgets('仅手动检查，等待中禁止重复请求，完成后显示最新状态', (tester) async {
    final request = Completer<String?>();
    var calls = 0;
    await tester.pumpWidget(host(() {
      calls++;
      return request.future;
    }));
    expect(calls, 0);
    await tester.tap(find.text('检查更新'));
    await tester.pump();
    await tester.tap(find.text('正在检查…'));
    expect(calls, 1);
    request.complete(null);
    await tester.pumpAndSettle();
    expect(find.text('已是最新版本'), findsOneWidget);
  });

  testWidgets('联网失败后重试，新版按钮只打开新版 Release', (tester) async {
    var attempts = 0;
    await tester.pumpWidget(host(() async {
      if (attempts++ == 0) throw const SocketException('offline');
      return '1.0.0';
    }));
    await tester.tap(find.text('检查更新'));
    await tester.pumpAndSettle();
    expect(find.textContaining('检查网络'), findsOneWidget);
    await tester.tap(find.text('重试'));
    await tester.pumpAndSettle();
    expect(find.text('发现新版本 1.0.0'), findsOneWidget);
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    String? opened;
    messenger.setMockMethodCallHandler(window, (call) async {
      if (call.method == 'openRelease') opened = call.arguments as String;
      return false;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(window, null));
    await tester.tap(find.text('前往 GitHub 下载'));
    await tester.pumpAndSettle();
    expect(opened, '$releasesUrl/tag/v1.0.0');
    expect(find.text(opened!), findsOneWidget);
  });

  testWidgets('关闭对话框后收到超时也能安全结束', (tester) async {
    final request = Completer<String?>();
    await tester.pumpWidget(host(() => request.future));
    await tester.tap(find.text('检查更新'));
    await tester.pumpWidget(const SizedBox());
    request.completeError(TimeoutException('offline'));
    await tester.pump();
    expect(tester.takeException(), isNull);
  });
}
