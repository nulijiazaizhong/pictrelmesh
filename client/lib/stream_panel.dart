import 'package:flutter/material.dart';

const _routes = ['自动', '直连', '中转'];
const _quality = ['流畅', '均衡', '高清', '1440p', '4K'];
const _resolutions = [
  '960 × 540',
  '1280 × 720',
  '1920 × 1080',
  '2560 × 1440',
  '3840 × 2160'
];
const _rates = [15, 24, 30, 60, 90, 120, 144];

class StreamStats {
  const StreamStats(
      this.available,
      this.active,
      this.quality,
      this.latency,
      this.fps,
      this.bitrate,
      this.resolution,
      this.decode,
      this.aspect,
      this.hostFps,
      this.requestedFps,
      this.game,
      this.decoder);
  final bool game;
  final String decoder;
  bool get hardware => decoder != 'CPU';
  final int? requestedFps;
  final double? aspect;
  final int? hostFps;

  final int available, active, quality;
  final List<int> latency;
  final String fps, bitrate, resolution, decode;

  static StreamStats? parse(String record) {
    final fields = record.split(' ');
    final decoder = const {
      'igpu': '核显',
      'dgpu': '独显',
      'dxva': 'DXVA',
      'cpu': 'CPU'
    }[fields.last];
    if (decoder != null) fields.removeLast();
    final game = fields.length == 13 && fields.removeLast() == 'game';
    final requested =
        fields.length == 12 ? int.tryParse(fields.removeLast()) : null;
    if (fields.length != 10 && fields.length != 11) return null;
    final limit =
        fields.length == 11 ? int.tryParse(fields.removeLast()) : null;
    final nums = fields.map(num.tryParse).whereType<num>().toList();
    if (nums.length != 10 ||
        ![0, 1].contains(nums[1]) ||
        nums[2] < 0 ||
        nums[2] >= _quality.length) return null;
    final ready = nums[7] > 0 && nums[8] > 0;
    return StreamStats(
        nums[0].toInt(),
        nums[1].toInt(),
        nums[2].toInt(),
        [nums[3].toInt(), nums[4].toInt()],
        nums[5] == 0 && !ready ? '—' : fields[5],
        nums[6] == 0 && !ready ? '—' : fields[6],
        ready ? '${fields[7]} × ${fields[8]}' : '切换中',
        ready ? fields[9] : '—',
        ready ? nums[7] / nums[8] : null,
        _rates.contains(limit) ? limit : null,
        _rates.contains(requested) ? requested : null,
        game,
        decoder ?? 'CPU');
  }

  bool has(int path) => (available & (1 << path)) != 0;
  String delay(int path) => latency[path] < 0 ? '测量中' : '${latency[path]} ms';
}

class StreamPanel extends StatefulWidget {
  const StreamPanel(
      {super.key,
      required this.stats,
      required this.preferredRoute,
      required this.quality,
      required this.targetFps,
      required this.onChange});

  final StreamStats stats;
  final int preferredRoute, quality, targetFps;
  final void Function(int route, int quality, int fps) onChange;

  @override
  State<StreamPanel> createState() => _StreamPanelState();
}

class _StreamPanelState extends State<StreamPanel> {
  bool? compactOverride;
  Offset position = Offset.zero;
  final panel = GlobalKey();
  ColorScheme get colors => Theme.of(context).colorScheme;
  Color get _mint => colors.primary;
  Color get _subtle => colors.onSurfaceVariant;

