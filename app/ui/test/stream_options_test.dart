import 'package:couchmates/mpv/mpv.dart' as mpv;
import 'package:couchmates/screens/stream_options.dart';
import 'package:flutter_test/flutter_test.dart';

/// Records property writes; rejects one key like an older mpv would.
class _FakePlayer implements mpv.Player {
  final set = <String, String>{};

  @override
  Future<void> setProperty(String name, String value) async {
    if (name == 'network-timeout') throw Exception('unknown property');
    set[name] = value;
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  test('stream options set the cache and reconnect, and survive a rejected key', () async {
    final player = _FakePlayer();
    await applyStreamOptions(player);
    expect(player.set['demuxer-max-bytes'], '400MiB');
    expect(player.set['demuxer-max-back-bytes'], '150MiB');
    expect(player.set['stream-lavf-o'], contains('reconnect=1'));
    expect(player.set['stream-lavf-o'], contains('reconnect_on_network_error=1'));
    expect(player.set.containsKey('network-timeout'), isFalse);
  });
}
