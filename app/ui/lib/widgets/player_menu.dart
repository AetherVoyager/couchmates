import 'package:flutter/material.dart';

import '../theme.dart';

/// A scrollable player menu with a fixed header and distinct rows.
class PlayerMenu extends StatelessWidget {
  const PlayerMenu({super.key, required this.title, required this.rows});

  final String title;
  final List<Widget> rows;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Dialog(
      alignment: Alignment.bottomRight,
      insetPadding: const EdgeInsets.fromLTRB(16, 16, 24, 72),
      clipBehavior: Clip.antiAlias,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(18),
        side: BorderSide(color: theme.dividerColor),
      ),
      child: SizedBox(
        width: 384,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(20, 8, 8, 8),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      title,
                      style: const TextStyle(fontFamily: displayFont, fontSize: 20, fontWeight: FontWeight.bold),
                    ),
                  ),
                  IconButton(
                    tooltip: 'Close',
                    icon: const Icon(Icons.close_rounded),
                    onPressed: Navigator.of(context).pop,
                  ),
                ],
              ),
            ),
            const Divider(height: 1),
            Flexible(
              child: ListView.separated(
                shrinkWrap: true,
                padding: const EdgeInsets.symmetric(vertical: 4),
                itemCount: rows.length,
                separatorBuilder: (_, _) =>
                    Divider(height: 1, indent: 16, endIndent: 16, color: theme.colorScheme.outlineVariant),
                itemBuilder: (_, i) => rows[i],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
