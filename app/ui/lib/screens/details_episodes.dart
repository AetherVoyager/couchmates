part of 'details_screen.dart';

/// Keep the library's stream IDs for playback. Metadata providers can use
/// different IDs and a different episode order, especially for specials.
Map<int, String> episodeArtwork(TitleLookup lookup, int season) {
  final meta = lookup.meta;
  final full = lookup.full;
  final imdb = RegExp(r'^tt[0-9]+$');
  final id = [meta.id, ?full?.id].where(imdb.hasMatch).firstOrNull;
  final art = <int, String>{};
  // The external listing has already been matched to this series by TitleSearch.
  if (full != null && (!imdb.hasMatch(full.id) || full.id == id)) {
    for (final v in full.episodesOf(season)) {
      final image = v.thumbnail;
      if (v.episode != null && image != null && image.startsWith('https://')) {
        art[v.episode!] = image;
      }
    }
  }
  // Cinemeta's episode endpoint redirects to the TMDB still. Never use
  // the local video's frame when the catalog has no corresponding image.
  if (id != null) {
    for (final v in meta.episodesOf(season)) {
      final number = v.episode;
      if (number != null && number > 0) {
        art[number] ??= 'https://episodes.metahub.space/$id/$season/$number/w780.jpg';
      }
    }
  }
  return art;
}

class _Episodes extends StatelessWidget {
  const _Episodes({
    required this.meta,
    required this.artwork,
    required this.seasons,
    required this.season,
    required this.onPicked,
    required this.episodes,
    required this.playable,
  });

  final StremioMeta meta;
  final Map<int, String> artwork;
  final List<int> seasons;
  final int season;
  final ValueChanged<int> onPicked;
  final List<StremioVideo> episodes;
  final bool playable;

  @override
  Widget build(BuildContext context) {
    final gutter = pageGutter(context);
    return SliverPadding(
      padding: EdgeInsets.fromLTRB(gutter, 18, gutter, 0),
      sliver: SliverMainAxisGroup(
        slivers: [
          SliverToBoxAdapter(
            child: Padding(
              padding: const EdgeInsets.only(bottom: 20),
              child: LayoutBuilder(
                builder: (context, constraints) {
                  final picker = _SeasonPicker(seasons: seasons, season: season, onPicked: onPicked);
                  final action = playable
                      ? _SeasonWatchedButton(meta: meta, episodes: episodes)
                      : RequestSeasonButton(meta: meta, episodes: episodes);
                  if (constraints.maxWidth < 550 || MediaQuery.textScalerOf(context).scale(14) > 18) {
                    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [picker, action]);
                  }
                  return Row(
                    children: [
                      Expanded(child: picker),
                      const SizedBox(width: 16),
                      action,
                    ],
                  );
                },
              ),
            ),
          ),
          // Lazy rows let the copy determine height, including at larger text sizes.
          SliverLayoutBuilder(
            builder: (context, constraints) {
              const gap = 20.0;
              final columns = max(1, ((constraints.crossAxisExtent + gap) / 310).floor());
              return SliverList.builder(
                itemCount: (episodes.length / columns).ceil(),
                itemBuilder: (context, row) => _Reveal(
                  key: ValueKey((season, row)),
                  delayed: row == 1,
                  child: Padding(
                    padding: const EdgeInsets.only(bottom: 28),
                    child: Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        for (int i = row * columns; i < (row + 1) * columns; i++) ...[
                          if (i > row * columns) const SizedBox(width: gap),
                          Expanded(
                            child: i < episodes.length
                                ? _EpisodeTile(
                                    key: ValueKey(episodes[i].id),
                                    meta: meta,
                                    video: episodes[i],
                                    artwork: artwork[episodes[i].episode],
                                    playable: playable,
                                  )
                                : const SizedBox.shrink(),
                          ),
                        ],
                      ],
                    ),
                  ),
                ),
              );
            },
          ),
        ],
      ),
    );
  }
}

class _SeasonPicker extends StatelessWidget {
  const _SeasonPicker({required this.seasons, required this.season, required this.onPicked});
  final List<int> seasons;
  final int season;
  final ValueChanged<int> onPicked;

