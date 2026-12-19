import 'dart:async';
import 'dart:io';

import 'package:couchmates_core/couchmates_core.dart';
import 'package:file_picker/file_picker.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:provider/provider.dart';

import '../media/intro_chapter.dart';
import '../mpv/mpv.dart' as mpv;
import '../services/media_session.dart';
import '../utils/track_label_builder.dart';
import '../watch_together/mpv_adapter.dart';
import '../watch_together/friends.dart';
import '../watch_together/watch_together.dart';
import '../watch_together/watch_together_sheet.dart';
import '../widgets/voice_button.dart';
import 'delay_panel.dart';
import 'media_info_panel.dart';
import 'settings/setting_tiles.dart' show languageName;
import 'stream_options.dart';
import 'subtitle_search_panel.dart';
import '../widgets/toasts.dart';

const _window = MethodChannel('plezy/window');

/// Stremio's OpenSubtitles addon, for subtitles the file doesn't have when
/// the catalog isn't an [AddonSet] (which has its own subtitle add-ons).
final _openSubtitles = StremioClient(baseUrl: openSubtitlesAddon);

/// Plays one [Playable] with mpv. In a watch party it shares the title (as
/// host) or follows the room's choice, and play, pause and seek go through
/// the room so everyone stays together.
class PlayerScreen extends StatefulWidget {
  const PlayerScreen({super.key, required this.playable});

  final Playable playable;

  @override
  State<PlayerScreen> createState() => _PlayerScreenState();
}

class _PlayerScreenState extends State<PlayerScreen> {
  late final WatchTogether _watch;
  late final FriendsLink _friends;
  late final mpv.Player _player;
  late final MpvPartyAdapter _adapter;
  late final MediaSession _media;
  late final AppSettings _settings;
  late final ProgressStore _progress;
  final _subs = <StreamSubscription<Object?>>[];
  final _focus = FocusNode();
  Timer? _saveTimer;
  bool _tracksChosen = false;
  bool _resumeChecked = false;
  bool _endHandled = false;

  /// The intro chapter, found once per file, that the Skip intro button jumps past.
  IntroSpan? _intro;
  bool _introChecked = false;

  /// The chosen volume (0 to 100), kept while muted so unmuting returns to it.
  double _volume = 100;
  bool _muted = false;
  Timer? _volumeSave;
  Scrobbler? _scrobbler;

  /// The movie is lowered while others talk in voice chat.
  bool _ducked = false;
  Timer? _unduck;

  Duration _position = Duration.zero;
  Duration _duration = Duration.zero;
  bool _playing = false;
  bool _buffering = true;

  /// Until the first frame, the native video layer under the window shows
  /// nothing, so the screen stays black instead of see-through.
  bool _started = false;
  mpv.Tracks _tracks = const mpv.Tracks();
  mpv.TrackSelection _selection = const mpv.TrackSelection();
  String? _error;

  /// Subtitles OpenSubtitles has for this title (null until they arrive),
  /// the ones loaded into the player by URL, and the language to load one in
  /// at start when the file has none the settings want.
  List<OnlineSubtitle>? _online;
  final _onlineAdded = <String>{};
  String? _autoOnline;
  bool _autoOnlineDone = false;

  /// Search subtitles: whether the panel is open, the file's hash (worked
  /// out once, when it first opens), and what it loaded.
  bool _subtitleSearch = false;
  Future<String?>? _hash;
  final _searchLoaded = <String>{};

  /// The room the player is attached to, if any.
  WatchRoom? _attachedTo;
  bool _controlsVisible = true;
  Timer? _hideTimer;
  bool _fullscreen = false;
  double? _dragging;
  bool _showInfo = false;

  /// This person's own subtitle and audio delay, and whether their panel is open.
  late final _delays = PlayerDelays(_player.setProperty);
  bool _showDelays = false;

  Playable get _p => widget.playable;

  @override
  void initState() {
    super.initState();
    _watch = context.read<WatchTogether>();
    _watch.playing = _p;
    _friends = context.read<FriendsLink>()
      ..playerState(_p, paused: true)
      ..playerPlayback(_p, _playbackInfo);
    _watch.addListener(_syncRoom);
    _watch.voice.addListener(_duck);
    _settings = context.read<AppSettings>();
    _progress = context.read<ProgressStore>();
    final last = _settings.get(Settings.lastVolume);
    _volume = (_settings.get(Settings.rememberVolume) && last >= 0 ? last : _settings.get(Settings.defaultVolume))
        .clamp(0, 100)
        .toDouble();
    _player = mpv.Player(hardwareDecoding: _settings.get(Settings.hardwareDecoding));
    final session = context.read<HubSession>();
    _scrobbler = Scrobbler.forTitle(session.scrobble, meta: _p.meta, video: _p.video);
    _adapter = MpvPartyAdapter(_player);
    _media = MediaSession(
      handlers: MediaSessionHandlers(
        play: () => _setPlaying(true),
        pause: () => _setPlaying(false),
        toggle: _togglePlay,
        seekTo: _seekTo,
        seekBy: (forward) => _seekBy(forward ? _settings.get(Settings.seekForward) : -_settings.get(Settings.seekBack)),
        next: () {
          final next = _nextEpisode;
          if (next != null && _canPlayNext) unawaited(_playNext(next));
        },
      ),
    )..start(title: _p.title, subtitle: _p.video == null ? null : _p.meta.name, artworkUrl: _p.meta.poster);
    final s = _player.streams;
    _subs.addAll([
      s.position.listen((v) => setState(() => _position = v)),
      s.duration.listen((v) {
        setState(() => _duration = v);
        _media.setDuration(v);
        _maybeResume();
        _syncRoom();
        // mpv starts playing before a stream's length is known, so the
        // `start` the playing listener skipped goes out here.
        if (v > Duration.zero) unawaited(_scrobbler?.playing(_playing, _fraction));
      }),
      s.playing.listen((v) {
        setState(() => _playing = v);
        _friends.playerState(_p, paused: !v);
        _attachedTo?.playerChanged();
        _reportMedia();
        if (_duration > Duration.zero) unawaited(_scrobbler?.playing(v, _fraction));
      }),
      s.buffering.listen((v) {
        setState(() => _buffering = v);
        _attachedTo?.playerChanged();
        _reportMedia();
      }),
      s.playheadJump.listen((_) {
        _attachedTo?.playerChanged();
        _reportMedia();
      }),
      s.playbackRestart.listen((_) {
        if (!_started) setState(() => _started = true);
        unawaited(_readFormat());
        unawaited(_findIntro());
      }),
      s.tracks.listen((v) {
        setState(() => _tracks = v);
        _chooseTracks();
      }),
      s.track.listen((v) => setState(() => _selection = v)),
      s.error.listen((e) => setState(() => _error = e.message)),
      s.completed.listen((done) {
        if (done) unawaited(_onEnded());
      }),
      _watch.notices.stream.listen(_toast),
    ]);
    _open();
    if (_settings.get(Settings.onlineSubtitles)) unawaited(_loadOnlineSubtitles());
    _scheduleHide();
    _saveTimer = Timer.periodic(const Duration(seconds: 10), (_) {
      if (_playing) unawaited(_saveProgress());
    });
  }

