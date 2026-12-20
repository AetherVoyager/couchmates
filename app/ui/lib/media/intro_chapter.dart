import '../mpv/mpv.dart' as mpv;
import 'chapter_marker_classifier.dart';

/// Where a file's intro runs.
typedef IntroSpan = ({Duration start, Duration end});

typedef PlayerChapter = ({Duration start, String title});

/// Share one pass over mpv's chapter list between the timeline and intro detection.
Future<List<PlayerChapter>> readChapters(mpv.Player player) async {
  final count = int.tryParse(await player.getProperty('chapter-list/count') ?? '') ?? 0;
  final chapters = <PlayerChapter>[];
  for (var i = 0; i < count; i++) {
    final seconds = double.tryParse(await player.getProperty('chapter-list/$i/time') ?? '');
    if (seconds == null || !seconds.isFinite || seconds < 0) return const [];
    final start = Duration(milliseconds: (seconds * 1000).round());
    if (chapters.isNotEmpty && start < chapters.last.start) return const [];
    String? title;
    try {
      title = await player.getProperty('chapter-list/$i/title');
    } catch (_) {}
    chapters.add((start: start, title: title?.trim() ?? ''));
  }
  return chapters;
}

/// The intro among chapters starting at [starts] (ms), each running until the next one or the end of the file.
IntroSpan? pickIntro(
  ChapterMarkerClassifier classifier, {
  required List<int> starts,
  required List<String?> titles,
  required Duration duration,
}) {
  if (starts.isEmpty) return null;
  final end = duration.inMilliseconds;
  final spans = <ChapterSpan>[
    for (var i = 0; i < starts.length; i++)
      (
        title: titles[i],
        startMs: starts[i],
        endMs: i + 1 < starts.length ? starts[i + 1] : (end > starts[i] ? end : starts[i]),
      ),
  ];
  // mpv lists chapters in file order, but a damaged file could disagree; the classifier expects real spans.
  if (spans.any((s) => s.endMs < s.startMs)) return null;
  final intro = classifier.pick(spans).intro;
  if (intro == null) return null;
  final s = spans[intro];
  return (start: Duration(milliseconds: s.startMs), end: Duration(milliseconds: s.endMs));
}
