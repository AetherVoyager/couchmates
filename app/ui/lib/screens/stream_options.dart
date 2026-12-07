import '../mpv/mpv.dart' as mpv;

/// mpv options for streaming over the network, set before a file opens.
///
/// - A bigger demuxer cache rides out slow patches of a Telegram-backed
///   stream, and the back buffer makes short seeks back (a party catching up,
///   "what did they say?") instant instead of a new request.
/// - FFmpeg's HTTP reconnect options reopen a dropped connection at the same
///   byte offset instead of ending playback. A shorter network timeout makes a
///   dead connection fail (and so reconnect) after 20 s instead of mpv's 60 s.
///
/// The reconnect options only affect http(s); local files ignore them.
const streamOptions = <String, String>{
  'demuxer-max-bytes': '400MiB',
  'demuxer-max-back-bytes': '150MiB',
  'network-timeout': '20',
  'stream-lavf-o': 'reconnect=1,reconnect_streamed=1,reconnect_on_network_error=1,reconnect_delay_max=10',
};

/// Applies [streamOptions] to [player]. One option mpv rejects (an older
/// build without a key) doesn't stop the rest or playback.
Future<void> applyStreamOptions(mpv.Player player) async {
  for (final MapEntry(:key, :value) in streamOptions.entries) {
    try {
      await player.setProperty(key, value);
    } catch (_) {}
  }
}
