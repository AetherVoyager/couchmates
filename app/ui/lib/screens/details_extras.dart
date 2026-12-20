import 'dart:math' as math;

import 'package:couchmates_core/couchmates_core.dart';
import 'package:flutter/material.dart';
import 'package:url_launcher/url_launcher.dart';

import '../theme.dart';
import '../widgets/poster.dart';
import '../widgets/toasts.dart';

/// Everything about a title beyond the catalog entry: TMDB through the Hub
/// when it has a key, with gaps filled from the catalog and from Cinemeta
/// (Stremio's free metadata service).
class TitleInfo {
  const TitleInfo({
    this.cast = const [],
    this.directors = const [],
    this.writers = const [],
    this.tagline,
    this.certification,
    this.studios = const [],
    this.countries = const [],
    this.released,
    this.videos = const [],
  });

  /// The catalog is already available while the other credits are loading.
  factory TitleInfo.fromMeta(StremioMeta meta) => TitleInfo(
    cast: [for (final name in meta.cast) CastMember(name: name)],
    directors: meta.directors,
    writers: meta.writers,
    countries: [?meta.country],
    released: meta.released,
    videos: [for (final id in meta.trailers) Extra(name: 'Trailer', kind: 'Trailer', youtube: id)],
  );

  final List<CastMember> cast;
  final List<String> directors;
  final List<String> writers;
  final String? tagline;
  final String? certification;
  final List<String> studios;
  final List<String> countries;
  final DateTime? released;
  final List<Extra> videos;
}

final _cinemeta = StremioClient(baseUrl: 'https://v3-cinemeta.strem.io');

Future<TitleInfo> loadTitleInfo(HubSession session, StremioMeta meta) async {
  final tmdb = await session.credits(meta);
  // Cinemeta fills what TMDB (or a missing key) leaves out.
  StremioMeta? cine;
  final needsMore = !tmdb.available || tmdb.cast.isEmpty || tmdb.videos.isEmpty;
  if (needsMore && meta.id.startsWith('tt')) {
    try {
      cine = await _cinemeta.meta(meta.type, meta.id);
    } catch (_) {}
  }
  List<T> pick<T>(List<T> a, List<T> b) => a.isNotEmpty ? a : b;
  final names = pick(meta.cast, cine?.cast ?? const <String>[]);
  final trailerIds = pick(meta.trailers, cine?.trailers ?? const <String>[]);
  return TitleInfo(
    cast: pick(tmdb.cast, [for (final n in names) CastMember(name: n)]),
    directors: pick(tmdb.directors, pick(meta.directors, cine?.directors ?? const <String>[])),
    writers: pick(tmdb.writers, pick(meta.writers, cine?.writers ?? const <String>[])),
    tagline: tmdb.tagline,
    certification: tmdb.certification,
    studios: tmdb.studios,
    countries: pick(tmdb.countries, [?(meta.country ?? cine?.country)]),
    released: DateTime.tryParse(tmdb.released ?? '') ?? meta.released ?? cine?.released,
    videos: pick(tmdb.videos, [for (final id in trailerIds) Extra(name: 'Trailer', kind: 'Trailer', youtube: id)]),
  );
}

const _months = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

/// Credits stay aligned even when a studio or a list of writers wraps.
class InfoRows extends StatelessWidget {
  const InfoRows({super.key, required this.meta, required this.info});

  final StremioMeta meta;
  final TitleInfo info;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final r = info.released ?? meta.released;
    final directors = info.directors.isEmpty ? meta.directors : info.directors;
    final writers = info.writers.isEmpty ? meta.writers : info.writers;
    final countries = info.countries.isEmpty ? [?meta.country] : info.countries;
    final rows = <(String, String)>[
      if (directors.isNotEmpty) (meta.isSeries ? 'Created by' : 'Director', directors.join(', ')),
      if (writers.isNotEmpty) ('Writers', writers.join(', ')),
      if (info.studios.isNotEmpty) (meta.isSeries ? 'Network' : 'Studio', info.studios.join(', ')),
      if (countries.isNotEmpty) ('Country', countries.join(', ')),
      if (r != null) (meta.isSeries ? 'First aired' : 'Released', '${r.day} ${_months[r.month - 1]} ${r.year}'),
    ];
    if (rows.isEmpty) return const SizedBox.shrink();
    return _Section(
      builder: (context, width) {
        const gap = 24.0;
        final columns = ((width + gap) / (MediaQuery.textScalerOf(context).scale(15) * 13 + gap)).floor().clamp(
          1,
          rows.length,
        );
        return DecoratedBox(
          decoration: BoxDecoration(
            border: Border(top: BorderSide(color: theme.colorScheme.onSurface.withValues(alpha: 0.12))),
          ),
          child: Padding(
            padding: const EdgeInsets.only(top: 20),
            child: Wrap(
              spacing: gap,
              runSpacing: 20,
              children: [
                for (final (label, value) in rows)
                  SizedBox(
                    width: (width - gap * (columns - 1)) / columns,
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          label,
                          style: theme.textTheme.labelLarge?.copyWith(color: theme.colorScheme.onSurfaceVariant),
                        ),
                        const SizedBox(height: 5),
                        Text(value, style: theme.textTheme.titleMedium?.copyWith(height: 1.35)),
                      ],
                    ),
                  ),
              ],
            ),
          ),
        );
      },
    );
  }
}