  /// The file's format from mpv, read when playback (re)starts, for the
  /// admin's Tracearr.
  Map<String, String?> _format = const {};

  Future<void> _readFormat() async {
    const props = [
      'current-tracks/video/codec',
      'video-codec',
      'width',
      'height',
      'video-bitrate',
      'audio-codec-name',
      'audio-params/channel-count',
    ];
    final next = <String, String?>{};
    for (final p in props) {
      try {
        final v = await _player.getProperty(p);
        next[p] = (v == null || v.isEmpty) ? null : v;
      } catch (_) {
        next[p] = null;
      }
    }
    _format = next;
  }

  Future<void> _findIntro() async {
    if (_introChecked || _duration <= Duration.zero) return;
    _introChecked = true;
    try {
      final intro = await findIntro(_player, _duration);
      if (mounted && intro != null) setState(() => _intro = intro);
    } catch (_) {
      // No chapters to read: no button.
    }
  }

  /// Whether to offer Skip intro now: inside the intro, short of its last
  /// seconds, and (in a party) only to whoever may move the room.
  bool _showSkipIntro(WatchRoom? room) {
    final intro = _intro;
    if (intro == null || _dragging != null) return false;
    if (room != null && room.inRoom && !room.canControl) return false;
    return _position >= intro.start && _position < intro.end - const Duration(seconds: 2);
  }

  /// Jumps to the end of the intro; in a party the room seeks everyone.
  void _skipIntro() {
    final intro = _intro;
    if (intro != null) _seekTo(intro.end);
  }

  PlaybackInfo? _playbackInfo() {
    int? number(String k) => double.tryParse(_format[k] ?? '')?.round();
    final codec = _format['current-tracks/video/codec'] ?? _format['video-codec'];
    return PlaybackInfo(
      positionMs: _position.inMilliseconds,
      durationMs: _duration > Duration.zero ? _duration.inMilliseconds : null,
      width: number('width'),
      height: number('height'),
      // The short name (`hevc`); older mpv only has a description such as "HEVC (High Efficiency Video Coding)".
      videoCodec: codec?.split(' ').first.toLowerCase(),
      audioCodec: _format['audio-codec-name'],
      audioChannels: number('audio-params/channel-count'),
      bitrate: number('video-bitrate'),
    );
  }

  Future<void> _open() async {
    try {
      // In a party the room decides when to start, so open paused.
      final partyChoice = _watch.room?.inRoom == true && !(_watch.room?.isHost ?? true);
      await applyStreamOptions(_player);
      if (_settings.get(Settings.smoothMotion)) await _smoothMotion();
      await _player.open(mpv.Media(_p.url, headers: _p.headers.isEmpty ? null : _p.headers), play: !partyChoice);
      await _player.setVolume(_volume);
      final scale = _settings.get(Settings.subtitleSize) / 100;
      if (scale != 1) await _player.setProperty('sub-scale', scale.toStringAsFixed(2));
    } catch (e) {
      if (mounted) setState(() => _error = "Couldn't open this stream.");
    }
  }

  /// Turns on mpv's smooth motion before the file loads: frames are timed to
  /// the display (`display-resample`, which nudges audio speed by a fraction
  /// of a percent instead of dropping or repeating frames) and blended where a
  /// frame falls between two refreshes. `oversample` blends only at frame
  /// edges, so motion stays sharp, with no "soap opera" look. A player that
  /// refuses an option keeps its default sync, so playback still starts.
  Future<void> _smoothMotion() async {
    const options = {'video-sync': 'display-resample', 'interpolation': 'yes', 'tscale': 'oversample'};
    for (final MapEntry(:key, :value) in options.entries) {
      try {
        await _player.setProperty(key, value);
      } catch (_) {}
    }
  }

  Future<void> _loadOnlineSubtitles() async {
    final catalog = context.read<HubSession>().catalog;
    final subs = await fetchOnlineSubtitles(catalog is AddonSet ? catalog : _openSubtitles, _p);
    if (!mounted) return;
    setState(() => _online = subs);
    _maybeAutoOnline();
  }

  /// Loads the best online subtitle in [_autoOnline] once both the file's
  /// tracks and the online list are known.
  void _maybeAutoOnline() {
    final lang = _autoOnline, online = _online;
    if (_autoOnlineDone || lang == null || online == null) return;
    _autoOnlineDone = true;
    final best = online.where((s) => normalizeLanguage(s.language) == lang).firstOrNull;
    if (best != null) unawaited(_addOnline(best));
  }

  /// Loads [sub] into mpv as an external track and shows it.
  Future<void> _addOnline(OnlineSubtitle sub) async {
    if (!_onlineAdded.add(sub.url)) return;
    setState(() {});
    try {
      await _player.command(['sub-add', sub.url, 'select', 'Online', sub.language]);
    } catch (_) {
      _onlineAdded.remove(sub.url);
      if (mounted) setState(() {});
      _toast("Couldn't load that subtitle.");
    }
  }

  void _openSubtitleSearch() {
    _hash ??= fetchOpenSubtitlesHash(_p);
    setState(() {
      _subtitleSearch = true;
      _showInfo = false;
      _showDelays = false;
    });
  }

  void _closeSubtitleSearch() {
    if (!mounted) return;
    setState(() => _subtitleSearch = false);
    _focus.requestFocus();
  }

