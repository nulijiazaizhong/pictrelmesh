import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:pictrelmesh/main.dart';

void main() {
  testWidgets('服务器设置拒绝无效端口和公钥', (tester) async {
    await tester.pumpWidget(const MaterialApp(home: Home()));
    final settings = find.byTooltip('服务器设置');
    if (settings.evaluate().isNotEmpty) {
      await tester.tap(settings);
      await tester.pumpAndSettle();
    }
    final host = find.byType(TextField).first;
    await tester.enterText(host, 'localhost:65535');
    await tester.tap(find.text('保存设置'));
    await tester.pumpAndSettle();
    expect(find.textContaining('65534'), findsOneWidget);
    await tester.enterText(host, 'localhost:21116');
    await tester.enterText(find.byType(TextField).last, 'bad');
    await tester.tap(find.text('保存设置'));
    await tester.pumpAndSettle();
    expect(find.textContaining('完整公钥'), findsOneWidget);
    expect(find.text('允许观看'), findsNothing);
  });
}
