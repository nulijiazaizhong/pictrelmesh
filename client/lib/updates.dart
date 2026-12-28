import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'appearance.dart';

const appVersion = '0.10.10';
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

bool isInstalledWindows(Uri executable) {
  return executable.pathSegments.length >= 2 &&
      executable.pathSegments.reversed.elementAt(1).toLowerCase() ==
          'pictrelmesh' &&
      File.fromUri(executable.resolve('unins000.exe')).existsSync() &&
      File.fromUri(executable.resolve('unins000.dat')).existsSync();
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

const _releaseApi =
    'https://api.github.com/repos/nulijiazaizhong/pictrelmesh/releases';

typedef InstallerInfo = ({int id, String name, int size, String digest});

InstallerInfo installerInfo(Object? release, String version) {
  final name = 'PictrelMesh-$version-Windows-x64-Setup.exe';
  if (release
      case {
        'tag_name': String tag,
        'draft': false,
        'prerelease': false,
        'assets': List assets
      }) {
    if (tag == 'v$version' &&
        newerWindowsVersion('$releasesUrl/tag/$tag', appVersion) != null) {
      for (final asset in assets) {
        if (asset
            case {
              'id': int id,
              'name': String filename,
              'size': int size,
              'digest': String digest
            }) {
          if (id > 0 &&
              filename == name &&
              size > 0 &&
              size <= 256 * 1024 * 1024 &&
              RegExp(r'^sha256:[a-f0-9]{64}$').hasMatch(digest)) {
            return (id: id, name: name, size: size, digest: digest);
          }
        }
      }
    }
  }
  throw const FormatException();
}

Future<void> saveInstaller(
    Stream<List<int>> bytes, File file, InstallerInfo info) async {
  final partial = File('${file.path}.part');
  var size = 0;
  try {
    await bytes.map((chunk) {
      size += chunk.length;
      if (size > info.size) throw const FormatException();
      return chunk;
    }).pipe(partial.openWrite());
    if (size != info.size ||
        'sha256:${await sha256.bind(partial.openRead()).single}' !=
            info.digest) {
      throw const FormatException();
    }
    await partial.rename(file.path);
  } finally {
    if (await partial.exists()) await partial.delete();
  }
}

Future<HttpClientResponse> _get(HttpClient client, String path,
    {bool binary = false}) async {
  final request = await client
      .getUrl(Uri.parse('$_releaseApi/$path'))
      .timeout(const Duration(seconds: 12));
  request.headers.set(HttpHeaders.acceptHeader,
      binary ? 'application/octet-stream' : 'application/vnd.github+json');
  final response =
      await request.close().timeout(Duration(seconds: binary ? 60 : 15));
  if (response.statusCode != 200) {
    throw const HttpException('GitHub Releases');
  }
  return response;
}

Future<Object?> _release(HttpClient client, String path) async {
  final response = await _get(client, path);
  final data = await utf8.decoder
      .bind(response)
      .join()
      .timeout(const Duration(seconds: 15));
  return jsonDecode(data);
}

Future<File> downloadInstaller(String version) =>
    withUpdateClient((client) async {
      final info =
          installerInfo(await _release(client, 'tags/v$version'), version);
      final response = await _get(client, 'assets/${info.id}', binary: true);
      final dir = await Directory.systemTemp.createTemp('PictrelMesh-');
      final file = File.fromUri(dir.uri.resolve(info.name));
      try {
        await saveInstaller(
            response.timeout(const Duration(seconds: 20)), file, info);
        return file;
      } catch (_) {
        await dir.delete(recursive: true);
        rethrow;
      }
    });

Future<T> withUpdateClient<T>(Future<T> Function(HttpClient) action) async {
  final client = HttpClient()..userAgent = 'PictrelMesh/$appVersion';
  try {
    if (Platform.isWindows &&
        !Platform.environment.containsKey('HTTPS_PROXY')) {
      final settings = await window.invokeMethod<String>('updateProxy');
      final proxy = httpsProxy(settings ?? '');
      if (proxy != null) client.findProxy = (_) => proxy;
    }
    return await action(client);
  } finally {
    client.close(force: true);
  }
}

Future<String?> checkForUpdate() => withUpdateClient((client) async {
      final release = await _release(client, 'latest');
      if (release
          case {'html_url': String url, 'draft': false, 'prerelease': false}) {
        return newerWindowsVersion(url, appVersion);
      }
      throw const FormatException();
    });

class UpdateCheck extends StatefulWidget {
  const UpdateCheck(
      {super.key,
      this.check = checkForUpdate,
      this.initialVersion,
      this.activeSession = false});
  final String? initialVersion;
  final bool activeSession;
  final Future<String?> Function() check;

  @override
  State<UpdateCheck> createState() => _UpdateCheckState();
}

class _UpdateCheckState extends State<UpdateCheck> {
  bool checking = false;
  late String? version = widget.initialVersion;
  String? error;

  Future<void> install() async {
    if (checking) return;
    setState(() {
      checking = true;
      error = null;
    });
    try {
      final file = await downloadInstaller(version!);
      if (!mounted) {
        await file.parent.delete(recursive: true);
        return;
      }
      final directory = File(Platform.resolvedExecutable).parent.path;
      await Process.start(file.path, ['/NORESTART', '/DIR=$directory'],
          workingDirectory: file.parent.path, mode: ProcessStartMode.detached);
      await window.invokeMethod<void>('closeForUpdate');
    } on FormatException {
      error = '安装包校验失败，已停止更新。请重试或前往 GitHub 下载。';
    } on Exception {
      error = '更新失败，请重试或前往 GitHub 下载。';
    } finally {
      if (mounted) setState(() => checking = false);
    }
  }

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
    } on PlatformException {
      error = '无法读取系统代理设置，请重试。';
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
      final installed = isInstalledWindows(executable);
      final url = '$releasesUrl/tag/v$version';
      return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Semantics(
            liveRegion: true,
            child: Text('发现新版本 $version',
                style: TextStyle(
                    color: colors.primary, fontWeight: FontWeight.w600))),
        const SizedBox(height: 4),
        Text(installed
            ? widget.activeSession
                ? '请先结束当前会话，再打开此窗口更新。'
                : '校验通过后将退出客户端并打开安装向导。'
            : '下载便携版 ZIP，退出客户端后解压到新目录。'),
        if (installed && !widget.activeSession)
          FilledButton(
              onPressed: checking ? null : install,
              child: Text(checking ? '正在下载并校验…' : '下载并退出安装')),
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
