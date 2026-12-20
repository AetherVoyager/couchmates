import 'package:couchmates/screens/playback_settings.dart';
import 'package:couchmates/watch_together/watch_together.dart';
import 'package:couchmates_core/couchmates_core.dart';
import 'package:provider/provider.dart';
import 'package:couchmates/widgets/player_timeline.dart';
import 'package:couchmates/widgets/player_toolbar.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('playback menu separates settings and applies speed and subtitle choices', (tester) async {
    final settings = AppSettings(MemorySettingsStore());
    final session = HubSession(store: MemorySessionStore(), deviceName: 'Test');
    final rates = <double>[];
    final sizes = <int>[];
    await tester.pumpWidget(
      MultiProvider(
        providers: [
          ChangeNotifierProvider.value(value: settings),
          ChangeNotifierProvider(
            create: (_) => WatchTogether(session: session, navigator: GlobalKey<NavigatorState>(), settings: settings),
          ),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: PlaybackSettings(rate: 1, onRate: rates.add, onSize: sizes.add),
          ),
        ),
      ),
    );
    expect(find.byType(Divider), findsAtLeastNWidgets(3));
    await tester.tap(find.text('Playback speed'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(CheckedPopupMenuItem<double>, '1.5×'));
    await tester.pumpAndSettle();
    expect(rates, [1.5]);
    await tester.tap(find.text('Subtitle size'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(CheckedPopupMenuItem<int>, '120%'));
    await tester.pumpAndSettle();
    expect(sizes, [120]);
  });

  testWidgets('hover previews chapter and time, drag seeks only on release', (tester) async {
    final seeks = <Duration>[];
    final scrubs = <bool>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Center(
            child: PlayerTimeline(
              position: const Duration(minutes: 1),
              duration: const Duration(minutes: 10),
              buffer: const Duration(minutes: 4),
              chapters: const [
                (start: Duration.zero, title: 'Prologue'),
                (start: Duration(minutes: 3), title: 'Opening'),
              ],
              onScrub: scrubs.add,
              onSeek: seeks.add,
            ),
          ),
        ),
      ),
    );
    final slider = find.byType(Slider);
    expect(tester.widget<Slider>(slider).secondaryTrackValue, .4);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer();
    final center = tester.getCenter(slider);
    await mouse.moveTo(center);
    await tester.pump();
    expect(find.text('Opening'), findsOneWidget);
    expect(find.text('5:00'), findsOneWidget);
    await mouse.down(center);
    await mouse.moveTo(center + Offset(tester.getSize(slider).width / 4, 0));
    await tester.pump();
    expect(seeks, isEmpty);
    expect(scrubs, [true]);
    await mouse.up();
    await tester.pumpAndSettle();
    expect(scrubs, [true, false]);
    expect(seeks.single.inSeconds, closeTo(450, 1));
    await mouse.removePointer();
  });

  testWidgets('timeline is disabled until duration is known', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: PlayerTimeline(
            position: Duration.zero,
            duration: Duration.zero,
            buffer: Duration.zero,
            chapters: const [],
            onScrub: (_) => fail('scrub'),
            onSeek: (_) => fail('seek'),
          ),
        ),
      ),
    );
    expect(tester.widget<Slider>(find.byType(Slider)).onChanged, isNull);
    expect(find.text('--:--'), findsOneWidget);
  });

  testWidgets('toolbar fits desktop and compact widths with all actions', (tester) async {
    for (final width in [320, 480, 760, 1280]) {
      await tester.binding.setSurfaceSize(Size(width.toDouble(), 400));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final buttons = List<Widget>.generate(6, (_) => IconButton(onPressed: () {}, icon: const Icon(Icons.play_arrow)));
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 24),
              child: PlayerToolbar(
                transport: buttons,
                tools: buttons.take(5).toList(),
                volume: SizedBox(width: width < 480 ? 48 : 156),
                finish: DateTime(2026, 1, 1, 20),
              ),
            ),
          ),
        ),
      );
      expect(tester.takeException(), isNull);
      expect(find.byType(IconButton), findsNWidgets(11));
      expect(find.textContaining('Ends at'), width == 1280 ? findsOneWidget : findsNothing);
    }
  });
}