  @override
  Widget build(BuildContext context) {
    String name(int s) => s == 0 ? 'Specials' : 'Season $s';
    if (seasons.length < 2) return Text(name(season), style: Theme.of(context).textTheme.titleLarge);
    final duration = MediaQuery.disableAnimationsOf(context) ? Duration.zero : const Duration(milliseconds: 240);
    final slot = 40 + MediaQuery.textScalerOf(context).scale(14) * 5.8;
    return LayoutBuilder(
      builder: (context, constraints) {
        final fits = slot * seasons.length + 10 <= constraints.maxWidth;
        return Align(
          alignment: AlignmentDirectional.centerStart,
          child: Container(
            padding: const EdgeInsets.all(4),
            decoration: BoxDecoration(
              color: Colors.white.withValues(alpha: .065),
              borderRadius: BorderRadius.circular(32),
              border: Border.all(color: Colors.white12),
            ),
            child: fits
                ? Stack(
                    children: [
                      AnimatedPositionedDirectional(
                        duration: duration,
                        curve: Curves.easeOutCubic,
                        start: seasons.indexOf(season) * slot,
                        width: slot,
                        top: 0,
                        bottom: 0,
                        child: const DecoratedBox(
                          decoration: ShapeDecoration(color: Colors.white, shape: StadiumBorder()),
                        ),
                      ),
                      Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          for (final s in seasons)
                            SizedBox(
                              width: slot,
                              child: Semantics(
                                selected: s == season,
                                child: TextButton(
                                  onPressed: () => onPicked(s),
                                  style: TextButton.styleFrom(
                                    foregroundColor: s == season ? Colors.black : Colors.white,
                                    minimumSize: const Size(0, 38),
                                    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                                  ),
                                  child: Text(name(s)),
                                ),
                              ),
                            ),
                        ],
                      ),
                    ],
                  )
                : PopupMenuButton<int>(
                    tooltip: 'Season',
                    initialValue: season,
                    onSelected: onPicked,
                    itemBuilder: (_) => [for (final s in seasons) PopupMenuItem(value: s, child: Text(name(s)))],
                    child: Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 8),
                      child: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Flexible(child: Text(name(season), style: Theme.of(context).textTheme.titleSmall)),
                          const SizedBox(width: 8),
                          const Icon(Icons.expand_more_rounded),
                        ],
                      ),
                    ),
                  ),
          ),
        );
      },
    );
  }
}

class _SeasonWatchedButton extends StatelessWidget {
  const _SeasonWatchedButton({required this.meta, required this.episodes});

  final StremioMeta meta;
  final List<StremioVideo> episodes;

  @override
  Widget build(BuildContext context) {
    final progress = context.watch<ProgressStore>();
    if (episodes.isEmpty) return const SizedBox.shrink();
    final all = episodes.every((e) => progress.isWatched(e.id));
    return TextButton.icon(
      onPressed: () {
        final season = episodes.first.season;
        if (season != null) unawaited(context.read<HubSession>().markWatched(meta, season: season, watched: !all));
        progress.setManyWatched(meta, episodes, watched: !all);
      },
      style: TextButton.styleFrom(foregroundColor: Cinema.muted),
      icon: Icon(all ? Icons.remove_done_rounded : Icons.done_all_rounded),
      label: Text(all ? 'Mark season not watched' : 'Mark season watched'),
    );
  }
}

class _EpisodeTile extends StatelessWidget {
  final String? artwork;
  const _EpisodeTile({
    super.key,
    required this.artwork,
    required this.meta,
    required this.video,
    required this.playable,
  });

  final StremioMeta meta;
  final StremioVideo video;
  final bool playable;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final progress = context.watch<ProgressStore>();
    final entry = progress.of(video.id);
    final watched = entry?.finished ?? false;
    final released = video.released;
    final upcoming = released != null && released.isAfter(DateTime.now());
    final number = video.episode?.toString().padLeft(2, '0');
    final duration = MediaQuery.disableAnimationsOf(context) ? Duration.zero : const Duration(milliseconds: 220);
    final accent = theme.colorScheme.primary;
    final corners = BorderRadius.circular(14);

