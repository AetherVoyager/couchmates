import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import 'net_image.dart';

final _seen = <String, Color?>{};

/// The colour that stands out in a picture: an average of its pixels, weighted
/// towards the vivid ones, so a blue sky wins over grey shadows. Null when
/// there's no picture or it can't be read. Results are remembered per URL.
Future<Color?> artColor(String? url) async {
  if (url == null || !(url.startsWith('http://') || url.startsWith('https://'))) return null;
  if (_seen.containsKey(url)) return _seen[url];
  Color? color;
  try {
    final image = await _load(ResizeImage(artProvider(url), width: 48, height: 27, policy: ResizeImagePolicy.fit));
    final data = await image.toByteData(format: ui.ImageByteFormat.rawRgba);
    image.dispose();
    if (data != null) color = _weighted(data);
  } catch (_) {
    color = null;
  }
  return _seen[url] = color;
}

Future<ui.Image> _load(ImageProvider provider) {
  final done = Completer<ui.Image>();
  final stream = provider.resolve(ImageConfiguration.empty);
  late final ImageStreamListener listener;
  listener = ImageStreamListener(
    (info, _) {
      stream.removeListener(listener);
      if (!done.isCompleted) done.complete(info.image.clone());
      info.dispose();
    },
    onError: (e, s) {
      stream.removeListener(listener);
      if (!done.isCompleted) done.completeError(e, s);
    },
  );
  stream.addListener(listener);
  return done.future.timeout(const Duration(seconds: 20));
}

Color? _weighted(ByteData data) {
  double r = 0, g = 0, b = 0, total = 0;
  for (var i = 0; i + 3 < data.lengthInBytes; i += 4) {
    final pr = data.getUint8(i) / 255, pg = data.getUint8(i + 1) / 255, pb = data.getUint8(i + 2) / 255;
    final hi = [pr, pg, pb].reduce((a, c) => a > c ? a : c);
    final lo = [pr, pg, pb].reduce((a, c) => a < c ? a : c);
    final sat = hi == 0 ? 0.0 : (hi - lo) / hi;
    // Vivid and reasonably bright pixels count most; near-black and grey count little.
    final w = 0.05 + sat * sat * hi;
    r += pr * w;
    g += pg * w;
    b += pb * w;
    total += w;
  }
  if (total == 0) return null;
  return Color.from(alpha: 1, red: r / total, green: g / total, blue: b / total);
}

/// A dark page colour from artwork: its hue, kept muted, at a low lightness,
/// so white text stays easy to read on it.
Color pageTintFrom(Color art) {
  final hsl = HSLColor.fromColor(art);
  return hsl.withSaturation((hsl.saturation * 0.75).clamp(0.0, 0.55)).withLightness(0.095).toColor();
}

/// The current page colour, set by the home hero from its artwork. Pages that
/// blend artwork into the background read it; null means the theme's own.
class PageTint extends InheritedNotifier<ValueNotifier<Color?>> {
  const PageTint({super.key, required ValueNotifier<Color?> super.notifier, required super.child});

  static Color? of(BuildContext context) => context.dependOnInheritedWidgetOfExactType<PageTint>()?.notifier?.value;

  static ValueNotifier<Color?>? notifierOf(BuildContext context) =>
      context.getInheritedWidgetOfExactType<PageTint>()?.notifier;
}
