import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:os_media_controls/os_media_controls.dart';

/// What the player does when a media key or Windows' media overlay asks.
/// The player routes these through the watch party when it's in one.
class MediaSessionHandlers {
  const MediaSessionHandlers({
    required this.play,
    required this.pause,
    required this.toggle,
    required this.seekTo,
    required this.seekBy,
    required this.next,
  });

  final VoidCallback play;
  final VoidCallback pause;
  final VoidCallback toggle;
  final void Function(Duration position) seekTo;

  /// Skips forward (true) or back (false) by the player's own step.
  final void Function(bool forward) seekBy;
  final VoidCallback next;
}

/// The operating system's media session: the plugin by default, a fake in
/// tests.
abstract interface class MediaSessionBackend {
  Stream<MediaControlEvent> get events;
  Future<void> setMetadata(MediaMetadata metadata);
  Future<void> setPlaybackState(MediaPlaybackState state);
  Future<void> enableControls(List<MediaControl> controls);
  Future<void> disableControls(List<MediaControl> controls);
  Future<void> clear();
}

final class OsMediaSessionBackend implements MediaSessionBackend {
  const OsMediaSessionBackend();

  @override
  Stream<MediaControlEvent> get events => OsMediaControls.controlEvents;
  @override
  Future<void> setMetadata(MediaMetadata metadata) => OsMediaControls.setMetadata(metadata);
  @override
  Future<void> setPlaybackState(MediaPlaybackState state) => OsMediaControls.setPlaybackState(state);
  @override
  Future<void> enableControls(List<MediaControl> controls) => OsMediaControls.enableControls(controls);
  @override
  Future<void> disableControls(List<MediaControl> controls) => OsMediaControls.disableControls(controls);
  @override
  Future<void> clear() => OsMediaControls.clear();
}

/// Hardware media keys (play/pause, next, headset buttons) and the Windows
/// media overlay (SMTC) for one player. mpv's own media-key handling is off
/// (`input-media-keys=no` in the runner), so this is the only way in.
///
/// One player owns the session at a time: when the next episode replaces
/// this player, the new one takes over and the old one's [close] leaves it
/// alone.
class MediaSession {
  MediaSession({required this.handlers, MediaSessionBackend? backend})
    : _backend = backend ?? const OsMediaSessionBackend();

  final MediaSessionHandlers handlers;
  final MediaSessionBackend _backend;
  StreamSubscription<MediaControlEvent>? _events;
  bool _closed = false;

  static MediaSession? _owner;

  /// Whether this session is the one the OS media keys reach.
  bool get active => identical(_owner, this) && !_closed;

  MediaMetadata? _metadata;
  bool? _nextEnabled;

  /// Takes over the OS session and shows [title] in the media overlay.
  void start({required String title, String? subtitle, String? artworkUrl}) {
    if (_closed) return;
    _owner = this;
    _metadata = MediaMetadata(title: title, artist: subtitle, artworkUrl: artworkUrl);
    _guard(() => _backend.setMetadata(_metadata!));
    _guard(() => _backend.enableControls(const [MediaControl.play, MediaControl.pause, MediaControl.seek]));
    try {
      _events = _backend.events.listen(_onEvent, onError: (Object _) {});
    } catch (_) {
      // No media session on this platform (or in tests).
    }
  }

  /// Gives the overlay the length once it's known, for its seek bar.
  void setDuration(Duration duration) {
    final m = _metadata;
    if (!active || m == null || duration <= Duration.zero || m.duration == duration) return;
    _metadata = MediaMetadata(title: m.title, artist: m.artist, artworkUrl: m.artworkUrl, duration: duration);
    _guard(() => _backend.setMetadata(_metadata!));
  }

  /// Whether the Next key plays the next episode.
  void setNextEnabled(bool enabled) {
    if (!active || _nextEnabled == enabled) return;
    _nextEnabled = enabled;
    const next = [MediaControl.next];
    _guard(() => enabled ? _backend.enableControls(next) : _backend.disableControls(next));
  }

  /// Tells the OS where playback is. Called on play, pause, buffering and
  /// jumps; the overlay moves its clock on its own in between.
  void update({required bool playing, required bool buffering, required Duration position, double speed = 1}) {
    if (!active) return;
    final state = buffering && playing
        ? PlaybackState.buffering
        : playing
        ? PlaybackState.playing
        : PlaybackState.paused;
    _guard(
      () => _backend.setPlaybackState(MediaPlaybackState(state: state, position: position, speed: playing ? speed : 0)),
    );
  }

  void _onEvent(MediaControlEvent e) {
    if (!active) return;
    switch (e) {
      case PlayEvent():
        handlers.play();
      case PauseEvent() || StopEvent():
        handlers.pause();
      case TogglePlayPauseEvent():
        handlers.toggle();
      case SeekEvent(:final position):
        handlers.seekTo(position);
      case SkipForwardEvent():
        handlers.seekBy(true);
      case SkipBackwardEvent():
        handlers.seekBy(false);
      case NextTrackEvent():
        if (_nextEnabled == true) handlers.next();
      default:
        break;
    }
  }

  /// Lets go of the OS session, unless another player already took it.
  void close() {
    if (_closed) return;
    final wasOwner = active;
    _closed = true;
    unawaited(_events?.cancel());
    _events = null;
    if (wasOwner) {
      _owner = null;
      _guard(_backend.clear);
    }
  }

  void _guard(Future<void> Function() call) {
    try {
      unawaited(call().catchError((Object _) {}));
    } catch (_) {
      // A missing plugin must never break playback.
    }
  }
}
