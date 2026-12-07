import 'package:couchmates/media/chapter_marker_classifier.dart';
import 'package:couchmates/media/intro_chapter.dart';
import 'package:flutter_test/flutter_test.dart';

import 'chapter_marker_model_cases.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('pickIntro returns the span of the chapter the classifier marks as the intro', () async {
    final classifier = await ChapterMarkerClassifier.bundled;
    for (final c in chapterMarkerModelCases) {
      final duration = Duration(milliseconds: c.spans.last.endMs);
      final intro = pickIntro(
        classifier,
        starts: [for (final s in c.spans) s.startMs],
        titles: [for (final s in c.spans) s.title],
        duration: duration,
      );
      final expected = c.intro;
      if (expected == null) {
        expect(intro, isNull);
      } else {
        final span = c.spans[expected];
        expect(intro, (start: Duration(milliseconds: span.startMs), end: Duration(milliseconds: span.endMs)));
      }
    }
  });

  test('a file with no chapters has no intro', () async {
    final classifier = await ChapterMarkerClassifier.bundled;
    expect(pickIntro(classifier, starts: const [], titles: const [], duration: const Duration(minutes: 20)), isNull);
  });

  test('an episode with a titled opening gets one', () async {
    final classifier = await ChapterMarkerClassifier.bundled;
    final intro = pickIntro(
      classifier,
      starts: const [0, 120000, 210000, 1200000],
      titles: const ['Prologue', 'Opening', 'Part A', 'Ending'],
      duration: const Duration(minutes: 24),
    );
    expect(intro, (start: const Duration(minutes: 2), end: const Duration(milliseconds: 210000)));
  });
}
