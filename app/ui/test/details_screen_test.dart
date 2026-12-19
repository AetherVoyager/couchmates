import 'package:couchmates/screens/details_screen.dart';
import 'package:couchmates_core/couchmates_core.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:provider/provider.dart';

class _Session extends HubSession {
  _Session() : super(store: MemorySessionStore(), deviceName: 'Test');
  @override
  final catalog = _Catalog();
}

class _Catalog extends StremioClient {
  _Catalog() : super(baseUrl: 'https://example.invalid');
  @override
  Future<StremioMeta?> meta(String type, String id) async => null;
  @override
  Future<StremioStreams> streams(String type, String id) async => const StremioStreams(streams: [], notices: []);
}

Widget details(StremioMeta item) => MultiProvider(
  providers: [
    ChangeNotifierProvider<HubSession>(create: (_) => _Session()),
    ChangeNotifierProvider(create: (_) => ProgressStore(MemorySettingsStore())),
    ChangeNotifierProvider(create: (_) => Watchlist(MemorySettingsStore())),
    ChangeNotifierProvider(create: (_) => AppSettings(MemorySettingsStore())),
  ],
  child: MaterialApp(home: DetailsScreen(item: item)),
);

void main() {
  testWidgets('season and section selection survive switching between cast and episodes', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1280, 960);
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      details(
        const StremioMeta(
          id: 'show',
          name: 'Series',
          type: 'series',
          cast: ['River Finch'],
          videos: [
            StremioVideo(id: 'special', title: 'Bonus', season: 0, episode: 1),
            StremioVideo(id: 'one', title: 'Pilot', season: 1, episode: 1),
            StremioVideo(id: 'two', title: 'Return', season: 2, episode: 1),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('2 seasons'), findsOneWidget);
    expect(find.text('Specials'), findsOneWidget);
    expect(find.text('Pilot'), findsOneWidget);
    await tester.tap(find.text('Season 2'));
    await tester.pumpAndSettle();
    expect(find.text('Return'), findsOneWidget);
    await tester.tap(find.text('About'));
    await tester.pumpAndSettle();
    expect(find.text('River Finch'), findsOneWidget);
    await tester.tap(find.text('Episodes'));
    await tester.pumpAndSettle();
    expect(find.text('Return'), findsOneWidget);
  });
  testWidgets('compact movie without artwork expands its synopsis', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(390, 844);
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      details(StremioMeta(id: 'film', name: 'Wild', type: 'movie', description: 'A long description. ' * 16)),
    );
    await tester.pumpAndSettle();
    expect(find.text('Episodes'), findsNothing);
    await tester.tap(find.text('Read more'));
    await tester.pumpAndSettle();
    expect(find.text('Less'), findsOneWidget);
  });
}
