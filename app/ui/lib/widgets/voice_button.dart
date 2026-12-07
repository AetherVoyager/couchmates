import 'package:couchmates_core/couchmates_core.dart';
import 'package:flutter/material.dart';
import 'package:provider/provider.dart';

import '../watch_together/push_to_talk.dart';
import '../watch_together/watch_together.dart';

/// The mic: mutes and unmutes in voice chat, or joins it when not in. With
/// push-to-talk on, holding it talks.
class VoiceButton extends StatelessWidget {
  const VoiceButton({super.key});

  @override
  Widget build(BuildContext context) {
    final voice = context.watch<WatchTogether>().voice;
    final pttKey = pushToTalkKeyLabel(context.select<AppSettings, int>((s) => s.get(Settings.pushToTalkKey)));
    if (!voice.available || voice.room == null) return const SizedBox.shrink();
    return switch (voice.status) {
      VoiceStatus.connecting => const Padding(
        padding: EdgeInsets.all(12),
        child: SizedBox.square(dimension: 20, child: CircularProgressIndicator(strokeWidth: 2)),
      ),
      VoiceStatus.connected when voice.pushToTalk => Listener(
        onPointerDown: (_) => voice.talk(true),
        onPointerUp: (_) => voice.talk(false),
        onPointerCancel: (_) => voice.talk(false),
        child: IconButton.filledTonal(
          tooltip: voice.micError ?? 'Hold to talk, or hold $pttKey',
          isSelected: voice.micEnabled,
          icon: Icon(Icons.mic_off, color: voice.micError != null ? Colors.orange : null),
          selectedIcon: const Icon(Icons.mic),
          onPressed: () {},
        ),
      ),
      VoiceStatus.connected => IconButton.filledTonal(
        tooltip: voice.micError ?? (voice.micEnabled ? 'Mute' : 'Unmute'),
        isSelected: voice.micEnabled,
        icon: Icon(Icons.mic_off, color: voice.micError != null ? Colors.orange : null),
        selectedIcon: const Icon(Icons.mic),
        onPressed: () => voice.setMic(!voice.micEnabled),
      ),
      VoiceStatus.off || VoiceStatus.failed => IconButton(
        tooltip: voice.error ?? 'Join voice chat',
        icon: Icon(Icons.headset_mic_outlined, color: voice.status == VoiceStatus.failed ? Colors.orange : null),
        onPressed: voice.join,
      ),
    };
  }
}
