import 'package:flutter/material.dart';

/// The Couchmates mark: a flat sofa seen from the front, holding a play button.
/// Drawn in one colour (the accent by default) so it follows the chosen accent.
/// The same shapes live in tool/make_logo.py and hub/ui/src/layout.rs.
class CouchMark extends StatelessWidget {
  const CouchMark({super.key, required this.size, this.color, this.semanticLabel = 'Couchmates'});

  final double size;
  final Color? color;
  final String? semanticLabel;

  @override
  Widget build(BuildContext context) => Semantics(
    label: semanticLabel,
    image: true,
    child: CustomPaint(size: Size.square(size), painter: _CouchPainter(color ?? Theme.of(context).colorScheme.primary)),
  );
}

class _CouchPainter extends CustomPainter {
  _CouchPainter(this.color);

  final Color color;

  // (x0, y0, x1, y1, radius) on a 100-unit square.
  static const _boxes = [
    [8.0, 34.0, 22.0, 74.0, 3.0], // left arm
    [78.0, 34.0, 92.0, 74.0, 3.0], // right arm
    [8.0, 60.0, 92.0, 74.0, 3.0], // seat
    [15.0, 70.0, 23.0, 82.0, 1.0], // legs
    [77.0, 70.0, 85.0, 82.0, 1.0],
  ];

  @override
  void paint(Canvas canvas, Size size) {
    final k = size.shortestSide / 100;
    final path = Path();
    for (final b in _boxes) {
      path.addRRect(RRect.fromLTRBR(b[0] * k, b[1] * k, b[2] * k, b[3] * k, Radius.circular(b[4] * k)));
    }
    path
      ..moveTo(40 * k, 20 * k)
      ..lineTo(40 * k, 50 * k)
      ..lineTo(66 * k, 35 * k)
      ..close();
    canvas.drawPath(path, Paint()..color = color);
  }

  @override
  bool shouldRepaint(_CouchPainter old) => old.color != color;
}
