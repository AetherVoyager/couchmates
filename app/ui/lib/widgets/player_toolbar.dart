import 'package:flutter/material.dart';

/// Keep transport and media tools together on desktop and split them on narrow windows.
class PlayerToolbar extends StatelessWidget {
  const PlayerToolbar({
    super.key,
    required this.transport,
    required this.tools,
    required this.volume,
    required this.finish,
  });

  final List<Widget> transport;
  final List<Widget> tools;
  final Widget volume;
  final DateTime? finish;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final width = constraints.maxWidth;
        final split = width < 712;
        final buttons = Row(mainAxisSize: MainAxisSize.min, children: transport);
        final actions = Row(mainAxisSize: MainAxisSize.min, children: tools);
        return IconButtonTheme(
          data: IconButtonThemeData(
            style: IconButton.styleFrom(
              foregroundColor: Colors.white,
              disabledForegroundColor: Colors.white38,
              hoverColor: Colors.white12,
              minimumSize: const Size.square(48),
            ),
          ),
          child: split
              ? Column(
                  children: [
                    FittedBox(fit: BoxFit.scaleDown, child: buttons),
                    FittedBox(
                      fit: BoxFit.scaleDown,
                      child: Row(mainAxisSize: MainAxisSize.min, children: [volume, const SizedBox(width: 8), actions]),
                    ),
                  ],
                )
              : Row(
                  children: [
                    buttons,
                    Expanded(
                      child: Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 12),
                        child: finish == null || width < 880
                            ? null
                            : Text(
                                'Ends at ${TimeOfDay.fromDateTime(finish!).format(context)}',
                                style: const TextStyle(fontSize: 13, color: Colors.white70),
                                maxLines: 1,
                                overflow: TextOverflow.fade,
                                softWrap: false,
                              ),
                      ),
                    ),
                    volume,
                    const SizedBox(width: 16),
                    actions,
                  ],
                ),
        );
      },
    );
  }
}
