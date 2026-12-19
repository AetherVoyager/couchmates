import 'dart:async';

import 'package:couchmates_core/couchmates_core.dart';
import 'package:flutter/material.dart';
import 'package:provider/provider.dart';

import '../screens/details_screen.dart';
import '../screens/media_tracks.dart';

import 'net_image.dart';

export 'net_image.dart';

/// Poster width for the Appearance setting.
double posterWidthOf(BuildContext context) => switch (context.watch<AppSettings>().posterSize) {
  PosterSize.small => 120,
  PosterSize.medium => 150,
  PosterSize.large => 190,
};
const posterAspect = 2 / 3;

void openDetails(BuildContext context, StremioMeta meta) =>
    Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => DetailsScreen(item: meta)));

/// Grows a little under the mouse or keyboard focus, like a streaming app's
/// tiles.
class HoverZoom extends StatefulWidget {
  const HoverZoom({
    super.key,
    required this.builder,
    required this.onTap,
    this.tooltip,
    this.scale = 1.035,
    this.onDwell,
  });

  final Widget Function(BuildContext context, bool hovered) builder;
  final VoidCallback onTap;

  /// Called once the pointer has rested on it for a moment.
  final VoidCallback? onDwell;
  final String? tooltip;
  final double scale;

  @override
  State<HoverZoom> createState() => _HoverZoomState();
}

class _HoverZoomState extends State<HoverZoom> {
  bool _hover = false;
  bool _focus = false;
  bool _pressed = false;
  Timer? _dwell;

  bool get _active => _hover || _focus;

  void _update({bool? hover, bool? focus}) {
    final wasActive = _active;
    setState(() {
      _hover = hover ?? _hover;
      _focus = focus ?? _focus;
    });
    if (wasActive == _active) return;
    _dwell?.cancel();
    if (_active && widget.onDwell != null) {
      _dwell = Timer(const Duration(milliseconds: 350), () => widget.onDwell?.call());
    }
  }

  @override
  void dispose() {
    _dwell?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final still = MediaQuery.disableAnimationsOf(context);
    final scale = _pressed ? 0.98 : (_active ? widget.scale : 1.0);
    Widget child = InkWell(
      onTap: widget.onTap,
      onHover: (value) => _update(hover: value),
      onFocusChange: (value) => _update(focus: value),
      onHighlightChanged: (value) => setState(() => _pressed = value),
      borderRadius: _corners,
      overlayColor: const WidgetStatePropertyAll(Colors.transparent),
      child: AnimatedScale(
        scale: still ? 1 : scale,
        duration: still ? Duration.zero : Duration(milliseconds: _pressed ? 85 : 210),
        curve: Curves.easeOutCubic,
        child: widget.builder(context, _active || _pressed),
      ),
    );
    if (widget.tooltip != null) child = Tooltip(message: widget.tooltip!, child: child);
    return child;
  }
}

const _corners = BorderRadius.all(Radius.circular(10));

/// The image drifts a little farther than the frame. Badges, captions and
/// progress stay anchored, and keyboard users get the same highlight.
class _Artwork extends StatelessWidget {
  const _Artwork({required this.meta, required this.active, this.wide = false, this.progress, this.badge, this.footer});