  /// Loads a subtitle picked in the search: the Hub's after asking it for a
  /// link, the add-on's from its own. False (with a toast) when it failed.
  Future<bool> _loadChoice(SubtitleChoice c) async {
    var url = c.url;
    int? remaining;
    if (url == null) {
      try {
        final link = await context.read<HubSession>().downloadSubtitle(c.fileId!);
        url = link.url;
        remaining = link.remaining;
      } on HubException catch (e) {
        _toast(e.message);
        return false;
      }
    }
    if (!mounted) return false;
    final title = c.label.length > 60 ? '${c.label.substring(0, 57)}...' : c.label;
    try {
      await _player.command(['sub-add', url, 'select', title, c.language]);
    } catch (_) {
      _toast("Couldn't load that subtitle.");
      return false;
    }
    if (!mounted) return true;
    setState(() {
      _searchLoaded.add(c.key);
      if (c.url != null) _onlineAdded.add(c.url!);
    });
    final name = c.language.length == 2 ? languageName(c.language) : 'The';
    final left = remaining != null && remaining <= 5
        ? ' $remaining OpenSubtitles download${remaining == 1 ? '' : 's'} left today.'
        : '';
    toasts.success('$name subtitles loaded.$left', tag: 'player');
    return true;
  }

  /// A subtitle file from this computer.
  Future<void> _openSubtitleFile() async {
    final file = await FilePicker.pickFile(
      dialogTitle: 'Choose a subtitle file',
      type: FileType.custom,
      allowedExtensions: const ['srt', 'ass', 'ssa', 'vtt', 'sub', 'sup'],
    );
    final path = file?.path;
    if (path == null || !mounted) return;
    try {
      await _player.command(['sub-add', path, 'select', file!.name]);
    } catch (_) {
      _toast("Couldn't load that subtitle file.");
      return;
    }
    toasts.success('Loaded ${file.name}.', tag: 'player');
    _closeSubtitleSearch();
  }

  /// Attaches to the room once the file is open: shares it as host, or
  /// follows when it's the room's choice.
  void _syncRoom() {
    if (!mounted) return;
    final room = _watch.room;
    if (_attachedTo != null && (room == null || !identical(room, _attachedTo) || !room.inRoom)) {
      _attachedTo = null;
      setState(() {});
    }
    if (room == null || !room.inRoom || _attachedTo != null || _duration <= Duration.zero) return;
    if (room.isHost) {
      final shared = room.state.choice?.ref.url == _p.url;
      if (!shared) room.share(_p, durationMs: _duration.inMilliseconds, positionMs: _position.inMilliseconds);
      room.attach(_adapter, _p);
      _attachedTo = room;
    } else if (room.choice?.url == _p.url) {
      room.attach(_adapter, _p);
      _attachedTo = room;
    }
    setState(() {});
  }

  /// Picks audio and subtitles by the preferred languages, once, when the
  /// file's tracks are first known.
  void _chooseTracks() {
    if (_tracksChosen || (_tracks.audio.isEmpty && _tracks.subtitle.isEmpty)) return;
    _tracksChosen = true;
    // A choice made on the details page wins over the preferred languages.
    final pickedAudio = _p.audioTrack, pickedSub = _p.subtitleTrack;
    if (pickedAudio != null && pickedAudio <= _tracks.audio.length) {
      unawaited(_player.selectAudioTrack(_tracks.audio[pickedAudio - 1]));
    }
    if (pickedSub == 0) {
      unawaited(_player.selectSubtitleTrack(mpv.SubtitleTrack.off));
    } else if (pickedSub != null && pickedSub <= _tracks.subtitle.length) {
      unawaited(_player.selectSubtitleTrack(_tracks.subtitle[pickedSub - 1]));
    }
    if (pickedAudio != null || pickedSub != null) return;
    final audioId = chooseAudio([
      for (final t in _tracks.audio) TrackInfo(id: t.id, language: t.language, title: t.title),
    ], _settings.audioLanguages);
    final audio = _tracks.audio.where((t) => t.id == audioId).firstOrNull;
    if (audio != null) unawaited(_player.selectAudioTrack(audio));
    final audioLanguage = (audio ?? _selection.audio ?? _tracks.audio.firstOrNull)?.language;
    final subId = chooseSubtitle(
      [for (final t in _tracks.subtitle) TrackInfo(id: t.id, language: t.language, title: t.title, forced: t.isForced)],
      mode: _settings.subtitleMode,
      preferredSubtitles: _settings.subtitleLanguages,
      preferredAudio: _settings.audioLanguages,
      audioLanguage: audioLanguage,
    );
    if (subId == 'no') {
      unawaited(_player.selectSubtitleTrack(mpv.SubtitleTrack.off));
    } else if (subId != null) {
      final sub = _tracks.subtitle.where((t) => t.id == subId).firstOrNull;
      if (sub != null) unawaited(_player.selectSubtitleTrack(sub));
    }
    if (_settings.get(Settings.onlineSubtitles)) {
      _autoOnline = autoOnlineLanguage(
        [
          for (final t in _tracks.subtitle)
            TrackInfo(id: t.id, language: t.language, title: t.title, forced: t.isForced),
        ],
        _settings,
        audioLanguage: audioLanguage,
      );
      _maybeAutoOnline();
    }
  }

  /// Jumps to where the user stopped last time, unless the room decides.
  void _maybeResume() {
    if (_resumeChecked || _duration <= Duration.zero) return;
    _resumeChecked = true;
    final room = _watch.room;
    if (room != null && room.inRoom && !room.isHost) return;
    if (!_settings.get(Settings.resume)) return;
    final saved = _progress.of(_p.streamId);
    if (saved == null || !saved.resumable) return;
    final at = Duration(milliseconds: saved.positionMs);
    unawaited(_player.seek(at));
    if (!mounted) return;
    toasts.show('Resumed at ${_fmt(at)}', action: 'Start over', onAction: () => _seekTo(Duration.zero), tag: 'player');
  }

  Future<void> _saveProgress() async {
    if (_duration <= Duration.zero || _position <= Duration.zero) return;
    await _progress.save(
      WatchProgress(
        metaId: _p.meta.id,
        type: _p.meta.type,
        name: _p.meta.name,
        videoId: _p.video?.id,
        videoTitle: _p.video?.title,
        poster: _p.meta.poster,
        background: _p.meta.background,
        positionMs: _position.inMilliseconds,
        durationMs: _duration.inMilliseconds,
        updatedAt: DateTime.now(),
      ),
    );
  }

