import 'package:couchmates/screens/delay_panel.dart';
import 'package:couchmates_core/couchmates_core.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('the Sync panel nudges and resets each delay', (tester) async {
    final sent = <(String, String)>[];
    final delays = PlayerDelays((p, v) async => sent.add((p, v)));
    var closed = false;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: DelayPanel(delays: delays, onClose: () => closed = true),
        ),
      ),
    );
    expect(find.text('0 s'), findsNWidgets(2));
    expect(find.text('Reset'), findsNothing);

    // Subtitles row comes first.
    await tester.tap(find.text('+0.1').first);
    await tester.tap(find.text('+0.1').first);
    await tester.tap(find.text('−1 s').last);
    await tester.pump();
    expect(find.text('+0.2 s'), findsOneWidget);
    expect(find.text('−1.0 s'), findsOneWidget);
    expect(sent, [('sub-delay', '0.100'), ('sub-delay', '0.200'), ('audio-delay', '-1.000')]);

    await tester.tap(find.text('Reset').first);
    await tester.pump();
    expect(delays.subtitlesMs, 0);
    expect(find.text('Reset'), findsOneWidget);

    await tester.tap(find.byTooltip('Close'));
    expect(closed, isTrue);
  });
}
