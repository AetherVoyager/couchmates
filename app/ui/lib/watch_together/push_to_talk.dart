import 'dart:async';

import 'package:couchmates_core/couchmates_core.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:provider/provider.dart';

import 'watch_together.dart';

/// The name of a push-to-talk key, for Settings and tooltips.
String pushToTalkKeyLabel(int keyId) {
  final key = LogicalKeyboardKey.findKeyByKeyId(keyId);
  if (key == null) return 'Key $keyId';
  if (key == LogicalKeyboardKey.space) return 'Space';
  final label = key.keyLabel.trim();
  if (label.isNotEmpty) return label.length == 1 ? label.toUpperCase() : label;
  return key.debugName ?? 'Key $keyId';
}

/// Keys the player or the app already use, so they can't be push-to-talk.
final Set<LogicalKeyboardKey> reservedKeys = {
  LogicalKeyboardKey.space,
  LogicalKeyboardKey.escape,
  LogicalKeyboardKey.enter,
  LogicalKeyboardKey.numpadEnter,
  LogicalKeyboardKey.tab,
  LogicalKeyboardKey.arrowLeft,
  LogicalKeyboardKey.arrowRight,
  LogicalKeyboardKey.arrowUp,
  LogicalKeyboardKey.arrowDown,
  LogicalKeyboardKey.keyK,
  LogicalKeyboardKey.keyJ,
  LogicalKeyboardKey.keyL,
  LogicalKeyboardKey.keyM,
  LogicalKeyboardKey.keyI,
  LogicalKeyboardKey.keyN,
  LogicalKeyboardKey.keyF,
};

/// While push-to-talk is on and the user is in voice, holding the chosen
/// key anywhere in the app opens the mic. Typing in a text field doesn't.
/// Letting go, or the window losing focus, closes it again.
class PushToTalkKeys extends StatefulWidget {
  const PushToTalkKeys({super.key, required this.child});

  final Widget child;

  @override
  State<PushToTalkKeys> createState() => _PushToTalkKeysState();
}

class _PushToTalkKeysState extends State<PushToTalkKeys> with WidgetsBindingObserver {
  late final VoiceChat _voice = context.read<WatchTogether>().voice;
  late final AppSettings _settings = context.read<AppSettings>();
  bool _held = false;

  @override
  void initState() {
    super.initState();
    HardwareKeyboard.instance.addHandler(_onKey);
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    HardwareKeyboard.instance.removeHandler(_onKey);
    WidgetsBinding.instance.removeObserver(this);
    _release();
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    // The key-up may never arrive once the window loses focus.
    if (state != AppLifecycleState.resumed) _release();
  }

  void _release() {
    if (!_held) return;
    _held = false;
    unawaited(_voice.talk(false));
  }

  bool _onKey(KeyEvent event) {
    if (event.logicalKey.keyId != _settings.get(Settings.pushToTalkKey)) return false;
    if (event is KeyUpEvent) {
      if (!_held) return false;
      _release();
      return true;
    }
    if (event is KeyRepeatEvent) return _held;
    if (!_voice.pushToTalk || !_voice.connected || _typing()) return false;
    _held = true;
    unawaited(_voice.talk(true));
    return true;
  }

  /// A text field has focus, so the key is typing, not talking.
  static bool _typing() {
    final context = FocusManager.instance.primaryFocus?.context;
    if (context == null) return false;
    return context.widget is EditableText || context.findAncestorStateOfType<EditableTextState>() != null;
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// Asks for a new push-to-talk key; null when cancelled.
Future<int?> pickPushToTalkKey(BuildContext context) =>
    showDialog<int>(context: context, builder: (_) => const _KeyPicker());

class _KeyPicker extends StatefulWidget {
  const _KeyPicker();

  @override
  State<_KeyPicker> createState() => _KeyPickerState();
}

class _KeyPickerState extends State<_KeyPicker> {
  String? _problem;

  @override
  void initState() {
    super.initState();
    HardwareKeyboard.instance.addHandler(_onKey);
  }

  @override
  void dispose() {
    HardwareKeyboard.instance.removeHandler(_onKey);
    super.dispose();
  }

  bool _onKey(KeyEvent event) {
    final key = event.logicalKey;
    // Esc is left to the dialog, which closes on it.
    if (key == LogicalKeyboardKey.escape) return false;
    if (event is! KeyDownEvent) return true;
    if (reservedKeys.contains(key)) {
      setState(() => _problem = '${pushToTalkKeyLabel(key.keyId)} is a player key. Pick another.');
    } else {
      Navigator.of(context).pop(key.keyId);
    }
    return true;
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('Push-to-talk key'),
    content: Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const Text('Press the key you want to hold while talking. Esc cancels.'),
        if (_problem != null) ...[
          const SizedBox(height: 12),
          Text(_problem!, style: TextStyle(color: Theme.of(context).colorScheme.error)),
        ],
      ],
    ),
    actions: [TextButton(onPressed: () => Navigator.of(context).pop(), child: const Text('Cancel'))],
  );
}