/// A responsive grid keeps all trailers reachable without a horizontal scroll wheel.
class ExtrasRow extends StatelessWidget {
  const ExtrasRow({super.key, required this.videos, this.artwork});

  final String? artwork;

  final List<Extra> videos;

  Future<void> _open(Extra video) async {
    try {
      if (await launchUrl(video.url, mode: LaunchMode.externalApplication)) return;
    } catch (_) {
      // A missing browser can either return false or throw through the plugin.
    }
    toasts.error("Couldn't open YouTube in your browser.");
  }

  @override
  Widget build(BuildContext context) {
    if (videos.isEmpty) return const SizedBox.shrink();
    final theme = Theme.of(context);
    return _Section(
      builder: (context, width) {
        const gap = 18.0;
        final columns = ((width + gap) / 284).floor().clamp(1, 4);
        final tileWidth = math.min(460.0, (width - (columns - 1) * gap) / columns);
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('Extras', style: theme.textTheme.titleLarge),
            const SizedBox(height: 16),
            Wrap(
              spacing: gap,
              runSpacing: 22,
              children: [
                for (final (index, video) in videos.indexed)
                  SizedBox(
                    width: tileWidth,
                    child: HoverZoom(
                      key: ValueKey(video),
                      scale: 1.018,
                      tooltip: 'Open ${video.name} on YouTube',
                      onTap: () => _open(video),
                      builder: (context, active) =>
                          _ClipCard(video: video, active: active, artwork: artwork, number: index + 1),
                    ),
                  ),
              ],
            ),
          ],
        );
      },
    );
  }
}

class _ClipCard extends StatelessWidget {
  const _ClipCard({required this.video, required this.active, required this.artwork, required this.number});
  final String? artwork;
  final int number;

  final Extra video;
  final bool active;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    const corners = BorderRadius.all(Radius.circular(12));
    final duration = MediaQuery.disableAnimationsOf(context) ? Duration.zero : const Duration(milliseconds: 200);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        AspectRatio(
          aspectRatio: 16 / 9,
          child: AnimatedContainer(
            duration: duration,
            foregroundDecoration: BoxDecoration(
              borderRadius: corners,
              border: Border.all(color: active ? scheme.primary : Colors.white12, width: active ? 2 : 1),
            ),
            child: ClipRRect(
              borderRadius: corners,
              child: Stack(
                fit: StackFit.expand,
                children: [
                  NetImage(
                    video.thumbnail,
                    fallback: NetImage(
                      artwork,
                      alignment: Alignment((number - 2).toDouble().clamp(-1, 1), 0),
                      fallback: DecoratedBox(
                        decoration: BoxDecoration(
                          gradient: RadialGradient(
                            radius: 1,
                            colors: [Color.lerp(Cinema.raised, scheme.primary, 0.38)!, Cinema.pane],
                          ),
                        ),
                      ),
                    ),
                  ),
                  const DecoratedBox(
                    decoration: BoxDecoration(
                      gradient: LinearGradient(
                        begin: Alignment.topCenter,
                        end: Alignment.bottomCenter,
                        colors: [Colors.transparent, Colors.black87],
                      ),
                    ),
                  ),
                  Positioned(
                    left: 14,
                    bottom: 14,
                    child: AnimatedContainer(
                      duration: duration,
                      decoration: BoxDecoration(shape: BoxShape.circle, color: active ? scheme.primary : Colors.white),
                      padding: const EdgeInsets.all(8),
                      child: Icon(Icons.play_arrow_rounded, size: 24, color: active ? scheme.onPrimary : Cinema.pane),
                    ),
                  ),
                  const Positioned(
                    right: 16,
                    bottom: 16,
                    child: Icon(Icons.open_in_new_rounded, size: 19, color: Colors.white),
                  ),
                ],
              ),
            ),
          ),
        ),
        const SizedBox(height: 10),
        Text(
          video.name == video.kind ? '${video.name} $number' : video.name,
          maxLines: 2,
          overflow: TextOverflow.ellipsis,
          style: theme.textTheme.titleMedium,
        ),
        if (video.kind != video.name)
          Text(video.kind, style: theme.textTheme.bodyMedium?.copyWith(color: scheme.onSurfaceVariant)),
      ],
    );
  }
}

