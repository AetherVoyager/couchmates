import 'dart:async';
import 'dart:math';

import 'package:couchmates_core/couchmates_core.dart';
import 'package:flutter/material.dart';
import 'package:provider/provider.dart';
import 'package:url_launcher/url_launcher.dart';

import '../theme.dart';
import '../watch_together/watch_together_sheet.dart';
import '../widgets/art_color.dart';
import '../widgets/poster.dart';
import 'details_extras.dart';
import 'details_requests.dart';
import 'home_screen.dart' show PlayButton;
import 'media_tracks.dart';
import 'play.dart';

part 'details_episodes.dart';

/// A movie or a show: a big backdrop with the title logo, facts, actions,
/// the version, audio and subtitle pickers, and the description; then info,
/// cast, episodes and extras. A title that isn't in the library offers to
/// request it (a show by episode), and a show in the library lists the
/// episodes it's missing.
class DetailsScreen extends StatefulWidget {
  const DetailsScreen({super.key, required this.item});

  /// The catalog entry; the full details load from the catalog.
  final StremioMeta item;

  @override
  State<DetailsScreen> createState() => _DetailsScreenState();
}

class _DetailsScreenState extends State<DetailsScreen> {
  late Future<TitleLookup> _lookup;
  Future<TitleInfo>? _info;
  String? _infoFor;
  int? _season;
  String? _section;
  final _scroll = ScrollController();

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  /// The page colour from the title's backdrop, like home's.
  Color? _tint;
  String? _tintFor;

  void _tintFrom(String? url) {
    if (url == null || url == _tintFor) return;
    _tintFor = url;
    unawaited(
      artColor(url).then((c) {
        if (mounted && c != null && _tintFor == url) setState(() => _tint = pageTintFrom(c));
      }),
    );
  }

  @override
  void initState() {
    super.initState();
    _load();
  }

  void _load() {
    _lookup = openTitle(context.read<HubSession>(), widget.item);
  }

  @override
  Widget build(BuildContext context) {
    if (_tintFor == null) _tintFrom(widget.item.background);
    final surface = Theme.of(context).colorScheme.surface;
    return Scaffold(
      backgroundColor: _tint ?? surface,
      extendBodyBehindAppBar: true,
      appBar: AppBar(
        backgroundColor: Colors.transparent,
        surfaceTintColor: Colors.transparent,
        scrolledUnderElevation: 0,
        flexibleSpace: AnimatedBuilder(
          animation: _scroll,
          builder: (_, _) {
            final t = _scroll.hasClients ? ((_scroll.offset - 180) / 110).clamp(0.0, 1.0) : 0.0;
            return Opacity(
              opacity: t,
              child: ColoredBox(
                color: (_tint ?? surface).withValues(alpha: .96),
                child: Padding(
                  padding: const EdgeInsets.only(left: 66, right: 18),
                  child: Align(
                    alignment: Alignment.centerLeft,
                    child: Text(
                      widget.item.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Theme.of(context).textTheme.titleMedium,
                    ),
                  ),
                ),
              ),
            );
          },
        ),
        leading: Padding(
          padding: const EdgeInsets.all(6),
          child: IconButton.filled(
            tooltip: 'Back',
            style: IconButton.styleFrom(backgroundColor: Colors.black54, foregroundColor: Colors.white),
            icon: const Icon(Icons.arrow_back_rounded),
            onPressed: () => Navigator.of(context).maybePop(),
          ),
        ),
      ),
      body: FutureBuilder<TitleLookup>(
        future: _lookup,
        builder: (context, snap) {
          if (snap.connectionState != ConnectionState.done) return const Center(child: CircularProgressIndicator());
          if (snap.hasError) {
            return MessageView(icon: Icons.cloud_off, message: errorText(snap.error!), onRetry: () => setState(_load));
          }
          final lookup = snap.data!;
          final meta = lookup.meta;
          if (_infoFor != meta.id) {
            _infoFor = meta.id;
            _info = loadTitleInfo(context.read<HubSession>(), meta);
          }
          return FutureBuilder<TitleInfo>(
            future: _info,
            builder: (context, info) => _body(context, lookup, info.data ?? TitleInfo.fromMeta(meta)),
          );
        },
      ),
    );
  }

