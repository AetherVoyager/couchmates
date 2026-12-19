import 'dart:async';

import '../hub/api.dart';
import '../stremio/models.dart';

/// Turns the player's play and pause changes into scrobbles: `start` when
/// playback starts or resumes, `pause` when it pauses, `stop` at the end or
/// when the player closes. Repeats are dropped, so it can be fed every
/// change the player reports.
///
/// Writes are kept at least [gap] apart: Simkl takes one scrobble per user
/// every 20 seconds and refuses the rest (`400 RATE_LIMIT`), so a quick
/// play, pause, play only sends where it ended up, once the gap has passed.
class Scrobbler {
  Scrobbler._(this._send, this.kind, this.imdb, this.season, this.episode, this.gap);

  /// Null when [meta] can't be scrobbled (no IMDb id, or an episode without
  /// a season and number).
  static Scrobbler? forTitle(
    Future<void> Function(ScrobbleRequest) send, {
    required StremioMeta meta,
    StremioVideo? video,
    Duration gap = const Duration(seconds: 20),
  }) {
    final imdb = meta.id;
    if (!RegExp(r'^tt\d+$').hasMatch(imdb)) return null;
    if (video != null && (video.season == null || video.episode == null)) return null;
    return Scrobbler._(send, video == null ? 'movie' : 'episode', imdb, video?.season, video?.episode, gap);
  }

  final Future<void> Function(ScrobbleRequest) _send;
  final String kind;
  final String imdb;
  final int? season;
  final int? episode;

  /// The least time between two writes.
  final Duration gap;

  String? _sent;
  DateTime? _sentAt;
  bool _stopped = false;
  ({String action, double progress})? _pending;
  Completer<void>? _waiting;

  Future<void> _report(String action, double progress) {
    if (_stopped) return Future.value();
    if (action == 'stop') _stopped = true;
    final waiting = _waiting;
    if (waiting != null) {
      // A write is already waiting out the gap: it sends this one instead.
      _pending = (action: action, progress: progress);
      return waiting.future;
    }
    if (action == _sent) return Future.value();
    _pending = (action: action, progress: progress);
    final since = _sentAt == null ? gap : DateTime.now().difference(_sentAt!);
    if (since >= gap) return _flush();
    final done = _waiting = Completer<void>();
    Timer(gap - since, () {
      _waiting = null;
      done.complete(_flush());
    });
    return done.future;
  }

  Future<void> _flush() async {
    final p = _pending;
    _pending = null;
    if (p == null || p.action == _sent) return;
    _sent = p.action;
    _sentAt = DateTime.now();
    await _send(
      ScrobbleRequest(
        action: p.action,
        kind: kind,
        imdb: imdb,
        season: season,
        episode: episode,
        progress: (p.progress * 100).clamp(0, 100).toDouble(),
      ),
    );
  }

  /// [fraction] watched, 0–1.
  Future<void> playing(bool isPlaying, double fraction) => _report(isPlaying ? 'start' : 'pause', fraction);

  Future<void> stopped(double fraction) => _report('stop', fraction);

  /// What marking [meta] watched or not watched in the app tells the
  /// trackers: one [video], a whole [season] of a show, or (neither) the
  /// whole movie or show. Null when it can't be sent (no IMDb id, or an
  /// episode without a season and number).
  static ScrobbleRequest? mark(StremioMeta meta, {StremioVideo? video, int? season, required bool watched}) {
    final imdb = meta.id;
    if (!RegExp(r'^tt\d+$').hasMatch(imdb)) return null;
    if (video != null && (video.season == null || video.episode == null)) return null;
    final kind = video != null ? 'episode' : (meta.isSeries ? 'show' : 'movie');
    return ScrobbleRequest(
      action: watched ? 'watched' : 'unwatched',
      kind: kind,
      imdb: imdb,
      season: video?.season ?? (kind == 'show' ? season : null),
      episode: video?.episode,
      progress: watched ? 100 : 0,
    );
  }
}
