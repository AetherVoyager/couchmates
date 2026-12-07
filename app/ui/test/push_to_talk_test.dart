import 'package:couchmates/watch_together/push_to_talk.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('push-to-talk key names', () {
    expect(pushToTalkKeyLabel(0x60), '`', reason: 'the default key');
    expect(pushToTalkKeyLabel(LogicalKeyboardKey.keyV.keyId), 'V');
    expect(pushToTalkKeyLabel(LogicalKeyboardKey.space.keyId), 'Space');
  });

  testWidgets('the key picker refuses player keys and takes the next key', (tester) async {
    int? picked;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) =>
              TextButton(onPressed: () async => picked = await pickPushToTalkKey(context), child: const Text('pick')),
        ),
      ),
    );
    await tester.tap(find.text('pick'));
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.keyM);
    await tester.pump();
    expect(find.textContaining('is a player key'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
    await tester.pumpAndSettle();
    expect(picked, LogicalKeyboardKey.keyV.keyId);
    expect(find.text('Push-to-talk key'), findsNothing);
  });
}