  Widget _body(BuildContext context, TitleLookup lookup, TitleInfo info) {
    final meta = lookup.meta;
    final size = MediaQuery.sizeOf(context);
    final wide = size.width > 760;
    final gutter = pageGutter(context);
    final playable = lookup.playable;
    // A show that isn't in the library lists every episode, to ask for them.
    final listing = playable ? meta : (lookup.full ?? meta);
    final seasons = listing.seasons;
    final season = _season != null && seasons.contains(_season) ? _season : (seasons.isEmpty ? null : seasons.first);
    final episodes = season == null ? const <StremioVideo>[] : listing.episodesOf(season);
    final missing = lookup.missing();
    _tintFrom(meta.background);
    final bg = _tint ?? Theme.of(context).colorScheme.surface;
    final sections = [
      if (season != null) 'Episodes',
      if (info.cast.isNotEmpty ||
          info.directors.isNotEmpty ||
          info.writers.isNotEmpty ||
          info.studios.isNotEmpty ||
          info.released != null ||
          info.countries.isNotEmpty)
        'About',
      if (info.videos.isNotEmpty) 'Extras',
    ];
    final active = sections.contains(_section) ? _section : sections.firstOrNull;
    final motion = !MediaQuery.disableAnimationsOf(context);
    final poster = meta.poster ?? widget.item.poster;
    final art = meta.background ?? widget.item.background;
    final posterWidth = (size.width * .165).clamp(154.0, 272.0);
    return CustomScrollView(
      controller: _scroll,
      slivers: [
        SliverToBoxAdapter(
          child: Stack(
            alignment: Alignment.bottomLeft,
            children: [
              if (art != null)
                Positioned.fill(
                  child: ClipRect(
                    child: AnimatedBuilder(
                      animation: _scroll,
                      child: _Reveal(zoom: true, child: NetImage(art, alignment: const Alignment(.6, -.5))),
                      builder: (_, child) => Transform.translate(
                        offset: Offset(0, motion && _scroll.hasClients ? max(0, _scroll.offset) * .28 : 0),
                        child: child,
                      ),
                    ),
                  ),
                ),
              Positioned.fill(
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    gradient: LinearGradient(
                      colors: [bg.withValues(alpha: .95), bg.withValues(alpha: .77), Colors.transparent],
                      stops: [0, wide ? .4 : .2, 1],
                    ),
                  ),
                ),
              ),
              Positioned.fill(
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    gradient: LinearGradient(
                      begin: Alignment.topCenter,
                      end: Alignment.bottomCenter,
                      colors: [Colors.black38, Colors.transparent, Colors.black26, bg],
                      stops: const [0, .23, .56, 1],
                    ),
                  ),
                ),
              ),
              ConstrainedBox(
                constraints: BoxConstraints(minHeight: art == null ? 0 : (size.height * .61).clamp(380, 680)),
                child: Padding(
                  padding: EdgeInsets.fromLTRB(
                    gutter,
                    wide
                        ? 98
                        : art == null
                        ? 80
                        : 158,
                    gutter,
                    30,
                  ),
                  child: Align(
                    alignment: Alignment.bottomLeft,
                    heightFactor: 1,
                    child: Row(
                      crossAxisAlignment: CrossAxisAlignment.center,
                      children: [
                        if (wide && poster != null) ...[
                          _Reveal(
                            child: _Cover(url: poster, width: posterWidth, title: meta.name),
                          ),
                          SizedBox(width: size.width >= 1100 ? 42 : 24),
                        ],
                        Flexible(
                          child: ConstrainedBox(
                            constraints: BoxConstraints(maxWidth: wide ? (size.width * .46).clamp(518, 710) : 710),
                            child: _Reveal(
                              delayed: true,
                              child: _Header(meta: meta, info: info, lookup: lookup),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
        if (sections.length > 1)
          SliverToBoxAdapter(
            child: Padding(
              padding: EdgeInsets.symmetric(horizontal: gutter),
              child: Align(
                alignment: Alignment.centerLeft,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: Colors.black26,
                    border: Border.all(color: Colors.white12),
                    borderRadius: BorderRadius.circular(32),
                  ),
                  child: DefaultTabController(
                    key: ValueKey(sections.join()),
                    length: sections.length,
                    initialIndex: sections.indexOf(active!),
                    animationDuration: motion ? const Duration(milliseconds: 320) : Duration.zero,
                    child: TabBar(
                      isScrollable: true,
                      tabAlignment: TabAlignment.start,
                      dividerHeight: 0,
                      padding: const EdgeInsets.all(4),
                      splashBorderRadius: BorderRadius.circular(30),
                      indicatorSize: TabBarIndicatorSize.tab,
                      indicator: BoxDecoration(
                        gradient: const LinearGradient(
                          begin: Alignment.topCenter,
                          end: Alignment.bottomCenter,
                          colors: [Colors.white24, Colors.white12],
                        ),
                        borderRadius: BorderRadius.circular(30),
                        border: Border.all(color: Colors.white24),
                      ),
                      labelColor: Colors.white,
                      unselectedLabelColor: Colors.white60,
                      onTap: (i) => setState(() => _section = sections[i]),
                      tabs: [for (final name in sections) Tab(height: 38, text: name)],
                    ),
                  ),
                ),
              ),
            ),
          ),
        if (active == 'Episodes' && season != null) ...[
          _Episodes(
            artwork: episodeArtwork(lookup, season),
            meta: meta,
            seasons: seasons,
            season: season,
            onPicked: (s) => setState(() => _season = s),
            episodes: episodes,
            playable: playable,
          ),
          if (playable && missing.isNotEmpty)
            SliverToBoxAdapter(
              child: MissingEpisodes(meta: meta, missing: missing),
            ),
        ] else if (active != null)
          SliverToBoxAdapter(
            child: _Reveal(
              key: ValueKey(active),
              child: active == 'Extras'
                  ? ExtrasRow(videos: info.videos, artwork: art ?? poster)
                  : Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        CastRow(cast: info.cast),
                        InfoRows(meta: meta, info: info),
                      ],
                    ),
            ),
          ),
        const SliverToBoxAdapter(child: SizedBox(height: 48)),
      ],
    );
  }
}

class _Reveal extends StatelessWidget {
  const _Reveal({super.key, required this.child, this.zoom = false, this.delayed = false});
  final Widget child;
  final bool zoom, delayed;
  @override
  Widget build(BuildContext context) {
    if (MediaQuery.disableAnimationsOf(context)) return child;
    return TweenAnimationBuilder<double>(
      tween: Tween(begin: 0, end: 1),
      curve: Interval(delayed ? .16 : 0, 1, curve: Curves.easeOutCubic),
      duration: Duration(
        milliseconds: zoom
            ? 1100
            : delayed
            ? 620
            : 460,
      ),
      child: child,
      builder: (_, t, child) => zoom
          ? Transform.scale(scale: 1 + .065 * (1 - t), child: child)
          : Opacity(
              opacity: t,
              child: Transform.translate(offset: Offset(0, 24 * (1 - t)), child: child),
            ),
    );
  }
}

class _Cover extends StatefulWidget {
  const _Cover({required this.url, required this.width, required this.title});
  final String url, title;
  final double width;
  @override
  State<_Cover> createState() => _CoverState();
}

class _CoverState extends State<_Cover> {
  Offset _pointer = Offset.zero;
  @override
  Widget build(BuildContext context) {
    final height = widget.width / posterAspect;
    final still = MediaQuery.disableAnimationsOf(context);
    return MouseRegion(
      onHover: still
          ? null
          : (e) => setState(
              () => _pointer = Offset(e.localPosition.dx / widget.width - .5, e.localPosition.dy / height - .5),
            ),
      onExit: (_) => setState(() => _pointer = Offset.zero),
      child: TweenAnimationBuilder<Offset>(
        tween: Tween(end: still ? Offset.zero : _pointer),
        duration: still ? Duration.zero : const Duration(milliseconds: 240),
        curve: Curves.easeOutCubic,
        child: ClipRRect(
          borderRadius: BorderRadius.circular(14),
          child: SizedBox(
            width: widget.width,
            height: height,
            child: NetImage(
              widget.url,
              fallback: ColoredBox(
                color: Colors.black38,
                child: Center(child: Text(widget.title)),
              ),
            ),
          ),
        ),
        builder: (_, p, child) => Transform(
          alignment: Alignment.center,
          transform: Matrix4.identity()
            ..setEntry(3, 2, .001)
            ..rotateY(p.dx * .26)
            ..rotateX(-p.dy * .22),
          child: Container(
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(14),
              boxShadow: const [BoxShadow(color: Colors.black54, blurRadius: 30, offset: Offset(0, 14))],
            ),
            foregroundDecoration: BoxDecoration(
              borderRadius: BorderRadius.circular(14),
              border: Border.all(color: Colors.white24),
              gradient: RadialGradient(
                center: Alignment(p.dx * 2, p.dy * 2),
                radius: .9,
                colors: [
                  Colors.white.withValues(alpha: p.distance * .27),
                  Colors.transparent,
                ],
              ),
            ),
            child: child,
          ),
        ),
      ),
    );
  }
}

/// Title logo or name, facts, tagline, actions, media pickers and description.
class _Header extends StatefulWidget {
  const _Header({required this.meta, required this.info, required this.lookup});

  final StremioMeta meta;
  final TitleInfo info;
  final TitleLookup lookup;

  @override
  State<_Header> createState() => _HeaderState();
}

class _HeaderState extends State<_Header> {
  /// What the Play button plays and the tracks picked for it.
  bool _expanded = false;
  MediaChoice _choice = const MediaChoice();

  StremioMeta get meta => widget.meta;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final progress = context.watch<ProgressStore>();
    final info = widget.info;
    final title = Text(meta.name, style: theme.textTheme.displaySmall?.copyWith(color: Colors.white));

    // What the main button plays, and how far into it.
    final seasons = meta.seasons;
    final seasonCount = seasons.where((s) => s != 0).length;
    final isShow = meta.isSeries && seasons.isNotEmpty;
    final video = isShow ? (continueEpisode(progress, meta) ?? meta.episodesOf(seasons.first).firstOrNull) : null;

    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Container(height: 2, width: 24, color: Theme.of(context).colorScheme.primary),
            const SizedBox(width: 10),
            Flexible(
              child: Text(
                meta.isSeries ? 'TV SERIES' : 'MOVIE',
                style: theme.textTheme.labelMedium?.copyWith(letterSpacing: 2.8, color: Colors.white70),
              ),
            ),
          ],
        ),
        const SizedBox(height: 14),
        // The title's logo artwork when there is one.
        if (meta.logo != null)
          ConstrainedBox(
            constraints: const BoxConstraints(maxHeight: 106, maxWidth: 400),
            child: LogoImage(meta.logo!, fallback: title, alignment: Alignment.centerLeft, label: meta.name),
          )
        else
          title,
        const SizedBox(height: 16),
        Wrap(
          spacing: 12,
          runSpacing: 8,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            if (meta.imdbRating != null) _Fact('★ ${meta.imdbRating!.toStringAsFixed(1)}', strong: true),
            if (meta.releaseInfo != null) _Fact(meta.releaseInfo!),
            if (meta.isSeries && seasonCount > 0) _Fact(seasonCount == 1 ? '1 season' : '$seasonCount seasons'),
            if (info.certification != null) _Fact(info.certification!, outlined: true),
            if (meta.runtime != null) _Fact(meta.runtime!),
            if (meta.genres.isNotEmpty) _Fact(meta.genres.take(3).join(' · ')),
          ],
        ),
        if (info.tagline != null) ...[
          const SizedBox(height: 12),
          Text(
            info.tagline!,
            style: theme.textTheme.titleMedium?.copyWith(fontStyle: FontStyle.italic, color: Cinema.muted),
          ),
        ],
        if (meta.description case final String description) ...[
          const SizedBox(height: 14),
          LayoutBuilder(
            builder: (context, c) {
              final style = theme.textTheme.bodyLarge?.copyWith(
                color: Colors.white.withValues(alpha: .9),
                height: 1.45,
              );
              final painter = TextPainter(
                text: TextSpan(text: description, style: style),
                textScaler: MediaQuery.textScalerOf(context),
                textDirection: Directionality.of(context),
                maxLines: 3,
              )..layout(maxWidth: c.maxWidth);
              final long = painter.didExceedMaxLines;
              painter.dispose();
              return Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  AnimatedSize(
                    duration: MediaQuery.disableAnimationsOf(context)
                        ? Duration.zero
                        : const Duration(milliseconds: 280),
                    curve: Curves.easeOutCubic,
                    alignment: Alignment.topLeft,
                    child: Text(
                      description,
                      style: style,
                      maxLines: _expanded ? null : 3,
                      overflow: _expanded ? null : TextOverflow.ellipsis,
                    ),
                  ),
                  if (long)
                    TextButton.icon(
                      onPressed: () => setState(() => _expanded = !_expanded),
                      style: TextButton.styleFrom(
                        padding: EdgeInsets.zero,
                        visualDensity: VisualDensity.compact,
                        foregroundColor: Colors.white,
                      ),
                      label: Text(_expanded ? 'Less' : 'Read more'),
                      iconAlignment: IconAlignment.end,
                      icon: Icon(_expanded ? Icons.expand_less : Icons.expand_more, size: 18),
                    ),
                ],
              );
            },
          ),
        ],
        const SizedBox(height: 20),
        if (widget.lookup.playable) ...[
          _Actions(meta: meta, info: info, video: video, choice: _choice),
          const SizedBox(height: 18),
          MediaPickers(
            key: ValueKey(video?.id ?? meta.id),
            meta: meta,
            video: video,
            onChanged: (c) => setState(() => _choice = c),
          ),
        ] else ...[
          RequestTitleActions(lookup: widget.lookup),
          if (info.videos.isNotEmpty || (meta.id.startsWith('tt') && theme.platform == TargetPlatform.windows)) ...[
            const SizedBox(height: 14),
            Wrap(
              spacing: 12,
              children: [
                if (info.videos.isNotEmpty)
                  _ActionButton(
                    icon: Icons.theaters_rounded,
                    tooltip: 'Trailer',
                    onPressed: () => launchUrl(info.videos.first.url, mode: LaunchMode.externalApplication),
                  ),
                if (meta.id.startsWith('tt') && theme.platform == TargetPlatform.windows)
                  _ActionButton(
                    icon: Icons.open_in_new_rounded,
                    tooltip: 'Open on IMDb',
                    onPressed: () => launchUrl(Uri.parse('https://www.imdb.com/title/${meta.id}/')),
                  ),
              ],
            ),
          ],
        ],
      ],
    );
  }
}