    Widget card(BuildContext context, bool active) => Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        AspectRatio(
          aspectRatio: 16 / 9,
          child: AnimatedContainer(
            duration: duration,
            foregroundDecoration: BoxDecoration(
              borderRadius: corners,
              border: Border.all(color: active ? accent : Colors.white12, width: active ? 2 : 1),
            ),
            child: ClipRRect(
              borderRadius: corners,
              child: Stack(
                fit: StackFit.expand,
                children: [
                  AnimatedScale(
                    scale: active ? 1.055 : 1,
                    duration: duration,
                    curve: Curves.easeOutCubic,
                    child: NetImage(
                      artwork,
                      fallback: NetImage(
                        meta.background ?? meta.poster,
                        fallback: DecoratedBox(
                          decoration: BoxDecoration(
                            gradient: LinearGradient(
                              begin: Alignment.topLeft,
                              end: Alignment.bottomRight,
                              colors: [accent.withValues(alpha: .25), Cinema.card],
                            ),
                          ),
                          child: Center(
                            child: Text(
                              number ?? '',
                              style: const TextStyle(fontSize: 64, fontWeight: FontWeight.w900, color: Colors.white24),
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
                  const DecoratedBox(
                    decoration: BoxDecoration(
                      gradient: LinearGradient(
                        begin: Alignment.center,
                        end: Alignment.bottomCenter,
                        colors: [Colors.transparent, Colors.black87],
                      ),
                    ),
                  ),
                  if (playable)
                    Center(
                      child: AnimatedScale(
                        duration: duration,
                        scale: active ? 1 : .8,
                        curve: Curves.easeOutCubic,
                        child: AnimatedOpacity(
                          duration: duration,
                          opacity: active ? 1 : 0,
                          child: const CircleAvatar(
                            radius: 26,
                            backgroundColor: Colors.white,
                            child: Icon(Icons.play_arrow_rounded, color: Colors.black, size: 34),
                          ),
                        ),
                      ),
                    ),
                  Positioned(
                    left: 14,
                    right: 14,
                    bottom: 12,
                    child: Row(
                      children: [
                        if (number != null) ...[
                          Text(
                            'E$number',
                            style: theme.textTheme.labelLarge?.copyWith(
                              letterSpacing: .8,
                              color: Colors.white,
                              fontWeight: FontWeight.w800,
                            ),
                          ),
                          const SizedBox(width: 12),
                        ],
                        if (released != null)
                          Expanded(
                            child: Text(
                              '${upcoming ? "Coming " : ""}${MaterialLocalizations.of(context).formatShortDate(released)}',
                              textAlign: TextAlign.end,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: theme.textTheme.labelMedium?.copyWith(color: upcoming ? accent : Colors.white70),
                            ),
                          ),
                      ],
                    ),
                  ),
                  if (entry != null && entry.resumable)
                    Align(
                      alignment: Alignment.bottomCenter,
                      child: LinearProgressIndicator(
                        value: entry.fraction,
                        minHeight: 4,
                        backgroundColor: Colors.white24,
                        color: accent,
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
        const SizedBox(height: 12),
        Text(
          video.title,
          maxLines: 2,
          overflow: TextOverflow.ellipsis,
          style: theme.textTheme.titleMedium?.copyWith(
            fontWeight: FontWeight.w700,
            color: active
                ? accent
                : watched
                ? Cinema.muted
                : Colors.white,
          ),
        ),
        if (video.overview?.isNotEmpty ?? false) ...[
          const SizedBox(height: 5),
          Text(
            video.overview!,
            maxLines: 3,
            overflow: TextOverflow.ellipsis,
            style: theme.textTheme.bodyMedium?.copyWith(color: Cinema.muted, height: 1.45),
          ),
        ],
        if (!playable) EpisodeRequestButton(meta: meta, video: video),
      ],
    );

    return Stack(
      children: [
        if (playable)
          HoverZoom(
            scale: 1,
            tooltip: 'Play ${video.title}',
            onTap: () => playTitle(context, meta: meta, video: video),
            builder: card,
          )
        else
          card(context, false),
        if (playable)
          Positioned(
            top: 8,
            right: 8,
            child: IconButton(
              tooltip: watched ? 'Mark as not watched' : 'Mark as watched',
              style: IconButton.styleFrom(
                backgroundColor: Colors.black54,
                foregroundColor: watched ? accent : Colors.white,
              ),
              icon: Icon(watched ? Icons.check_circle_rounded : Icons.check_circle_outline_rounded),
              onPressed: () {
                unawaited(context.read<HubSession>().markWatched(meta, video: video, watched: !watched));
                progress.setWatched(meta, video: video, watched: !watched);
              },
            ),
          )
        else if (watched)
          const Positioned(
            top: 12,
            right: 12,
            child: CircleAvatar(
              radius: 14,
              backgroundColor: Colors.black54,
              child: Icon(Icons.check, size: 16, color: Colors.white),
            ),
          ),
      ],
    );
  }
}