  double get _fraction => _duration <= Duration.zero ? 0 : _position.inMilliseconds / _duration.inMilliseconds;

  StremioVideo? get _nextEpisode => _p.video == null ? null : _p.meta.nextAfter(_p.video!.id);

  /// At the end: the next episode when that's on, otherwise back out. A
  /// guest in a party stays; the host's next pick comes through the room.
  Future<void> _onEnded() async {
    if (_endHandled) return;
    _endHandled = true;
    _position = _duration;
    unawaited(_scrobbler?.stopped(1));
    await _saveProgress();
    final room = _attachedTo;
    if (room != null && !room.isHost) return;
    final next = _nextEpisode;
    if (next != null && _settings.get(Settings.autoplayNext)) {
      await _playNext(next);
    } else if (room == null && mounted) {
      await Navigator.of(context).maybePop();
    }
  }

  /// Opens [next] in a new player, preferring a stream like this one.
  Future<void> _playNext(StremioVideo next) async {
    final catalog = context.read<HubSession>().catalog;
    if (catalog == null) return;
    try {
      final result = await catalog.streams(_p.meta.type, next.id);
      final group = _p.stream.bingeGroup;
      final stream =
          result.streams.where((s) => group != null && s.bingeGroup == group).firstOrNull ?? result.streams.firstOrNull;
      if (stream == null) {
        _toast("The next episode isn't available yet.");
        return;
      }
      if (!mounted) return;
      await Navigator.of(context).pushReplacement(
        MaterialPageRoute<void>(
          builder: (_) => PlayerScreen(
            playable: Playable(meta: _p.meta, video: next, stream: stream),
          ),
        ),
      );
    } catch (_) {
      _toast("Couldn't load the next episode.");
    }
  }

  /// Sets the volume; moving it up from silence unmutes. Keys and the
  /// scroll wheel show a toast, the slider shows its own level.
  void _setVolume(double v, {bool toast = true}) {
    final next = v.clamp(0, 100).roundToDouble();
    setState(() {
      if (_muted && next > 0 && next != _volume) _muted = false;
      _volume = next;
    });
    unawaited(_player.setVolume(_playedVolume));
    if (toast) _toast(_muted ? 'Muted' : 'Volume ${_volume.round()}%');
    _rememberVolume();
  }

  void _toggleMute({bool toast = true}) {
    setState(() {
      if (_muted || _volume == 0) {
        _muted = false;
        if (_volume == 0) _volume = 50;
      } else {
        _muted = true;
      }
    });
    unawaited(_player.setVolume(_playedVolume));
    if (toast) _toast(_muted ? 'Muted' : 'Volume ${_volume.round()}%');
  }

  /// Saves the level a moment after it stops changing, so the next video starts there.
  void _rememberVolume() {
    _volumeSave?.cancel();
    _volumeSave = Timer(const Duration(milliseconds: 600), _saveVolume);
  }

  void _saveVolume() {
    _volumeSave = null;
    unawaited(_settings.set(Settings.lastVolume, _volume.round()));
  }

  void _onScroll(PointerSignalEvent event) {
    if (event is! PointerScrollEvent || event.scrollDelta.dy == 0) return;
    _setVolume(_volume + (event.scrollDelta.dy < 0 ? 5 : -5));
    _bump();
  }

  /// The volume sent to the player: silent when muted, lowered while others talk.
  double get _playedVolume {
    if (_muted) return 0;
    final duck = _settings.get(Settings.duckMovie);
    return _ducked && duck > 0 ? _volume * (100 - duck) / 100 : _volume;
  }

  IconData get _volumeIcon => _muted || _volume == 0
      ? Icons.volume_off_rounded
      : _volume < 50
      ? Icons.volume_down_rounded
      : Icons.volume_up_rounded;

  /// Lowers the movie as soon as someone talks; brings it back after a
  /// short quiet, so it doesn't pump between words.
  void _duck() {
    if (!mounted || _settings.get(Settings.duckMovie) == 0) return;
    if (_watch.voice.othersSpeaking) {
      _unduck?.cancel();
      _unduck = null;
      if (!_ducked) {
        _ducked = true;
        unawaited(_player.setVolume(_playedVolume));
      }
    } else if (_ducked && _unduck == null) {
      _unduck = Timer(const Duration(milliseconds: 1200), () {
        _unduck = null;
        if (!mounted || _watch.voice.othersSpeaking) return;
        _ducked = false;
        unawaited(_player.setVolume(_playedVolume));
      });
    }
  }

  void _toast(String text) {
    if (!mounted) return;
    toasts.show(text, tag: 'player');
  }

  /// Opens the Sync panel, in the corner Media info uses.
  void _openDelays() {
    if (_subtitleSearch) _closeSubtitleSearch();
    setState(() {
      _showDelays = true;
      _showInfo = false;
    });
  }

  /// Z / X move the subtitles, Ctrl − / Ctrl + the sound (mpv's own keys);
  /// Esc closes the Sync panel. Returns whether [key] was one of those.
  bool _delayKey(LogicalKeyboardKey key) {
    final ctrl = HardwareKeyboard.instance.isControlPressed;
    final (DelayKind, int)? nudge = switch (key) {
      LogicalKeyboardKey.keyZ when !ctrl => (DelayKind.subtitles, -PlayerDelays.stepMs),
      LogicalKeyboardKey.keyX when !ctrl => (DelayKind.subtitles, PlayerDelays.stepMs),
      LogicalKeyboardKey.minus ||
      LogicalKeyboardKey.numpadSubtract when ctrl => (DelayKind.audio, -PlayerDelays.stepMs),
      LogicalKeyboardKey.equal || LogicalKeyboardKey.numpadAdd when ctrl => (DelayKind.audio, PlayerDelays.stepMs),
      _ => null,
    };
    if (nudge == null) {
      if (key != LogicalKeyboardKey.escape || !_showDelays) return false;
      setState(() => _showDelays = false);
      return true;
    }
    final (kind, by) = nudge;
    unawaited(
      _delays.nudge(kind, by).then((ms) {
        // The panel shows the value itself.
        if (!_showDelays) _toast('${kind == DelayKind.subtitles ? 'Subtitle' : 'Audio'} delay ${formatDelay(ms)}');
      }),
    );
    return true;
  }

