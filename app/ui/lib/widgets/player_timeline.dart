import 'package:flutter/material.dart';

import '../media/intro_chapter.dart';

String playbackTime(Duration d) {
  final h = d.inHours;
  final m = d.inMinutes.remainder(60).toString().padLeft(h > 0 ? 2 : 1, '0');
  final s = d.inSeconds.remainder(60).toString().padLeft(2, '0');
  return h > 0 ? '$h:$m:$s' : '$m:$s';
}

String chapterLabel(List<PlayerChapter> chapters, int index) {
  final title = chapters[index].title;
  return title.isEmpty ? 'Chapter ${index + 1}' : title;
}

class PlayerTimeline extends StatefulWidget {
  const PlayerTimeline({
    super.key,
    required this.position,
    required this.duration,
    required this.buffer,
    required this.chapters,
    required this.onScrub,
    required this.onSeek,
  });

  final Duration position;
  final Duration duration;
  final Duration buffer;
  final List<PlayerChapter> chapters;
  final ValueChanged<bool> onScrub;
  final ValueChanged<Duration> onSeek;

  @override
  State<PlayerTimeline> createState() => _PlayerTimelineState();
}

class _PlayerTimelineState extends State<PlayerTimeline> {
  double? _hover;
  double? _drag;

  @override
  Widget build(BuildContext context) {
    final total = widget.duration.inMilliseconds;
    final enabled = total > 0;
    final fraction = enabled ? (widget.position.inMilliseconds / total).clamp(0.0, 1.0) : 0.0;
    final preview = _drag ?? _hover;
    Duration time(double value) => Duration(milliseconds: (total * value).round());
    const style = TextStyle(
      color: Colors.white,
      fontWeight: FontWeight.w600,
      fontSize: 13,
      fontFeatures: [FontFeature.tabularFigures()],
    );
    return Row(
      children: [
        Text(playbackTime(time(_drag ?? fraction)), style: style),
        const SizedBox(width: 16),
        Expanded(
          child: LayoutBuilder(
            builder: (context, constraints) {
              final width = constraints.maxWidth;
              final bubbleWidth = width.clamp(0.0, 196.0);
              final index = preview == null ? -1 : widget.chapters.lastIndexWhere((c) => c.start <= time(preview));
              return MouseRegion(
                onHover: (e) => setState(() => _hover = (e.localPosition.dx / width).clamp(0.0, 1.0)),
                onExit: (_) => setState(() => _hover = null),
                child: SizedBox(
                  height: 40,
                  child: Stack(
                    clipBehavior: Clip.none,
                    fit: StackFit.expand,
                    children: [
                      SliderTheme(
                        data: SliderTheme.of(context).copyWith(
                          trackHeight: preview == null ? 4 : 6,
                          trackShape: const RoundedRectSliderTrackShape(),
                          thumbShape: RoundSliderThumbShape(enabledThumbRadius: preview == null ? 5 : 8),
                          overlayShape: const RoundSliderOverlayShape(overlayRadius: 14),
                          inactiveTrackColor: Colors.white24,
                          secondaryActiveTrackColor: Colors.white54,
                          thumbColor: Colors.white,
                        ),
                        child: Slider(
                          padding: EdgeInsets.zero,
                          value: _drag ?? fraction,
                          secondaryTrackValue: enabled ? (widget.buffer.inMilliseconds / total).clamp(0.0, 1.0) : null,
                          semanticFormatterCallback: (v) => playbackTime(time(v)),
                          onChangeStart: (_) => widget.onScrub(true),
                          onChanged: enabled ? (v) => setState(() => _drag = v) : null,
                          onChangeEnd: (v) {
                            setState(() {
                              if (_hover != null) _hover = v;
                              _drag = null;
                            });
                            widget.onScrub(false);
                            widget.onSeek(time(v));
                          },
                        ),
                      ),
                      if (enabled)
                        for (final chapter in widget.chapters)
                          if (chapter.start > Duration.zero && chapter.start < widget.duration)
                            Positioned(
                              left: width * chapter.start.inMilliseconds / total - 1,
                              top: 16,
                              bottom: 16,
                              child: const IgnorePointer(
                                child: ColoredBox(color: Colors.black87, child: SizedBox(width: 2)),
                              ),
                            ),
                      if (enabled && preview != null)
                        Positioned(
                          bottom: 36,
                          width: bubbleWidth,
                          left: (width * preview - bubbleWidth / 2).clamp(0.0, width - bubbleWidth),
                          child: IgnorePointer(
                            child: Center(
                              child: Container(
                                decoration: BoxDecoration(
                                  color: const Color(0xEE11121B),
                                  borderRadius: BorderRadius.circular(10),
                                  border: Border.all(color: Colors.white24),
                                ),
                                padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 7),
                                child: Column(
                                  mainAxisSize: MainAxisSize.min,
                                  children: [
                                    if (index >= 0)
                                      Text(
                                        chapterLabel(widget.chapters, index),
                                        maxLines: 1,
                                        overflow: TextOverflow.ellipsis,
                                        style: style.copyWith(color: Colors.white70),
                                      ),
                                    Text(playbackTime(time(preview)), style: style),
                                  ],
                                ),
                              ),
                            ),
                          ),
                        ),
                    ],
                  ),
                ),
              );
            },
          ),
        ),
        const SizedBox(width: 16),
        Text(enabled ? playbackTime(widget.duration) : '--:--', style: style.copyWith(color: Colors.white70)),
      ],
    );
  }
}
