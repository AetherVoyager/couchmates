import 'dart:async';

import 'package:couchmates_core/couchmates_core.dart';
import 'package:flutter/material.dart';

/// Subtitle and audio delay for this playback, opened from the Audio and
/// Subtitles menus. Keys work too: Z / X move the subtitles, Ctrl − / Ctrl +
/// the sound, a tenth of a second at a time.
class DelayPanel extends StatelessWidget {
  const DelayPanel({super.key, required this.delays, required this.onClose});

  final PlayerDelays delays;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 340,
      padding: const EdgeInsets.fromLTRB(16, 8, 8, 12),
      decoration: BoxDecoration(color: Colors.black.withValues(alpha: 0.8), borderRadius: BorderRadius.circular(12)),
      child: DefaultTextStyle(
        style: const TextStyle(color: Colors.white, fontSize: 13),
        child: ListenableBuilder(
          listenable: delays,
          builder: (context, _) => Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                children: [
                  const Expanded(
                    child: Text('Sync', style: TextStyle(fontSize: 16, fontWeight: FontWeight.w600)),
                  ),
                  IconButton(
                    tooltip: 'Close',
                    icon: const Icon(Icons.close, color: Colors.white, size: 20),
                    onPressed: onClose,
                  ),
                ],
              ),
              _DelayRow(
                delays: delays,
                kind: DelayKind.subtitles,
                title: 'Subtitle delay',
                hint: 'Subtitles too early? Press + (X). Too late? Press − (Z).',
              ),
              const SizedBox(height: 12),
              _DelayRow(
                delays: delays,
                kind: DelayKind.audio,
                title: 'Audio delay',
                hint: 'Sound before the lips move? Press + (Ctrl +). After? Press − (Ctrl −).',
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _DelayRow extends StatelessWidget {
  const _DelayRow({required this.delays, required this.kind, required this.title, required this.hint});

  final PlayerDelays delays;
  final DelayKind kind;
  final String title;
  final String hint;

  @override
  Widget build(BuildContext context) {
    final ms = delays.of(kind);
    Widget step(String label, int by, String tip) => Tooltip(
      message: tip,
      child: TextButton(
        style: TextButton.styleFrom(
          foregroundColor: Colors.white,
          minimumSize: const Size(44, 36),
          padding: const EdgeInsets.symmetric(horizontal: 6),
        ),
        onPressed: () => unawaited(delays.nudge(kind, by)),
        child: Text(label),
      ),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(title, style: const TextStyle(color: Colors.white70)),
            ),
            if (ms != 0)
              TextButton(
                style: TextButton.styleFrom(foregroundColor: Colors.white70, minimumSize: const Size(0, 28)),
                onPressed: () => unawaited(delays.reset(kind)),
                child: const Text('Reset'),
              ),
          ],
        ),
        Row(
          children: [
            step('−1 s', -1000, 'One second earlier'),
            step('−0.1', -PlayerDelays.stepMs, 'A tenth of a second earlier'),
            Expanded(
              child: Text(
                formatDelay(ms),
                textAlign: TextAlign.center,
                semanticsLabel: '$title ${formatDelay(ms)}',
                style: const TextStyle(fontSize: 16, fontFeatures: [FontFeature.tabularFigures()]),
              ),
            ),
            step('+0.1', PlayerDelays.stepMs, 'A tenth of a second later'),
            step('+1 s', 1000, 'One second later'),
          ],
        ),
        Text(hint, style: const TextStyle(color: Colors.white54, fontSize: 12)),
      ],
    );
  }
}