  @override
  void dispose() {
    _hideTimer?.cancel();
    _delays.dispose();
    _saveTimer?.cancel();
    if (!_endHandled) {
      unawaited(_saveProgress());
      unawaited(_scrobbler?.stopped(_fraction));
    }
    _media.close();
    _watch.removeListener(_syncRoom);
    _watch.voice.removeListener(_duck);
    _unduck?.cancel();
    if (_volumeSave != null) {
      _volumeSave!.cancel();
      _saveVolume();
    }
    if (identical(_watch.playing, _p)) _watch.playing = null;
    _friends.playerClosed(_p);
    for (final s in _subs) {
      unawaited(s.cancel());
    }
    final room = _attachedTo;
    unawaited(() async {
      try {
        // Closing the player as a guest also leaves (and closes) the room.
        if (room != null) await room.detach(_adapter);
      } catch (_) {}
      await _player.dispose();
    }());
    if (_fullscreen) unawaited(_setFullscreen(false));
    _focus.dispose();
    super.dispose();
  }

  // --- Commands: through the room when in a party.

  void _togglePlay() {
    final room = _attachedTo;
    if (room != null) {
      if (!room.canControl) return _toast('Only the host can control playback.');
      _playing ? room.pause() : room.play();
    } else {
      unawaited(_player.playOrPause());
    }
    _bump();
  }

  void _seekTo(Duration to) {
    final clamped = to < Duration.zero ? Duration.zero : (_duration > Duration.zero && to > _duration ? _duration : to);
    final room = _attachedTo;
    if (room != null) {
      if (!room.canControl) return _toast('Only the host can control playback.');
      room.seek(clamped.inMilliseconds);
    } else {
      unawaited(_player.seek(clamped));
    }
    _bump();
  }

  void _seekBy(int seconds) => _seekTo(_position + Duration(seconds: seconds));

  /// Play or pause (not toggle), for the media overlay's own buttons.
  void _setPlaying(bool play) {
    if (play == _playing) return;
    final room = _attachedTo;
    if (room != null) {
      if (!room.canControl) return _toast('Only the host can control playback.');
      play ? room.play() : room.pause();
    } else {
      unawaited(play ? _player.play() : _player.pause());
    }
    _bump();
  }

  /// A guest in a party waits for the host's next pick.
  bool get _canPlayNext => _attachedTo == null || _attachedTo!.isHost;

  /// Keeps the OS media overlay (and media keys) in step with the player.
  void _reportMedia() {
    _media.setNextEnabled(_nextEpisode != null && _canPlayNext);
    _media.update(
      playing: _player.state.playing,
      buffering: _player.state.buffering,
      position: _player.state.position,
      speed: _player.state.rate,
    );
  }

  Future<void> _setFullscreen(bool on) async {
    if (!Platform.isWindows && !Platform.isLinux) {
      await SystemChrome.setEnabledSystemUIMode(on ? SystemUiMode.immersiveSticky : SystemUiMode.edgeToEdge);
    } else {
      try {
        await _window.invokeMethod('setFullScreen', {'isFullScreen': on});
      } on MissingPluginException {
        return;
      }
    }
    if (mounted) setState(() => _fullscreen = on);
  }

  // --- Controls visibility.

  void _bump() {
    if (!_controlsVisible) setState(() => _controlsVisible = true);
    _scheduleHide();
  }