  final StremioMeta meta;
  final bool active;
  final bool wide;
  final double? progress;
  final Widget? badge;
  final Widget? footer;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final still = MediaQuery.disableAnimationsOf(context);
    final duration = still ? Duration.zero : const Duration(milliseconds: 200);
    final url = wide ? meta.background ?? meta.poster : meta.poster;
    return AspectRatio(
      aspectRatio: wide ? 16 / 9 : posterAspect,
      child: AnimatedContainer(
        duration: duration,
        curve: Curves.easeOutCubic,
        decoration: BoxDecoration(
          borderRadius: _corners,
          boxShadow: active ? const [BoxShadow(color: Colors.black54, blurRadius: 16, offset: Offset(0, 6))] : null,
        ),
        foregroundDecoration: BoxDecoration(
          borderRadius: _corners,
          border: Border.all(color: active ? theme.colorScheme.primary : Colors.white12, width: active ? 2 : 1),
        ),
        child: ClipRRect(
          borderRadius: _corners,
          child: Stack(
            fit: StackFit.expand,
            children: [
              AnimatedScale(
                scale: active && !still ? 1.045 : 1,
                duration: still ? Duration.zero : const Duration(milliseconds: 400),
                curve: Curves.easeOutCubic,
                child: NetImage(
                  url,
                  alignment: wide ? Alignment.topCenter : Alignment.center,
                  fallback: CustomPaint(
                    painter: _Horizon(meta.id),
                    child: wide
                        ? null
                        : Center(
                            child: Padding(
                              padding: const EdgeInsets.symmetric(horizontal: 12),
                              child: Text(
                                meta.name,
                                textAlign: TextAlign.center,
                                maxLines: 3,
                                overflow: TextOverflow.ellipsis,
                                style: theme.textTheme.titleLarge?.copyWith(
                                  color: Colors.white,
                                  fontSize: 18,
                                  height: 1.08,
                                  shadows: const [Shadow(color: Colors.black87, blurRadius: 10)],
                                ),
                              ),
                            ),
                          ),
                  ),
                ),
              ),
              if (wide)
                const DecoratedBox(
                  decoration: BoxDecoration(
                    gradient: LinearGradient(
                      begin: Alignment.topCenter,
                      end: Alignment.bottomCenter,
                      stops: [0.4, 1],
                      colors: [Colors.transparent, Colors.black87],
                    ),
                  ),
                ),
              if (badge != null) Positioned(left: 6, top: 6, child: badge!),
              if (footer != null) Positioned(left: 6, right: 6, bottom: 6, child: footer!),
              if (wide)
                Positioned(
                  left: 12,
                  right: 12,
                  bottom: 14,
                  child: Text(
                    meta.name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.titleMedium?.copyWith(color: Colors.white),
                  ),
                ),
              if (footer == null)
                Align(
                  alignment: wide ? Alignment.center : const Alignment(0.82, 0.87),
                  child: AnimatedOpacity(
                    opacity: active ? 1 : 0,
                    duration: duration,
                    child: AnimatedSlide(
                      offset: active ? Offset.zero : const Offset(0, 0.18),
                      curve: Curves.easeOutCubic,
                      duration: duration,
                      child: DecoratedBox(
                        decoration: BoxDecoration(
                          shape: BoxShape.circle,
                          color: Colors.black54,
                          border: Border.all(color: Colors.white54),
                        ),
                        child: Padding(
                          padding: const EdgeInsets.all(6),
                          child: Icon(
                            wide ? Icons.play_arrow_rounded : Icons.arrow_outward_rounded,
                            size: wide ? 30 : 17,
                            color: Colors.white,
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              if (progress != null)
                Align(
                  alignment: Alignment.bottomCenter,
                  child: LinearProgressIndicator(
                    value: progress,
                    minHeight: 4,
                    backgroundColor: Colors.white24,
                    color: theme.colorScheme.primary,
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// A small, local illustration for missing or unavailable artwork. Pick
/// the dusk sky and ridge direction by title so a shelf keeps its identity.
class _Horizon extends CustomPainter {
  _Horizon(String id) : seed = id.codeUnits.fold<int>(0, (sum, unit) => sum * 31 + unit);

  final int seed;
  static const _skies = [Color(0xff946bb7), Color(0xff438698), Color(0xffc37456), Color(0xff5269b8), Color(0xffab577e)];

  @override
  void paint(Canvas canvas, Size size) {
    final sky = _skies[seed % _skies.length];
    final w = size.width, h = size.height;
    const ink = Color(0xff101326);
    final brush = Paint()
      ..shader = LinearGradient(
        begin: Alignment.topCenter,
        end: Alignment.bottomCenter,
        colors: [Color.lerp(ink, sky, 0.28)!, sky, ink],
        stops: const [0, 0.39, 0.78],
      ).createShader(Offset.zero & size);
    canvas.save();
    canvas.drawRect(Offset.zero & size, brush);
    brush.shader = null;
    if (seed.isOdd) {
      canvas.translate(w, 0);
      canvas.scale(-1, 1);
    }
    brush.color = const Color(0xbaffedd6);
    canvas.drawCircle(Offset(w * 0.69, h * 0.29), size.shortestSide * 0.105, brush);
    for (var i = 0; i < 3; i++) {
      final y = (0.35 + i * 0.16) * h;
      brush.color = Color.lerp(ink, sky, 0.38 - 0.17 * i)!;
      final ridge = Path()
        ..moveTo(0, y)
        ..lineTo(0.18 * w, y - 0.07 * h)
        ..lineTo(0.63 * w, y + 0.09 * h)
        ..lineTo(w, y + 0.02 * h)
        ..lineTo(w, h)
        ..lineTo(0, h)
        ..close();
      canvas.drawPath(ridge, brush);
      canvas.translate(w, 0);
      canvas.scale(-1, 1);
    }
    canvas.restore();
  }

  @override
  bool shouldRepaint(_Horizon oldDelegate) => oldDelegate.seed != seed;
}

/// A title's poster; opens the details. [caption] adds the name and year
/// underneath, for grids.
class PosterCard extends StatelessWidget {
  const PosterCard({
    super.key,
    required this.meta,
    this.width,
    this.progress,
    this.caption = false,
    this.onTap,
    this.badge,
    this.footer,
  });

  final StremioMeta meta;

  /// Null: the Appearance poster size.
  final double? width;

  /// Watched fraction, drawn as a bar on the poster.
  final double? progress;
  final bool caption;

  /// Null: opens the details.
  final VoidCallback? onTap;

  /// Drawn over the poster's top-left corner, such as "In library".
  final Widget? badge;

  /// Drawn over the poster's bottom, such as a Request button.
  final Widget? footer;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final art = HoverZoom(
      key: ValueKey(meta.id),
      tooltip: caption ? null : meta.name,
      onTap: onTap ?? () => openDetails(context, meta),
      onDwell: () => prefetchTracks(context, meta),
      builder: (_, active) => _Artwork(meta: meta, active: active, badge: badge, footer: footer, progress: progress),
    );
    return SizedBox(
      width: width ?? posterWidthOf(context),
      child: caption
          ? Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisSize: MainAxisSize.min,
              children: [
                Flexible(child: art),
                const SizedBox(height: 8),
                Text(meta.name, maxLines: 1, overflow: TextOverflow.ellipsis, style: theme.textTheme.bodyMedium),
                if (meta.year != null)
                  Text(
                    '${meta.year}',
                    style: theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.onSurfaceVariant),
                  ),
              ],
            )
          : art,
    );
  }
}

/// A wide card with the title's backdrop, for Continue watching.
class LandscapeCard extends StatelessWidget {
  const LandscapeCard({super.key, required this.meta, required this.width, this.subtitle, this.progress, this.onTap});

  final StremioMeta meta;
  final double width;
  final String? subtitle;
  final double? progress;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return SizedBox(
      width: width,
      child: HoverZoom(
        key: ValueKey(meta.id),
        onTap: onTap ?? () => openDetails(context, meta),
        builder: (context, hovered) => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            Flexible(
              child: _Artwork(meta: meta, wide: true, active: hovered, progress: progress),
            ),
            if (subtitle != null)
              Padding(
                padding: const EdgeInsets.only(top: 6),
                child: Text(
                  subtitle!,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.onSurfaceVariant),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// A grid of posters that fills the width, with an optional [header] above.
class PosterGrid extends StatelessWidget {
  const PosterGrid({super.key, required this.items, this.controller, this.footer, this.header, this.padding});

  final List<StremioMeta> items;
  final ScrollController? controller;
  final Widget? footer;
  final Widget? header;
  final EdgeInsets? padding;

  @override
  Widget build(BuildContext context) {
    return CustomScrollView(
      controller: controller,
      slivers: [
        if (header != null) SliverToBoxAdapter(child: header),
        SliverPadding(
          padding: padding ?? const EdgeInsets.all(16),
          sliver: SliverGrid.builder(
            gridDelegate: SliverGridDelegateWithMaxCrossAxisExtent(
              maxCrossAxisExtent: posterWidthOf(context) + 24,
              mainAxisSpacing: 24,
              crossAxisSpacing: 14,
              childAspectRatio: posterAspect * 0.82,
            ),
            itemCount: items.length,
            itemBuilder: (_, i) => PosterCard(meta: items[i], width: double.infinity, caption: true),
          ),
        ),
        if (footer != null) SliverToBoxAdapter(child: footer),
      ],
    );
  }
}

/// A message with an optional retry button, for empty and failed screens.
class MessageView extends StatelessWidget {
  const MessageView({super.key, required this.icon, required this.message, this.onRetry});

  final IconData icon;
  final String message;
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(32),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 520),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(icon, size: 48, color: theme.colorScheme.onSurfaceVariant),
              const SizedBox(height: 12),
              Text(message, textAlign: TextAlign.center, style: theme.textTheme.bodyLarge),
              if (onRetry != null) ...[
                const SizedBox(height: 16),
                OutlinedButton(onPressed: onRetry, child: const Text('Try again')),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

String errorText(Object e) => switch (e) {
  StremioException(:final message) => message,
  HubException(:final message) => message,
  _ => 'Something went wrong.',
};
