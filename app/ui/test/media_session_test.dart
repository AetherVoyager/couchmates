import 'dart:async';

import 'package:couchmates/services/media_session.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:os_media_controls/os_media_controls.dart';

class _FakeBackend implements MediaSessionBackend {
  // Closed by each test's tearDown.
  // ignore: close_sinks
  final controller = StreamController<MediaControlEvent>.broadcast();
  final metadata = <MediaMetadata>[];
  final states = <MediaPlaybackState>[];
  final enabled = <MediaControl>{};
  int clears = 0;

  @override
  Stream<MediaControlEvent> get events => controller.stream;
  @override
  Future<void> setMetadata(MediaMetadata m) async => metadata.add(m);
  @override
  Future<void> setPlaybackState(MediaPlaybackState s) async => states.add(s);
  @override
  Future<void> enableControls(List<MediaControl> c) async => enabled.addAll(c);
  @override
  Future<void> disableControls(List<MediaControl> c) async => enabled.removeAll(c);
  @override
  Future<void> clear() async => clears++;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late List<String> calls;
  MediaSessionHandlers handlers() => MediaSessionHandlers(
    play: () => calls.add('play'),
    pause: () => calls.add('pause'),
    toggle: () => calls.add('toggle'),
    seekTo: (p) => calls.add('seekTo ${p.inSeconds}'),
    seekBy: (f) => calls.add(f ? 'forward' : 'back'),
    next: () => calls.add('next'),
  );

  setUp(() => calls = []);

  test('media keys and the overlay reach the player', () async {
    final backend = _FakeBackend();
    addTearDown(backend.controller.close);
    final session = MediaSession(handlers: handlers(), backend: backend)..start(title: 'Movie', artworkUrl: 'x');
    expect(backend.metadata.single.title, 'Movie');
    expect(backend.enabled, containsAll([MediaControl.play, MediaControl.pause, MediaControl.seek]));

    for (final e in const <MediaControlEvent>[
      TogglePlayPauseEvent(),
      PlayEvent(),
      PauseEvent(),
      StopEvent(),
      SeekEvent(Duration(seconds: 90)),
      SkipForwardEvent(null),
      SkipBackwardEvent(null),
      NextTrackEvent(), // not enabled: ignored
    ]) {
      backend.controller.add(e);
    }
    await pumpEventQueue();
    expect(calls, ['toggle', 'play', 'pause', 'pause', 'seekTo 90', 'forward', 'back']);

    session.setNextEnabled(true);
    expect(backend.enabled, contains(MediaControl.next));
    backend.controller.add(const NextTrackEvent());
    await pumpEventQueue();
    expect(calls.last, 'next');
    session.close();
  });

  test('reports playing, paused and buffering, and the length', () {
    final backend = _FakeBackend();
    addTearDown(backend.controller.close);
    final session = MediaSession(handlers: handlers(), backend: backend)..start(title: 'Movie');
    session.update(playing: true, buffering: false, position: const Duration(seconds: 5));
    expect(backend.states.last.state, PlaybackState.playing);
    expect(backend.states.last.position, const Duration(seconds: 5));
    session.update(playing: true, buffering: true, position: Duration.zero);
    expect(backend.states.last.state, PlaybackState.buffering);
    session.update(playing: false, buffering: false, position: Duration.zero);
    expect(backend.states.last.state, PlaybackState.paused);
    expect(backend.states.last.speed, 0);

    session.setDuration(const Duration(minutes: 2));
    expect(backend.metadata.last.duration, const Duration(minutes: 2));
    session.close();
    expect(backend.clears, 1);
  });

  test('the next player takes over; the old one closing leaves it alone', () async {
    final backend = _FakeBackend();
    addTearDown(backend.controller.close);
    final first = MediaSession(handlers: handlers(), backend: backend)..start(title: 'E1');
    var secondCalls = 0;
    final second = MediaSession(
      handlers: MediaSessionHandlers(
        play: () {},
        pause: () {},
        toggle: () => secondCalls++,
        seekTo: (_) {},
        seekBy: (_) {},
        next: () {},
      ),
      backend: backend,
    )..start(title: 'E2');
    expect(first.active, isFalse);
    first.close();
    expect(backend.clears, 0);
    expect(second.active, isTrue);

    backend.controller.add(const TogglePlayPauseEvent());
    await pumpEventQueue();
    expect(calls, isEmpty);
    expect(secondCalls, 1);
    second.close();
    expect(backend.clears, 1);
  });

  test('a missing plugin never throws', () {
    final session = MediaSession(handlers: handlers())..start(title: 'Movie');
    session.update(playing: true, buffering: false, position: Duration.zero);
    session.close();
  });
}
