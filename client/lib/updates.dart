import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'appearance.dart';

const appVersion = '0.10.8';
const releasesUrl = 'https://github.com/nulijiazaizhong/pictrelmesh/releases';

String? newerWindowsVersion(String? location, String current) {
  const prefix = '$releasesUrl/tag/v';
  if (location == null || !location.startsWith(prefix)) {
    throw const FormatException();
  }
  final version = location.substring(prefix.length);
  if (!RegExp(r'^\d{1,9}\.\d{1,9}\.\d{1,9}$').hasMatch(version)) {
    throw const FormatException();
  }
  final latest = version.split('.').map(int.parse).toList();
  final installed = current.split('.').map(int.parse).toList();
  for (var i = 0; i < 3; i++) {
    if (latest[i] != installed[i]) {
      return latest[i] > installed[i] ? version : null;
    }
  }
  return null;
}

bool isInstalledWindows(Uri executable, bool Function(String) fileExists) {
  return [
    File.fromUri(executable.resolve('../.msi-installed')).path,
    File.fromUri(executable.resolve('Uninstall.exe')).path,
    File.fromUri(executable.resolve('../unins000.exe')).path,
  ].any(fileExists);
}

String? httpsProxy(String settings) {
  for (final entry in settings.split(RegExp(r'[;\s]+'))) {
    final parts = entry.split('=');
    if (parts.length > 1 && parts.first.toLowerCase() != 'https') continue;
    final address = parts.last.replaceFirst(RegExp(r'^http://'), '');
    if (RegExp(r'^[a-zA-Z0-9._-]+:\d{1,5}$').hasMatch(address) &&
        int.parse(address.split(':').last) <= 65535) {
      return 'PROXY $address';
    }
  }
  return null;
}

Future<String?> checkForUpdate() async {
  final client = HttpClient()..userAgent = 'PictrelMesh/$appVersion';
  try {
    if (Platform.isWindows &&
        !Platform.environment.containsKey('HTTPS_PROXY')) {
      final settings = await window.invokeMethod<String>('updateProxy');
      final proxy = httpsProxy(settings ?? '');
      if (proxy != null) client.findProxy = (_) => proxy;
    }
    final request = await client
        .headUrl(Uri.parse('$releasesUrl/latest'))
        .timeout(const Duration(seconds: 8));
    request.followRedirects = false;
    final response = await request.close().timeout(const Duration(seconds: 8));
    if (!response.isRedirect) throw const HttpException('GitHub Releases');
    return newerWindowsVersion(
        response.headers.value(HttpHeaders.locationHeader), appVersion);
  } finally {
    client.close(force: true);
  }
}

class UpdateCheck extends StatefulWidget {
  const UpdateCheck({super.key, this.check = checkForUpdate});
  final Future<String?> Function() check;

  @override
  State<UpdateCheck> createState() => _UpdateCheckState();
}

class _UpdateCheckState extends State<UpdateCheck> {
  bool checking = false;
  String? version, error;
  bool checked = false;

  Future<void> check() async {
    if (checking) return;
    setState(() {
      checking = true;
      error = null;
    });
    try {
      version = await widget.check();
      checked = true;
    } on TimeoutException {
      error = '连接 GitHub 超时，请重试。';
    } on IOException {
      error = '无法访问 GitHub，请检查网络后重试。';
    } on FormatException {
      error = '未找到 Windows 正式版，请稍后重试。';
    } finally {
      if (mounted) setState(() => checking = false);
    }
  }

  Future<void> open(String url) async {
    final opened = await window
        .invokeMethod<bool>('openRelease', url)
        .onError<PlatformException>((_, __) => false);
    if (mounted && opened != true) {
      setState(() => error = '请复制下方地址，在浏览器中打开。');
    }
  }

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    if (version != null) {
      final executable = File(Platform.resolvedExecutable).uri;
      final installed = isInstalledWindows(executable, File.existsSync);
      final url = '$releasesUrl/tag/v$version';
      return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Semantics(
            liveRegion: true,
            child: Text('发现新版本 $version',
                style: TextStyle(
                    color: colors.primary, fontWeight: FontWeight.w600))),
        const SizedBox(height: 4),
        Text(installed
            ? '下载 Inno Setup 安装包，退出客户端后运行安装程序。'
            : '下载便携版 ZIP，退出客户端后解压到新目录。'),
        TextButton.icon(
            onPressed: () => open(url),
            icon: const Icon(Icons.open_in_new, size: 17),
            label: const Text('前往 GitHub 下载')),
        if (error != null) ...[Text(error!), SelectableText(url)],
      ]);
    }
    return Wrap(
        spacing: 12,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          OutlinedButton.icon(
              onPressed: checking ? null : check,
              icon: const Icon(Icons.refresh, size: 18),
              label: Text(checking
                  ? '正在检查…'
                  : error != null
                      ? '重试'
                      : '检查更新')),
          if (!checking && (checked || error != null))
            Semantics(
                liveRegion: true,
                child: Text(error ?? '已是最新版本',
                    style: TextStyle(
                        color: error == null
                            ? colors.onSurfaceVariant
                            : colors.error))),
        ]);
  }
}