  void _scheduleHide() {
    _hideTimer?.cancel();
    _hideTimer = Timer(Duration(seconds: _settings.get(Settings.hideAfter)), () {
      if (mounted && _playing && _dragging == null) setState(() => _controlsVisible = false);
    });
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) return KeyEventResult.ignored;
    final key = event.logicalKey;
    // The search panel takes typing; Esc closes it.
    if (_subtitleSearch) {
      if (key != LogicalKeyboardKey.escape) return KeyEventResult.ignored;
      _closeSubtitleSearch();
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.tab) {
      _bump();
      return KeyEventResult.ignored;
    }
    if (_delayKey(key)) {
      _bump();
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.space || key == LogicalKeyboardKey.keyK) {
      _togglePlay();
    } else if (key == LogicalKeyboardKey.arrowLeft || key == LogicalKeyboardKey.keyJ) {
      _seekBy(-_settings.get(Settings.seekBack));
    } else if (key == LogicalKeyboardKey.arrowRight || key == LogicalKeyboardKey.keyL) {
      _seekBy(_settings.get(Settings.seekForward));
    } else if (key == LogicalKeyboardKey.arrowUp) {
      _setVolume(_volume + 5);
    } else if (key == LogicalKeyboardKey.arrowDown) {
      _setVolume(_volume - 5);
    } else if (key == LogicalKeyboardKey.keyM) {
      _toggleMute();
    } else if (key == LogicalKeyboardKey.keyI) {
      setState(() => _showInfo = !_showInfo);
    } else if (key == LogicalKeyboardKey.keyN) {
      final next = _nextEpisode;
      if (next != null) unawaited(_playNext(next));
    } else if (key == LogicalKeyboardKey.keyF) {
      unawaited(_setFullscreen(!_fullscreen));
    } else if (key == LogicalKeyboardKey.escape) {
      if (_fullscreen) {
        unawaited(_setFullscreen(false));
      } else {
        Navigator.of(context).maybePop();
      }
    } else {
      return KeyEventResult.ignored;
    }
    _bump();
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final watch = context.watch<WatchTogether>();
    final room = watch.room;
    final mismatch = room?.state.mismatch;
    // The friends bubble shows and hides with the controls.
    final controls = _controlsVisible;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _friends.playerControlsShown(controls);
    });
    return Scaffold(
      // Transparent all the way down: on desktop the video is drawn on a
      // native layer under the Flutter surface.
      backgroundColor: Colors.transparent,
      body: Focus(
        focusNode: _focus,
        autofocus: true,
        onKeyEvent: _onKey,
        child: Listener(
          onPointerSignal: _onScroll,
          child: MouseRegion(
            cursor: _controlsVisible ? SystemMouseCursors.basic : SystemMouseCursors.none,
            onHover: (_) => _bump(),
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: () => _controlsVisible ? setState(() => _controlsVisible = false) : _bump(),
              onDoubleTap: _settings.get(Settings.doubleClickFullscreen) ? () => _setFullscreen(!_fullscreen) : null,
              child: Stack(
                fit: StackFit.expand,
                children: [
                  mpv.Video(player: _player, backgroundColor: Colors.transparent),
                  if (!_started || _error != null) const ColoredBox(color: Colors.black),
                  if (_buffering && _error == null) const Center(child: CircularProgressIndicator()),
                  if (_error != null) Center(child: _Bubble(text: _error!)),
                  if (mismatch != null)
                    Align(
                      alignment: Alignment.topCenter,
                      child: Padding(
                        padding: const EdgeInsets.only(top: 80),
                        child: _Bubble(
                          text:
                              "Your copy is ${(mismatch.deltaMs.abs() / 1000).round()} s ${mismatch.deltaMs > 0 ? 'longer' : 'shorter'} than the room's. Play it anyway?",
                          actions: [
                            TextButton(onPressed: room!.declineMismatch, child: const Text('No')),
                            FilledButton(onPressed: room.acceptMismatch, child: const Text('Play')),
                          ],
                        ),
                      ),
                    ),
                  if (_showInfo)
                    Positioned(
                      top: 72,
                      right: 16,
                      child: MediaInfoPanel(player: _player, onClose: () => setState(() => _showInfo = false)),
                    ),
                  if (_showDelays)
                    Positioned(
                      top: 72,
                      right: 16,
                      child: DelayPanel(delays: _delays, onClose: () => setState(() => _showDelays = false)),
                    ),
                  IgnorePointer(
                    ignoring: !controls,
                    child: ExcludeFocus(excluding: !controls, child: _controls(context, watch)),
                  ),
                  if (_showSkipIntro(room))
                    AnimatedPositioned(
                      duration: _motionDuration(context),
                      curve: Curves.easeOutCubic,
                      right: 24,
                      bottom: _controlsVisible ? 128 : 32,
                      child: FilledButton.icon(
                        onPressed: _skipIntro,
                        icon: const Icon(Icons.fast_forward_rounded),
                        label: const Text('Skip intro'),
                        style: FilledButton.styleFrom(
                          backgroundColor: Colors.black.withValues(alpha: 0.7),
                          foregroundColor: Colors.white,
                          side: const BorderSide(color: Colors.white54),
                          padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 14),
                        ),
                      ),
                    ),
                  if (_subtitleSearch)
                    Positioned(
                      top: 72,
                      right: 16,
                      bottom: 104,
                      child: Align(
                        alignment: Alignment.topRight,
                        child: SubtitleSearchPanel(
                          playable: _p,
                          addon: _online,
                          hash: _hash ?? Future.value(),
                          loaded: _searchLoaded,
                          onPick: _loadChoice,
                          onOpenFile: _openSubtitleFile,
                          onClose: _closeSubtitleSearch,
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  // Only animate the edge scrims. The video itself stays on the native surface.
  Widget _band({required bool top, required Widget child}) {
    final edge = top ? Alignment.topCenter : Alignment.bottomCenter;
    final duration = _motionDuration(context);
    return Align(
      alignment: edge,
      child: AnimatedSlide(
        offset: _controlsVisible ? Offset.zero : Offset(0, top ? -0.12 : 0.12),
        duration: duration,
        curve: Curves.easeOutCubic,
        child: AnimatedOpacity(
          opacity: _controlsVisible ? 1 : 0,
          duration: duration,
          curve: Curves.easeOut,
          child: DecoratedBox(
            decoration: BoxDecoration(
              gradient: LinearGradient(
                begin: edge,
                end: -edge,
                colors: const [Color(0xE006070D), Color(0x9906070D), Color(0x0006070D)],
                stops: const [0, 0.46, 1],
              ),
            ),
            child: SafeArea(top: top, bottom: !top, child: child),
          ),
        ),
      ),
    );
  }

  Widget _controls(BuildContext context, WatchTogether watch) {
    final room = watch.room;
    final size = MediaQuery.sizeOf(context);
    final compact = size.width < 720;
    final inset = compact ? 10.0 : 28.0;
    final fade = size.height < 300 ? 6.0 : 36.0;
    return Stack(
      children: [
        _band(
          top: true,
          child: Padding(
            padding: EdgeInsets.fromLTRB(inset, compact ? 6 : 14, inset, fade),
            child: Row(
              children: [
                IconButton(
                  tooltip: 'Back',
                  icon: const Icon(Icons.arrow_back_rounded, color: Colors.white),
                  onPressed: () => Navigator.of(context).maybePop(),
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    _p.title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.titleLarge?.copyWith(
                      color: Colors.white,
                      fontSize: compact ? 17 : 22,
                      shadows: const [Shadow(blurRadius: 10, color: Colors.black54)],
                    ),
                  ),
                ),
                if (room != null && room.inRoom) ...[
                  if (!compact)
                    Chip(
                      avatar: const Icon(Icons.groups_rounded, size: 18),
                      label: Text('${room.people.length} · ${room.code ?? ''}'),
                    ),
                  const VoiceButton(),
                ],
                IconButton(
                  tooltip: 'Watch together',
                  icon: const Icon(Icons.group_add_outlined, color: Colors.white),
                  onPressed: () => showWatchTogetherSheet(context),
                ),
              ],
            ),
          ),
        ),
        _band(
          top: false,
          child: Padding(
            padding: EdgeInsets.fromLTRB(inset, fade, inset, compact ? 8 : 16),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                _Timeline(
                  position: _position,
                  duration: _duration,
                  dragging: _dragging,
                  onDrag: (v) => setState(() => _dragging = v),
                  onSeek: (v) {
                    setState(() => _dragging = null);
                    _seekTo(Duration(milliseconds: v.round()));
                  },
                ),
                _actions(compact),
              ],
            ),
          ),
        ),
      ],
    );
  }

  Widget _actions(bool compact) {
    final transport = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (!compact && _nextEpisode != null) const SizedBox(width: 48),
        IconButton(
          tooltip: 'Back ${_settings.get(Settings.seekBack)} seconds',
          icon: Icon(_backIcon(_settings.get(Settings.seekBack)), color: Colors.white),
          onPressed: () => _seekBy(-_settings.get(Settings.seekBack)),
        ),
        Padding(
          padding: EdgeInsets.symmetric(horizontal: compact ? 0 : 10),
          child: IconButton.filled(
            tooltip: _playing ? 'Pause' : 'Play',
            style: IconButton.styleFrom(
              foregroundColor: const Color(0xFF10111B),
              backgroundColor: Colors.white,
              minimumSize: const Size.square(48),
            ),
            iconSize: 30,
            icon: AnimatedSwitcher(
              duration: _motionDuration(context),
              transitionBuilder: (child, a) => FadeTransition(
                opacity: a,
                child: ScaleTransition(scale: Tween(begin: 0.74, end: 1.0).animate(a), child: child),
              ),
              child: Icon(_playing ? Icons.pause_rounded : Icons.play_arrow_rounded, key: ValueKey(_playing)),
            ),
            onPressed: _togglePlay,
          ),
        ),
        IconButton(
          tooltip: 'Forward ${_settings.get(Settings.seekForward)} seconds',
          icon: Icon(_forwardIcon(_settings.get(Settings.seekForward)), color: Colors.white),
          onPressed: () => _seekBy(_settings.get(Settings.seekForward)),
        ),
        if (_nextEpisode != null)
          IconButton(
            tooltip: 'Next episode',
            icon: const Icon(Icons.skip_next_rounded, color: Colors.white),
            onPressed: () => _playNext(_nextEpisode!),
          ),
      ],
    );
    final options = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        _trackMenu(
          icon: Icons.audiotrack_outlined,
          tooltip: 'Audio',
          items: [
            for (final (i, t) in _tracks.audio.indexed)
              (
                label: TrackLabelBuilder.audioLabel(
                  title: t.title,
                  language: t.language,
                  codec: t.codec,
                  channels: t.channels,
                  index: i,
                ).primary,
                selected: _selection.audio?.id == t.id,
                onTap: () => _player.selectAudioTrack(t),
              ),
            (label: 'Audio delay…', selected: false, onTap: () async => _openDelays()),
          ],
        ),
        _trackMenu(
          icon: Icons.subtitles_outlined,
          tooltip: 'Subtitles',
          items: [
            (
              label: 'Off',
              selected: _selection.subtitle == null || _selection.subtitle?.id == 'no',
              onTap: () => _player.selectSubtitleTrack(mpv.SubtitleTrack.off),
            ),
            for (final (i, t) in _tracks.subtitle.indexed)
              (
                label: TrackLabelBuilder.subtitleLabel(
                  title: t.title,
                  language: t.language,
                  codec: t.codec,
                  forced: t.isForced,
                  index: i,
                ).primary,
                selected: _selection.subtitle?.id == t.id,
                onTap: () => _player.selectSubtitleTrack(t),
              ),
            for (final (i, sub) in _onlineChoices.indexed)
              (
                label: '${TrackLabelBuilder.subtitleLabel(language: sub.language, index: i).primary} · online',
                selected: false,
                onTap: () => _addOnline(sub),
              ),
            (label: 'Search subtitles…', selected: false, onTap: () async => _openSubtitleSearch()),
            (label: 'Subtitle delay…', selected: false, onTap: () async => _openDelays()),
          ],
        ),
        IconButton(
          tooltip: 'Media info',
          icon: Icon(_showInfo ? Icons.info : Icons.info_outline, color: Colors.white),
          onPressed: () => setState(() {
            _showInfo = !_showInfo;
            if (_showInfo) _showDelays = false;
          }),
        ),
        IconButton(
          tooltip: _fullscreen ? 'Exit full screen' : 'Full screen',
          icon: Icon(_fullscreen ? Icons.fullscreen_exit : Icons.fullscreen, color: Colors.white),
          onPressed: () => _setFullscreen(!_fullscreen),
        ),
      ],
    );
    final volume = _volumeControl(compact);
    if (compact) {
      return Row(
        children: [
          Expanded(
            child: FittedBox(
              fit: BoxFit.scaleDown,
              child: Row(mainAxisSize: MainAxisSize.min, children: [transport, volume, options]),
            ),
          ),
        ],
      );
    }
    return Row(
      children: [
        Expanded(
          child: Align(alignment: Alignment.centerLeft, child: volume),
        ),
        transport,
        Expanded(
          child: Align(alignment: Alignment.centerRight, child: options),
        ),
      ],
    );
  }

  Widget _volumeControl(bool compact) {
    final level = _muted ? 0.0 : _volume;
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        IconButton(
          tooltip: _muted || _volume == 0 ? 'Unmute (M)' : 'Mute (M)',
          icon: Icon(_volumeIcon, color: Colors.white),
          onPressed: () => _toggleMute(toast: false),
        ),
        SizedBox(
          width: compact ? 78 : 120,
          child: SliderTheme(
            data: SliderTheme.of(context).copyWith(
              activeTrackColor: Colors.white,
              trackShape: const RoundedRectSliderTrackShape(),
              trackHeight: 3,
              thumbShape: const RoundSliderThumbShape(enabledThumbRadius: 6),
              overlayShape: const RoundSliderOverlayShape(overlayRadius: 14),
              inactiveTrackColor: Colors.white24,
            ),
            child: Slider(
              value: level,
              max: 100,
              label: '${level.round()}%',
              semanticFormatterCallback: (v) => 'Volume ${v.round()}%',
              onChangeStart: (_) => _hideTimer?.cancel(),
              onChanged: (v) => _setVolume(v, toast: false),
              onChangeEnd: (_) => _scheduleHide(),
            ),
          ),
        ),
        if (!compact)
          SizedBox(
            width: 40,
            child: Text(
              '${level.round()}%',
              style: const TextStyle(color: Colors.white70, fontSize: 12, fontFeatures: [FontFeature.tabularFigures()]),
            ),
          ),
      ],
    );
  }

  /// Online subtitles the menu offers: a few in the preferred languages,
  /// minus the ones already loaded (those are listed with the file's tracks).
  List<OnlineSubtitle> get _onlineChoices => [
    for (final sub in pickOnlineSubtitles(_online ?? const [], onlineSubtitleLanguages(_settings)))
      if (!_onlineAdded.contains(sub.url)) sub,
  ];

  Widget _trackMenu({
    required IconData icon,
    required String tooltip,
    required List<({String label, bool selected, Future<void> Function() onTap})> items,
  }) {
    return PopupMenuButton<int>(
      tooltip: tooltip,
      enabled: items.isNotEmpty,
      icon: Icon(icon, color: Colors.white),
      onOpened: _hideTimer?.cancel,
      onCanceled: _scheduleHide,
      onSelected: (i) {
        unawaited(items[i].onTap());
        _scheduleHide();
      },
      itemBuilder: (_) => [
        for (final (i, item) in items.indexed)
          CheckedPopupMenuItem(value: i, checked: item.selected, child: Text(item.label)),
      ],
    );
  }
}

