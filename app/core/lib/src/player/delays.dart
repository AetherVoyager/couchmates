import 'package:flutter/foundation.dart';

/// Which stream a [PlayerDelays] value shifts.
enum DelayKind {
  /// mpv's `sub-delay`: a positive value shows subtitles later.
  subtitles('sub-delay'),

  /// mpv's `audio-delay`: a positive value plays the sound later.
  audio('audio-delay');

  const DelayKind(this.property);

  /// The mpv property that holds this delay, in seconds.
  final String property;
}

/// Subtitle and audio delay for one playback, in milliseconds, kept in step
/// with the player through [apply] (mpv's `sub-delay` and `audio-delay`).
///
/// Each person sets their own: the delays only move what this device shows
/// or plays, never the position a watch party syncs.
class PlayerDelays extends ChangeNotifier {
  PlayerDelays(this.apply);

  /// Sets an mpv property, such as `Player.setProperty`.
  final Future<void> Function(String property, String value) apply;

  /// One small nudge, as mpv's own z / x and Ctrl+/Ctrl- keys move it.
  static const stepMs = 100;

  /// The furthest either delay goes, either way.
  static const limitMs = 600000;

  int _subtitlesMs = 0;
  int _audioMs = 0;

  int get subtitlesMs => _subtitlesMs;
  int get audioMs => _audioMs;

  int of(DelayKind kind) => kind == DelayKind.subtitles ? _subtitlesMs : _audioMs;

  /// Sets [kind]'s delay to [ms] (clamped to [limitMs]) and returns it.
  Future<int> set(DelayKind kind, int ms) async {
    final next = ms.clamp(-limitMs, limitMs);
    if (next == of(kind)) return next;
    if (kind == DelayKind.subtitles) {
      _subtitlesMs = next;
    } else {
      _audioMs = next;
    }
    notifyListeners();
    await apply(kind.property, (next / 1000).toStringAsFixed(3));
    return next;
  }

  /// Moves [kind]'s delay by [ms] and returns the new value.
  Future<int> nudge(DelayKind kind, int ms) => set(kind, of(kind) + ms);

  /// Puts [kind] back to no delay.
  Future<int> reset(DelayKind kind) => set(kind, 0);
}

/// A delay as people read it: `0 s`, `+0.3 s`, `−1.25 s`.
String formatDelay(int ms) {
  if (ms == 0) return '0 s';
  final s = (ms.abs() / 1000).toStringAsFixed(3).replaceFirst(RegExp(r'0{1,2}$'), '');
  return '${ms > 0 ? '+' : '−'}$s s';
}