  Widget metric(String name, String value) => Padding(
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 2),
        child:
            Row(mainAxisAlignment: MainAxisAlignment.spaceBetween, children: [
          Text(name, style: TextStyle(color: _subtle)),
          const SizedBox(width: 6),
          Flexible(child: FittedBox(fit: BoxFit.scaleDown, child: Text(value))),
        ]),
      );

  Widget frameRateMenu() => PopupMenuButton<int>(
        tooltip: '调整帧率',
        initialValue: widget.targetFps,
        onSelected: (fps) =>
            widget.onChange(widget.preferredRoute, widget.quality, fps),
        itemBuilder: (context) => [
          for (final fps in _rates)
            PopupMenuItem<int>(
                value: fps,
                height: 38,
                child: Row(children: [
                  SizedBox(
                      width: 26,
                      child: fps == widget.targetFps
                          ? Icon(Icons.check, color: colors.primary, size: 16)
                          : null),
                  Text('$fps FPS')
                ]))
        ],
        child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 7),
            child: Row(children: [
              Text('目标帧率', style: TextStyle(color: _subtle)),
              const Spacer(),
              Text('${widget.targetFps} FPS',
                  style: TextStyle(color: _mint, fontWeight: FontWeight.w600)),
              Icon(Icons.keyboard_arrow_down, color: _mint, size: 16)
            ])),
      );

  Widget selector(bool route) {
    final stats = widget.stats;
    final titles = route ? _routes : _quality;
    final selected = route ? widget.preferredRoute : widget.quality;
    final label = route ? '切换线路' : '调整画质';
    final disabled = route && selected != 0 && !stats.has(selected - 1);
    return Expanded(
        child: PopupMenuButton<int>(
      tooltip: label,
      position: PopupMenuPosition.under,
      constraints: const BoxConstraints.tightFor(width: 248),
      onSelected: (n) => widget.onChange(route ? n : widget.preferredRoute,
          route ? widget.quality : n, widget.targetFps),
      itemBuilder: (context) => List.generate(titles.length, (n) {
        final enabled = !route || n == 0 || stats.has(n - 1);
        final value = route
            ? (n == 0
                ? '优先直连'
                : enabled
                    ? stats.delay(n - 1)
                    : '不可用')
            : _resolutions[n];
        return PopupMenuItem<int>(
            value: n,
            enabled: enabled,
            child: Row(children: [
              SizedBox(
                  width: 26,
                  child: selected == n && !disabled
                      ? Icon(Icons.check, size: 17, color: colors.primary)
                      : null),
              Text(titles[n]),
              const SizedBox(width: 18),
              Expanded(
                  child: Text(value,
                      textAlign: TextAlign.end,
                      style: const TextStyle(fontSize: 12))),
            ]));
      }),
      child: SizedBox(
          height: 36,
          child: Row(mainAxisAlignment: MainAxisAlignment.center, children: [
            Text(disabled ? _routes[stats.active + 1] : titles[selected],
                style: TextStyle(color: _mint, fontWeight: FontWeight.w600)),
            Icon(Icons.keyboard_arrow_down, color: _mint, size: 16),
          ])),
    ));
  }

  @override
  Widget build(BuildContext context) {
    final data = widget.stats;
    final ms = data.latency[data.active];
    final color = ms < 0
        ? _subtle
        : ms < 80
            ? _mint
            : ms < 180
                ? (colors.brightness == Brightness.dark
                    ? const Color(0xffffd38f)
                    : const Color(0xff855200))
                : colors.error;
    return Padding(
        padding: const EdgeInsets.all(10),
        child: LayoutBuilder(builder: (context, box) {
          final compact =
              compactOverride ?? (box.maxWidth < 640 || box.maxHeight < 380);
          Offset clamp(Offset point, Size size) => Offset(
              point.dx.clamp(
                  0.0, (box.maxWidth - size.width).clamp(0.0, box.maxWidth)),
              point.dy.clamp(0.0,
                  (box.maxHeight - size.height).clamp(0.0, box.maxHeight)));
          return Stack(children: [
            CustomSingleChildLayout(
                delegate: _PanelLayout(position),
                child: RepaintBoundary(
                    key: panel,
                    child: Material(
                        color: colors.surface.withOpacity(0.96),
                        shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(12),
                            side: BorderSide(color: colors.outlineVariant)),
                        clipBehavior: Clip.antiAlias,
                        child: DefaultTextStyle(
                            style: TextStyle(
                                fontFamily: 'Microsoft YaHei UI',
                                fontSize: 13,
                                height: 1.35,
                                color: colors.onSurface,
                                fontFeatures: const [
                                  FontFeature.tabularFigures()
                                ]),
                            child: SizedBox(
                                width: compact ? 152 : 184,
                                child: SingleChildScrollView(
                                    child: Column(
                                        mainAxisSize: MainAxisSize.min,
                                        children: [
                                      Row(children: [
                                        Expanded(
                                            child: MouseRegion(
                                                cursor: SystemMouseCursors.move,
                                                child: GestureDetector(
                                                  behavior:
                                                      HitTestBehavior.opaque,
                                                  onPanUpdate: (e) {
                                                    final size = panel
                                                        .currentContext!.size!;
                                                    setState(() => position =
                                                        clamp(
                                                            clamp(position,
                                                                    size) +
                                                                e.delta,
                                                            size));
                                                  },
                                                  child: Tooltip(
                                                      message:
                                                          '拖动悬浮窗 · 观看端与分享端往返延迟',
                                                      child: SizedBox(
                                                          height: 36,
                                                          child: Row(children: [
                                                            const SizedBox(
                                                                width: 5),
                                                            Icon(
                                                                Icons
                                                                    .drag_indicator,
                                                                color: _subtle,
                                                                size: 15),
                                                            Text(
                                                                _routes[
                                                                    data.active +
                                                                        1],
                                                                style: const TextStyle(
                                                                    fontWeight:
                                                                        FontWeight
                                                                            .w600)),
                                                            const SizedBox(
                                                                width: 7),
                                                            Flexible(
                                                                child: Text(
                                                                    data.delay(data
                                                                        .active),
                                                                    style: TextStyle(
                                                                        color:
                                                                            color,
                                                                        fontWeight:
                                                                            FontWeight.w700))),
                                                          ]))),
                                                ))),
                                        IconButton(
                                            tooltip: compact ? '展开指标' : '收起指标',
                                            onPressed: () => setState(() =>
                                                compactOverride = !compact),
                                            visualDensity:
                                                VisualDensity.compact,
                                            iconSize: 18,
                                            color: _subtle,
                                            icon: Icon(compact
                                                ? Icons.expand_more
                                                : Icons.expand_less))
                                      ]),
                                      if (!compact) ...[
                                        const Divider(height: 1),
                                        const SizedBox(height: 7),
                                        metric('分辨率', data.resolution),
                                        metric('码率', '${data.bitrate} Mbps'),
                                        metric('解码',
                                            '${data.decoder} · ${data.decode} ms'),
                                        metric('帧率', '${data.fps} FPS'),
                                        if (data.game)
                                          metric('游戏锁定',
                                              '1080p · ${data.requestedFps} FPS')
                                        else ...[
                                          if (data.hostFps != null &&
                                              data.hostFps! < widget.targetFps)
                                            metric(
                                                '分享端上限', '${data.hostFps} FPS'),
                                          frameRateMenu(),
                                        ],
                                        const Divider(height: 1),
                                        Row(children: [
                                          selector(true),
                                          if (!data.game) ...[
                                            Container(
                                                width: 1,
                                                height: 14,
                                                color: colors.outlineVariant),
                                            selector(false),
                                          ]
                                        ]),
                                      ]
                                    ]))))))),
          ]);
        }));
  }
}

class _PanelLayout extends SingleChildLayoutDelegate {
  const _PanelLayout(this.position);
  final Offset position;
  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) =>
      constraints.loosen();
  @override
  Offset getPositionForChild(Size size, Size childSize) => Offset(
      position.dx.clamp(0.0, size.width - childSize.width),
      position.dy.clamp(0.0, size.height - childSize.height));
  @override
  bool shouldRelayout(_PanelLayout oldDelegate) =>
      oldDelegate.position != position;
}
