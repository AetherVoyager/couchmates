import 'package:couchmates_core/couchmates_core.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('nudges set the mpv property in seconds', () async {
    final sent = <(String, String)>[];
    final d = PlayerDelays((p, v) async => sent.add((p, v)));
    var notified = 0;
    d.addListener(() => notified++);

    expect(await d.nudge(DelayKind.subtitles, PlayerDelays.stepMs), 100);
    expect(await d.nudge(DelayKind.subtitles, PlayerDelays.stepMs), 200);
    expect(await d.nudge(DelayKind.audio, -1000), -1000);
    expect(d.subtitlesMs, 200);
    expect(d.audioMs, -1000);
    expect(sent, [('sub-delay', '0.100'), ('sub-delay', '0.200'), ('audio-delay', '-1.000')]);
    expect(notified, 3);

    expect(await d.reset(DelayKind.subtitles), 0);
    expect(sent.last, ('sub-delay', '0.000'));
    // Nothing changes, nothing is sent.
    await d.reset(DelayKind.subtitles);
    expect(sent, hasLength(4));
  });

  test('delays are clamped', () async {
    final d = PlayerDelays((_, _) async {});
    expect(await d.set(DelayKind.audio, 10000000), PlayerDelays.limitMs);
    expect(await d.set(DelayKind.audio, -10000000), -PlayerDelays.limitMs);
  });

  test('formatDelay', () {
    expect(formatDelay(0), '0 s');
    expect(formatDelay(300), '+0.3 s');
    expect(formatDelay(-1250), '−1.25 s');
    expect(formatDelay(2000), '+2.0 s');
    expect(formatDelay(-5), '−0.005 s');
  });
}