/// Keep the first row visible, with a keyboard-accessible way to see all credits.
class CastRow extends StatefulWidget {
  const CastRow({super.key, required this.cast});

  final List<CastMember> cast;

  @override
  State<CastRow> createState() => _CastRowState();
}

class _CastRowState extends State<CastRow> {
  bool _expanded = false;

  @override
  Widget build(BuildContext context) {
    if (widget.cast.isEmpty) return const SizedBox.shrink();
    final theme = Theme.of(context);
    return _Section(
      builder: (context, width) {
        const gap = 16.0;
        final columns = math.min(9, math.max(1, ((width + gap) / 138).floor()));
        final tileWidth = math.min(168.0, (width - gap * (columns - 1)) / columns);
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Expanded(child: Text('Cast', style: theme.textTheme.titleLarge)),
                if (widget.cast.length > columns)
                  TextButton.icon(
                    onPressed: () => setState(() => _expanded = !_expanded),
                    iconAlignment: IconAlignment.end,
                    icon: Icon(_expanded ? Icons.expand_less : Icons.expand_more),
                    label: Text(_expanded ? 'Show less' : 'See all (${widget.cast.length})'),
                  ),
              ],
            ),
            const SizedBox(height: 16),
            AnimatedSize(
              alignment: Alignment.topLeft,
              duration: MediaQuery.disableAnimationsOf(context) ? Duration.zero : const Duration(milliseconds: 320),
              curve: Curves.easeOutCubic,
              child: Wrap(
                spacing: gap,
                runSpacing: 22,
                children: [
                  for (final member in widget.cast.take(_expanded ? widget.cast.length : columns))
                    SizedBox(
                      width: tileWidth,
                      child: _Portrait(member: member),
                    ),
                ],
              ),
            ),
          ],
        );
      },
    );
  }
}

class _Portrait extends StatefulWidget {
  const _Portrait({required this.member});

  final CastMember member;

  @override
  State<_Portrait> createState() => _PortraitState();
}

class _PortraitState extends State<_Portrait> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final member = widget.member;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final initials = member.name
        .trim()
        .split(RegExp(r'\s+'))
        .where((s) => s.isNotEmpty)
        .take(2)
        .map((s) => s.characters.first)
        .join();
    final still = MediaQuery.disableAnimationsOf(context);
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Tooltip(
        message: [member.name, ?member.character].join(' · '),
        child: Column(
          children: [
            FractionallySizedBox(
              widthFactor: 0.82,
              child: AspectRatio(
                aspectRatio: 1,
                child: AnimatedContainer(
                  duration: still ? Duration.zero : const Duration(milliseconds: 190),
                  foregroundDecoration: BoxDecoration(
                    shape: BoxShape.circle,
                    border: Border.all(color: _hovered ? scheme.primary : Colors.white12, width: _hovered ? 2 : 1),
                  ),
                  child: ClipOval(
                    child: AnimatedScale(
                      scale: _hovered && !still ? 1.09 : 1,
                      duration: still ? Duration.zero : const Duration(milliseconds: 350),
                      curve: Curves.easeOutCubic,
                      child: NetImage(
                        member.photo,
                        alignment: const Alignment(0, -0.45),
                        fallback: DecoratedBox(
                          decoration: BoxDecoration(
                            gradient: LinearGradient(
                              begin: Alignment.topLeft,
                              end: Alignment.bottomRight,
                              colors: [Color.lerp(Cinema.raised, scheme.primary, 0.42)!, Cinema.card],
                            ),
                          ),
                          child: Center(
                            child: initials.isEmpty
                                ? const Icon(Icons.person_outline_rounded, color: Colors.white70)
                                : Text(initials, style: theme.textTheme.headlineSmall?.copyWith(color: Colors.white)),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
            const SizedBox(height: 10),
            Text(
              member.name,
              textAlign: TextAlign.center,
              style: theme.textTheme.titleSmall?.copyWith(fontWeight: FontWeight.w600),
            ),
            if (member.character != null)
              Text(
                member.character!,
                textAlign: TextAlign.center,
                style: theme.textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant),
              ),
          ],
        ),
      ),
    );
  }
}

class _Section extends StatelessWidget {
  const _Section({required this.builder});
  final Widget Function(BuildContext, double width) builder;

  @override
  Widget build(BuildContext context) => Padding(
    padding: EdgeInsets.fromLTRB(pageGutter(context), 24, pageGutter(context), 12),
    child: LayoutBuilder(builder: (context, constraints) => builder(context, constraints.maxWidth)),
  );
}
