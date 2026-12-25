import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:pictrelmesh/stream_panel.dart';

void main() {
  testWidgets('游戏锁定时只保留线路选择', (tester) async {
    for (final rate in [60, 90]) {
      final stats = StreamStats.parse(
          '3 0 2 2 7 59.9 7.1 1920 1080 2.9 $rate $rate game')!;
      await tester.pumpWidget(MaterialApp(
          home: Scaffold(
              body: StreamPanel(
        stats: stats,
        preferredRoute: 0,
        quality: 1,
        targetFps: 30,
        onChange: (_, __, ___) {},
      ))));
      expect(find.text('1080p · $rate FPS'), findsOneWidget);
      expect(find.byTooltip('调整帧率'), findsNothing);
      expect(find.byTooltip('调整画质'), findsNothing);
      expect(find.byTooltip('切换线路'), findsOneWidget);
    }
  });

  testWidgets('观看指标、切换线路与画质、拖动收起', (tester) async {
    final stats = StreamStats.parse('3 0 2 45 83 14.8 2.15 1920 1080 3.2')!;
    var chosen = (-1, -1, -1);
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(
            body: StreamPanel(
                stats: stats,
                preferredRoute: 0,
                quality: 2,
                targetFps: 30,
                onChange: (r, q, f) => chosen = (r, q, f)))));
    for (final text in [
      '直连',
      '45 ms',
      '14.8 FPS',
      '2.15 Mbps',
      '1920 × 1080',
      'CPU · 3.2 ms'
    ]) {
      expect(find.text(text), findsOneWidget);
    }
    await tester.tap(find.byTooltip('切换线路'));
    await tester.pumpAndSettle();
    expect(find.text('83 ms'), findsOneWidget);
    await tester.tap(find.text('中转'));
    await tester.pumpAndSettle();
    expect(chosen, (2, 2, 30));
    await tester.tap(find.byTooltip('调整画质'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('均衡'));
    await tester.pumpAndSettle();
    expect(chosen, (0, 1, 30));
    await tester.tap(find.byTooltip('调整画质'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('4K'));
    await tester.pumpAndSettle();
    expect(chosen, (0, 4, 30));
    await tester.tap(find.byTooltip('调整帧率'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('144 FPS'));
    await tester.pumpAndSettle();
    expect(chosen, (0, 2, 144));
    expect(StreamStats.parse('3 0 4 24 32 60.0 22.2 3840 2160 4.1')!.resolution,
        '3840 × 2160');
    final game = StreamStats.parse('3 0 2 2 7 89.9 8.7 1920 1080 2.9 90 90')!;
    expect(
        StreamStats.parse('3 0 2 2 7 89.9 8.7 1920 1080 2.9 90 90 game dxva')!
            .hardware,
        isTrue);
    expect(game.hostFps, 90);
    expect(game.requestedFps, 90);
    final grip = find.byIcon(Icons.drag_indicator);
    final before = tester.getTopLeft(grip);
    await tester.drag(grip, const Offset(200, 180));
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(grip).dx, greaterThan(before.dx));
    await tester.tap(find.byTooltip('收起指标'));
    await tester.pumpAndSettle();
    expect(find.text('帧率'), findsNothing);
    expect(find.text('45 ms'), findsOneWidget);
    await tester.tap(find.byTooltip('展开指标'));
    await tester.pumpAndSettle();
    expect(find.text('帧率'), findsOneWidget);
  });
  testWidgets('小窗口自动精简指标，手动展开后调整窗口仍保留选择', (tester) async {
    await tester.binding.setSurfaceSize(const Size(540, 340));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(
            body: StreamPanel(
                stats:
                    StreamStats.parse('3 0 2 28 83 59.9 2.15 1920 1080 3.2')!,
                preferredRoute: 0,
                quality: 2,
                targetFps: 60,
                onChange: (_, __, ___) {}))));
    expect(find.text('28 ms'), findsOneWidget);
    expect(find.text('分辨率'), findsNothing);
    await tester.tap(find.byTooltip('展开指标'));
    await tester.pumpAndSettle();
    expect(find.text('59.9 FPS'), findsOneWidget);
    await tester.binding.setSurfaceSize(const Size(520, 320));
    await tester.pumpAndSettle();
    expect(find.text('1920 × 1080'), findsOneWidget);
  });
  testWidgets('目标帧率超过分享端限制时显示上限', (tester) async {
    final stats = StreamStats.parse('3 0 0 20 23 89.9 1.08 960 540 0.5 90')!;
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(
            body: StreamPanel(
                stats: stats,
                preferredRoute: 0,
                quality: 0,
                targetFps: 144,
                onChange: (_, __, ___) {}))));
    expect(find.text('分享端上限'), findsOneWidget);
    expect(find.text('90 FPS'), findsOneWidget);
    expect(find.text('144 FPS'), findsOneWidget);
    expect(find.text('89.9 FPS'), findsOneWidget);
  });

  testWidgets('只允许中转时禁用直连', (tester) async {
    final stats = StreamStats.parse('2 1 1 -1 143 14.6 1.08 1280 720 2.3')!;
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(
            body: StreamPanel(
                stats: stats,
                preferredRoute: 0,
                quality: 1,
                targetFps: 144,
                onChange: (r, q, f) => fail('disabled')))));
    await tester.tap(find.byTooltip('切换线路'));
    await tester.pumpAndSettle();
    expect(find.text('不可用'), findsOneWidget);
    await tester.tap(find.text('直连'));
    await tester.pumpAndSettle();
    expect(find.text('不可用'), findsOneWidget);
  });
}