class _Fact extends StatelessWidget {
  const _Fact(this.text, {this.outlined = false, this.strong = false});

  final String text;
  final bool outlined;
  final bool strong;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final style = theme.textTheme.titleSmall?.copyWith(
      color: strong ? const Color(0xFFFFD986) : Colors.white.withValues(alpha: 0.9),
      fontWeight: strong ? FontWeight.w700 : FontWeight.w500,
    );
    if (!outlined && !strong) return Text(text, style: style);
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
      decoration: BoxDecoration(
        color: strong ? const Color(0x22FFBF40) : null,
        border: Border.all(color: strong ? const Color(0x66FFD986) : Colors.white54),
        borderRadius: BorderRadius.circular(3),
      ),
      child: Text(text, style: style),
    );
  }
}

/// Play or resume (with time left), trailer, My list, watched, shuffle and
/// watch together.
class _Actions extends StatelessWidget {
  const _Actions({required this.meta, required this.info, required this.video, required this.choice});

  final StremioMeta meta;
  final TitleInfo info;
  final StremioVideo? video;
  final MediaChoice choice;

  @override
  Widget build(BuildContext context) {
    final progress = context.watch<ProgressStore>();
    final list = context.watch<Watchlist>();
    final theme = Theme.of(context);
    final isShow = meta.isSeries && meta.videos.isNotEmpty;
    final v = video;

    final at = isShow ? (v == null ? null : progress.of(v.id)) : progress.of(meta.id);
    final resuming = at != null && at.resumable;
    final left = resuming ? Duration(milliseconds: at.durationMs - at.positionMs) : null;
    final episodeLabel = v != null && v.season != null && v.episode != null ? 'S${v.season} E${v.episode}' : null;
    final label = [resuming ? 'Resume' : 'Play', ?episodeLabel].join(' ');

    final watched = isShow
        ? meta.videos.isNotEmpty && meta.videos.every((v) => progress.isWatched(v.id))
        : progress.isWatched(meta.id);
    final trailer = info.videos.firstOrNull;

    return Wrap(
      spacing: 12,
      runSpacing: 12,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        PlayButton(
          label: label,
          onPressed: () => playTitle(
            context,
            meta: meta,
            video: v,
            stream: choice.stream,
            audioTrack: choice.audio,
            subtitleTrack: choice.subtitle,
          ),
        ),
        if (resuming)
          Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              SizedBox(
                width: 120,
                child: LinearProgressIndicator(
                  value: at.fraction,
                  minHeight: 3,
                  backgroundColor: Colors.white24,
                  color: theme.colorScheme.primary,
                ),
              ),
              const SizedBox(width: 10),
              Text('${_minutes(left!)} left', style: theme.textTheme.bodyMedium?.copyWith(color: Cinema.muted)),
            ],
          ),
        if (trailer != null)
          _ActionButton(
            icon: Icons.theaters_rounded,
            tooltip: 'Trailer',
            onPressed: () => launchUrl(trailer.url, mode: LaunchMode.externalApplication),
          ),
        _ActionButton(
          icon: list.contains(meta.id) ? Icons.check_rounded : Icons.add_rounded,
          selected: list.contains(meta.id),
          tooltip: list.contains(meta.id) ? 'Remove from My list' : 'Add to My list',
          onPressed: () => list.toggle(meta),
        ),
        _ActionButton(
          icon: watched ? Icons.visibility_rounded : Icons.visibility_outlined,
          tooltip: watched ? 'Mark as not watched' : 'Mark as watched',
          selected: watched,
          onPressed: () {
            unawaited(context.read<HubSession>().markWatched(meta, watched: !watched));
            isShow
                ? progress.setManyWatched(meta, meta.videos, watched: !watched)
                : progress.setWatched(meta, watched: !watched);
          },
        ),
        if (isShow)
          _ActionButton(
            icon: Icons.shuffle_rounded,
            tooltip: 'Play a random episode',
            onPressed: () {
              final pick = meta.videos[Random().nextInt(meta.videos.length)];
              unawaited(playTitle(context, meta: meta, video: pick));
            },
          ),
        _ActionButton(
          icon: Icons.groups_rounded,
          tooltip: 'Watch together',
          onPressed: () => showWatchTogetherSheet(context),
        ),
        if (theme.platform == TargetPlatform.windows && meta.id.startsWith('tt'))
          _ActionButton(
            icon: Icons.open_in_new_rounded,
            tooltip: 'Open on IMDb',
            onPressed: () => launchUrl(Uri.parse('https://www.imdb.com/title/${meta.id}/')),
          ),
      ],
    );
  }
}

