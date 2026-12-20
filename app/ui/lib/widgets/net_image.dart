import 'package:cached_network_image/cached_network_image.dart';
import 'package:file/file.dart' hide FileSystem;
import 'package:file/local.dart';
import 'package:flutter/material.dart';
import 'package:flutter_cache_manager/flutter_cache_manager.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';

const _artKey = 'couchmates_art';

/// Posters, backdrops, thumbnails and logos, kept on disk so they show at once
/// on the next visit and on the next start. Artwork URLs rarely change, so
/// they stay a month; the oldest go first past [maxNrOfCacheObjects].
final artCache = CacheManager(
  Config(_artKey, stalePeriod: const Duration(days: 30), maxNrOfCacheObjects: 2000, fileSystem: _ArtFiles()),
);

/// The pictures live in the app's cache folder (on Windows under
/// %LOCALAPPDATA%), not the temp folder that Disk Cleanup empties. The folder
/// is found on first use, so a failure there fails that picture only.
class _ArtFiles implements FileSystem {
  Future<Directory>? _dir;

  Future<Directory> _open() async {
    final base = await getApplicationCacheDirectory();
    return const LocalFileSystem().directory(p.join(base.path, _artKey)).create(recursive: true);
  }

  @override
  Future<File> createFile(String name) async {
    var dir = await (_dir ??= _open());
    if (!await dir.exists()) dir = await (_dir = _open());
    return dir.childFile(name);
  }
}

bool _isWeb(String? url) => url != null && (url.startsWith('http://') || url.startsWith('https://'));

/// An image provider for [url] that goes through [artCache].
ImageProvider artProvider(String url) => CachedNetworkImageProvider(url, cacheManager: artCache);

/// Fetches [url] into the caches ahead of time, such as the hero's next title.
Future<void> precacheArt(BuildContext context, String? url) async {
  if (!_isWeb(url)) return;
  await precacheImage(artProvider(url!), context, onError: (_, _) {});
}

/// A network image, cached on disk, with a soft pulsing [ArtSkeleton] while it
/// loads and [fallback] when it's missing or fails.
class NetImage extends StatelessWidget {
  const NetImage(this.url, {super.key, this.fit = BoxFit.cover, this.fallback, this.alignment = Alignment.center});

  final String? url;
  final BoxFit fit;

  /// Shown when there's no picture or it fails. Defaults to a plain tile.
  final Widget? fallback;
  final Alignment alignment;

  @override
  Widget build(BuildContext context) {
    final failed = fallback ?? ColoredBox(color: Theme.of(context).colorScheme.surfaceContainerHighest);
    final u = url;
    if (!_isWeb(u)) return failed;
    return CachedNetworkImage(
      imageUrl: u!,
      cacheManager: artCache,
      fit: fit,
      alignment: alignment,
      // A changing URL (the rotating hero) keeps the old picture until the new
      // one is ready, instead of flashing the skeleton.
      useOldImageOnUrlChange: true,
      fadeInDuration: const Duration(milliseconds: 220),
      fadeOutDuration: const Duration(milliseconds: 120),
      placeholder: (_, _) => const ArtSkeleton(),
      errorWidget: (_, _, _) => failed,
    );
  }
}

/// A logo artwork image (cached) that shows [fallback], usually the title as
/// text, while it loads and if it fails, so the layout never jumps to empty.
class LogoImage extends StatelessWidget {
  const LogoImage(this.url, {super.key, required this.fallback, this.alignment = Alignment.centerLeft, this.label});

  final String url;
  final Widget fallback;
  final Alignment alignment;
  final String? label;

  @override
  Widget build(BuildContext context) => Image(
    image: artProvider(url),
    fit: BoxFit.contain,
    alignment: alignment,
    semanticLabel: label,
    gaplessPlayback: true,
    errorBuilder: (_, _, _) => fallback,
    frameBuilder: (_, child, frame, wasSync) => wasSync || frame != null ? child : fallback,
  );
}

/// The loading placeholder: the tile colour, breathing gently for a while.
/// Still when the system asks for less motion.
class ArtSkeleton extends StatefulWidget {
  const ArtSkeleton({super.key});

  @override
  State<ArtSkeleton> createState() => _ArtSkeletonState();
}

class _ArtSkeletonState extends State<ArtSkeleton> with SingleTickerProviderStateMixin {
  late final AnimationController _pulse = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 1100),
  );

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (MediaQuery.maybeDisableAnimationsOf(context) ?? false) {
      _pulse.stop();
    } else if (!_pulse.isAnimating) {
      // A picture that takes longer than ~10 s is likely stuck: rest then,
      // rather than keep redrawing.
      _pulse.repeat(reverse: true, count: 9);
    }
  }

  @override
  void dispose() {
    _pulse.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final from = scheme.surfaceContainerHigh;
    final to = scheme.surfaceContainerHighest;
    return AnimatedBuilder(
      animation: _pulse,
      builder: (_, _) => ColoredBox(color: Color.lerp(from, to, Curves.easeInOut.transform(_pulse.value))!),
    );
  }
}