Duration _motionDuration(BuildContext context) =>
    MediaQuery.disableAnimationsOf(context) ? Duration.zero : const Duration(milliseconds: 180);

/// Hovering previews the time without seeking or rebuilding the player.
class _Timeline extends StatefulWidget {
  const _Timeline({
    required this.position,
    required this.duration,
    required this.dragging,
    required this.onDrag,
    required this.onSeek,
  });

  final Duration position;
  final Duration duration;
  final double? dragging;
  final ValueChanged<double> onDrag;
  final ValueChanged<double> onSeek;

  @override
  State<_Timeline> createState() => _TimelineState();
}

class _TimelineState extends State<_Timeline> {
  double? _hover;

  @override
  Widget build(BuildContext context) {
    final max = widget.duration.inMilliseconds.toDouble();
    final value = widget.dragging ?? widget.position.inMilliseconds.toDouble();
    final position = Duration(milliseconds: value.round());
    final duration = _motionDuration(context);
    const numbers = TextStyle(
      color: Colors.white,
      fontSize: 13,
      fontWeight: FontWeight.w600,
      fontFeatures: [FontFeature.tabularFigures()],
    );
    return Row(
      children: [
        Text(_fmt(position), style: numbers),
        Expanded(
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: SizedBox(
              height: 40,
              child: LayoutBuilder(
                builder: (context, box) {
                  final width = box.maxWidth;
                  final preview = max <= 0
                      ? null
                      : widget.dragging != null
                      ? (value / max).clamp(0.0, 1.0)
                      : _hover;
                  final rtl = Directionality.of(context) == TextDirection.rtl;
                  return MouseRegion(
                    onHover: (event) {
                      if (width <= 0 || max <= 0) return;
                      final fraction = (event.localPosition.dx / width).clamp(0.0, 1.0);
                      setState(() => _hover = rtl ? 1 - fraction : fraction);
                    },
                    onExit: (_) => setState(() => _hover = null),
                    child: Stack(
                      fit: StackFit.expand,
                      clipBehavior: Clip.none,
                      children: [
                        TweenAnimationBuilder<double>(
                          tween: Tween(end: preview == null ? 0.0 : 1.0),
                          duration: duration,
                          curve: Curves.easeOutCubic,
                          builder: (context, t, child) => SliderTheme(
                            data: SliderTheme.of(context).copyWith(
                              trackShape: const RoundedRectSliderTrackShape(),
                              trackHeight: 3 + 2 * t,
                              thumbShape: RoundSliderThumbShape(enabledThumbRadius: 4 + 3 * t),
                              overlayShape: const RoundSliderOverlayShape(overlayRadius: 14),
                              inactiveTrackColor: Colors.white30,
                            ),
                            child: child!,
                          ),
                          child: Slider(
                            padding: EdgeInsets.zero,
                            value: max <= 0 ? 0 : value.clamp(0, max).toDouble(),
                            max: max <= 0 ? 1 : max,
                            onChangeStart: widget.onDrag,
                            onChanged: max <= 0 ? null : widget.onDrag,
                            onChangeEnd: widget.onSeek,
                            semanticFormatterCallback: (v) => _fmt(Duration(milliseconds: v.round())),
                          ),
                        ),
                        if (preview != null && width > 92)
                          Positioned(
                            bottom: 36,
                            left: ((rtl ? 1 - preview : preview) * width - 44).clamp(0.0, width - 88),
                            width: 88,
                            child: IgnorePointer(
                              child: Center(
                                child: DecoratedBox(
                                  decoration: BoxDecoration(
                                    color: const Color(0xED10111B),
                                    borderRadius: BorderRadius.circular(8),
                                    border: Border.all(color: Colors.white24),
                                  ),
                                  child: Padding(
                                    padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
                                    child: Text(_fmt(Duration(milliseconds: (preview * max).round())), style: numbers),
                                  ),
                                ),
                              ),
                            ),
                          ),
                      ],
                    ),
                  );
                },
              ),
            ),
          ),
        ),
        Text(_fmt(widget.duration), style: numbers.copyWith(color: Colors.white70)),
      ],
    );
  }
}