String _minutes(Duration d) =>
    d.inMinutes >= 60 ? '${d.inHours} h ${d.inMinutes.remainder(60)} min' : '${max(1, d.inMinutes)} min';

/// A round outlined icon button over the artwork.
class _ActionButton extends StatelessWidget {
  const _ActionButton({required this.icon, required this.tooltip, required this.onPressed, this.selected = false});

  final IconData icon;
  final String tooltip;
  final VoidCallback onPressed;
  final bool selected;

  @override
  Widget build(BuildContext context) => IconButton.outlined(
    tooltip: tooltip,
    iconSize: 24,
    style: IconButton.styleFrom(
      minimumSize: const Size(46, 46),
      backgroundColor: selected ? Colors.white : Colors.black.withValues(alpha: 0.35),
      foregroundColor: selected ? Colors.black : Colors.white,
      side: const BorderSide(color: Colors.white30),
    ),
    icon: AnimatedSwitcher(
      duration: MediaQuery.disableAnimationsOf(context) ? Duration.zero : const Duration(milliseconds: 210),
      transitionBuilder: (child, a) => ScaleTransition(scale: a, child: child),
      child: Icon(icon, key: ValueKey(icon)),
    ),
    onPressed: onPressed,
  );
}

/// The episode to continue a show with: the one in progress, or the one
/// after the last finished episode. Null if nothing was watched.
StremioVideo? continueEpisode(ProgressStore progress, StremioMeta meta) {
  final last = progress.latestFor(meta.id);
  final id = last?.videoId;
  if (last == null || id == null) return null;
  if (!last.finished) return meta.videos.where((v) => v.id == id).firstOrNull;
  return meta.nextAfter(id);
}
