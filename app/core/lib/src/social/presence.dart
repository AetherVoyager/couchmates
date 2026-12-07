import 'dart:async';
import 'dart:math';

import 'package:flutter/foundation.dart';

import '../hub/api.dart';
import '../hub/hub_client.dart';

/// Who else is watching what, and requests to join.
///
/// While [start]ed, posts this device's presence every [interval] (and right
/// away when [setWatching] changes it), and keeps [activity] from the answer.
/// One call does both jobs, so the bubble costs one request per interval.
/// The Hub also pushes an `activity` event over the chat socket when
/// something friends see or a join request changes; [nudge] posts at once
/// then, so the interval only keeps this device online.
class Presence extends ChangeNotifier {
  Presence({
    required HubClient? Function() hub,
    this.interval = const Duration(seconds: 20),
    this.nudgeSpread = const Duration(milliseconds: 750),
  }) : _hub = hub;

  final HubClient? Function() _hub;
  final Duration interval;

  /// A [nudge] waits up to this long, so every app the Hub nudged together
  /// doesn't ask in the same instant.
  final Duration nudgeSpread;

  Activity _activity = Activity.empty;
  Activity get activity => _activity;

  /// The Hub has answered at least once.
  bool get loaded => _loaded;
  bool _loaded = false;

  /// The last poll failed (the list may be out of date).
  bool get offline => _offline;
  bool _offline = false;

  NowWatching? _watching;
  NowWatching? get watching => _watching;

  /// Where the player is now, read at each report while something plays.
  PlaybackInfo? Function()? playback;

  /// When false, what plays is sent marked private: friends don't see it,
  /// only the admin's Tracearr does.
  bool get share => _share;
  bool _share = true;
  set share(bool value) {
    if (value == _share) return;
    _share = value;
    unawaited(poke());
  }

  final _accepted = StreamController<JoinRequest>.broadcast();
  final _asked = StreamController<JoinRequest>.broadcast();
  final _declined = StreamController<JoinRequest>.broadcast();
  final Set<String> _seen = {};

  /// Fires once for each of this user's requests the other person accepted,
  /// with the room to join.
  Stream<JoinRequest> get accepted => _accepted.stream;

  /// Fires once for each new request to join this user.
  Stream<JoinRequest> get asked => _asked.stream;

  /// Fires once for each of this user's requests that was declined.
  Stream<JoinRequest> get declined => _declined.stream;

  List<FriendActivity> get friends => _activity.friends;
  int get watchingCount => friends.where((f) => f.watching != null).length;

  /// Requests to join this user, waiting for an answer.
  List<JoinRequest> get incoming => [
    for (final r in _activity.requests)
      if (r.incoming && r.pending) r,
  ];

  /// This user's latest request to [userId], if it's still listed.
  JoinRequest? requestTo(String userId) =>
      _activity.requests.where((r) => !r.incoming && r.person.id == userId).firstOrNull;

  Timer? _timer;
  bool get running => _timer != null;

  void start() {
    if (_timer != null) return;
    _timer = Timer.periodic(interval, (_) => unawaited(poke()));
    unawaited(poke());
  }

  void stop() {
    _timer?.cancel();
    _timer = null;
    _nudge?.cancel();
    _nudge = null;
  }

  Timer? _nudge;
  final _random = Random();

  /// The Hub says something changed: posts soon (within [nudgeSpread]), once
  /// however many nudges arrive meanwhile. Ignored while not [running].
  void nudge() {
    if (!running || _nudge != null) return;
    final wait = Duration(microseconds: (nudgeSpread.inMicroseconds * _random.nextDouble()).round());
    _nudge = Timer(wait, () {
      _nudge = null;
      if (running) unawaited(poke());
    });
  }

  /// What this device plays now; null when nothing does.
  void setWatching(NowWatching? watching) {
    if (watching == _watching) return;
    _watching = watching;
    if (running) unawaited(poke());
  }

  Future<void>? _inFlight;
  bool _again = false;

  /// Posts presence now. Never throws; [offline] says whether it worked.
  Future<void> poke() async {
    if (_inFlight != null) {
      _again = true;
      return _inFlight;
    }
    final done = _inFlight = _send();
    try {
      await done;
    } finally {
      _inFlight = null;
    }
    if (_again) {
      _again = false;
      await poke();
    }
  }

  Future<void> _send() async {
    final hub = _hub();
    if (hub == null) return;
    try {
      _apply(await hub.presence(_watching?.sent(playback: playback?.call(), private: !_share)));
      _offline = false;
    } catch (_) {
      // A Hub error, or an answer that doesn't parse: either way the list
      // may be out of date, and the next tick tries again.
      _offline = true;
      notifyListeners();
    }
  }

  /// Tells the Hub this device is going away (the app is closing), so
  /// friends see it offline and not watching at once instead of a minute and
  /// a half later. Stops reporting. Never throws, and gives up after [timeout].
  Future<void> leave({Duration timeout = const Duration(seconds: 2)}) async {
    stop();
    _watching = null;
    final hub = _hub();
    if (hub == null) return;
    try {
      // A report already on its way mustn't land after this and bring the
      // device back online.
      await _inFlight?.timeout(timeout);
    } catch (_) {}
    try {
      await hub.presence(null, leaving: true).timeout(timeout);
    } catch (_) {}
  }

  /// Asks [userId] to let this user join. Throws [HubException].
  Future<void> ask(String userId) async => _apply(await _require().askToJoin(userId));

  /// Lets the requester in to [room], or declines. Throws [HubException].
  Future<void> answer(JoinRequest request, {required bool accept, String? room}) async =>
      _apply(await _require().answerJoinRequest(request.id, accept: accept, room: room));

  /// Withdraws or clears a request. Throws [HubException].
  Future<void> cancel(JoinRequest request) async => _apply(await _require().cancelJoinRequest(request.id));

  HubClient _require() {
    final hub = _hub();
    if (hub == null) throw const HubException('Sign in first.');
    return hub;
  }

  void _apply(Activity activity) {
    _activity = activity;
    _loaded = true;
    for (final r in activity.requests) {
      final key = '${r.id}:${r.status}';
      if (!_seen.add(key)) continue;
      if (r.incoming && r.pending) _asked.add(r);
      if (!r.incoming && r.accepted && r.room != null) _accepted.add(r);
      if (!r.incoming && r.declined) _declined.add(r);
    }
    notifyListeners();
  }

  /// Forgets everything, such as after signing out.
  void clear() {
    _activity = Activity.empty;
    _loaded = false;
    _seen.clear();
    notifyListeners();
  }

  @override
  void dispose() {
    stop();
    _accepted.close();
    _asked.close();
    _declined.close();
    super.dispose();
  }
}