IconData _backIcon(int s) => switch (s) {
  5 => Icons.replay_5,
  10 => Icons.replay_10,
  30 => Icons.replay_30,
  _ => Icons.replay,
};

IconData _forwardIcon(int s) => switch (s) {
  5 => Icons.forward_5,
  10 => Icons.forward_10,
  30 => Icons.forward_30,
  _ => Icons.fast_forward_rounded,
};

String _fmt(Duration d) {
  final h = d.inHours;
  final m = d.inMinutes.remainder(60).toString().padLeft(h > 0 ? 2 : 1, '0');
  final s = d.inSeconds.remainder(60).toString().padLeft(2, '0');
  return h > 0 ? '$h:$m:$s' : '$m:$s';
}

class _Bubble extends StatelessWidget {
  const _Bubble({required this.text, this.actions = const []});

  final String text;
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) {
    return Container(
      constraints: const BoxConstraints(maxWidth: 460),
      padding: const EdgeInsets.all(16),
      decoration: BoxDecoration(color: Colors.black.withValues(alpha: 0.75), borderRadius: BorderRadius.circular(12)),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(
            text,
            textAlign: TextAlign.center,
            style: const TextStyle(color: Colors.white),
          ),
          if (actions.isNotEmpty) ...[
            const SizedBox(height: 12),
            Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final a in actions) Padding(padding: const EdgeInsets.symmetric(horizontal: 4), child: a),
              ],
            ),
          ],
        ],
      ),
    );
  }
}
