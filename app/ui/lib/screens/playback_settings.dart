import 'package:couchmates_core/couchmates_core.dart';
import 'package:flutter/material.dart';
import 'package:provider/provider.dart';

import '../watch_together/watch_together.dart';
import '../widgets/player_menu.dart';
import 'settings/setting_tiles.dart';

enum PlaybackAction { sync, info }

class PlaybackSettings extends StatelessWidget {
  const PlaybackSettings({super.key, required this.rate, required this.onRate, required this.onSize});

  final double rate;
  final ValueChanged<double> onRate;
  final ValueChanged<int> onSize;

  @override
  Widget build(BuildContext context) {
    final party = context.watch<WatchTogether>().room?.inRoom == true;
    final size = context.watch<AppSettings>().get(Settings.subtitleSize);
    return PlayerMenu(
      title: 'Playback settings',
      rows: [
        if (party)
          const ListTile(
            leading: Icon(Icons.speed_rounded),
            title: Text('Playback speed'),
            subtitle: Text('Synced with the watch party'),
            enabled: false,
          )
        else
          _Choice<double>(
            icon: Icons.speed_rounded,
            title: 'Playback speed',
            value: rate,
            choices: const [.5, .75, 1, 1.25, 1.5, 1.75, 2],
            label: (v) => v == 1 ? 'Normal' : '$v×',
            onChanged: onRate,
          ),
        _Choice<int>(
          icon: Icons.format_size_rounded,
          title: 'Subtitle size',
          value: size,
          choices: Settings.subtitleSize.choices!,
          label: (v) => '$v%',
          onChanged: onSize,
        ),
        ListTile(
          leading: const Icon(Icons.sync_rounded),
          title: const Text('Audio and subtitle sync'),
          trailing: const Icon(Icons.chevron_right_rounded),
          onTap: () => Navigator.pop(context, PlaybackAction.sync),
        ),
        const SwitchSetting(setting: Settings.autoplayNext, title: 'Play the next episode'),
        const SwitchSetting(setting: Settings.rememberVolume, title: 'Remember volume'),
        const SwitchSetting(
          setting: Settings.smoothMotion,
          title: 'Smooth motion',
          subtitle: 'Applies to the next video',
        ),
        ListTile(
          leading: const Icon(Icons.info_outline_rounded),
          title: const Text('Media info'),
          trailing: const Icon(Icons.chevron_right_rounded),
          onTap: () => Navigator.pop(context, PlaybackAction.info),
        ),
      ],
    );
  }
}

class _Choice<T> extends StatelessWidget {
  const _Choice({
    required this.icon,
    required this.title,
    required this.value,
    required this.choices,
    required this.label,
    required this.onChanged,
  });

  final IconData icon;
  final String title;
  final T value;
  final List<T> choices;
  final String Function(T) label;
  final ValueChanged<T> onChanged;

  @override
  Widget build(BuildContext context) {
    return PopupMenuButton<T>(
      tooltip: title,
      initialValue: value,
      onSelected: onChanged,
      itemBuilder: (_) => [
        for (final option in choices)
          CheckedPopupMenuItem(value: option, checked: option == value, child: Text(label(option))),
      ],
      child: ListTile(
        leading: Icon(icon),
        title: Text(title),
        trailing: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(label(value), style: TextStyle(color: Theme.of(context).colorScheme.primary)),
            const Icon(Icons.arrow_drop_down_rounded),
          ],
        ),
      ),
    );
  }
}
