import 'dart:math' as math;

import 'package:couchmates_core/couchmates_core.dart';
import 'package:flutter/material.dart';
import 'package:provider/provider.dart';

import '../services/prefs_session_store.dart';
import '../widgets/couch_mark.dart';

class SignInScreen extends StatefulWidget {
  const SignInScreen({super.key});

  @override
  State<SignInScreen> createState() => _SignInScreenState();
}

class _SignInScreenState extends State<SignInScreen> {
  final _hub = TextEditingController();
  final _username = TextEditingController();
  final _password = TextEditingController();
  final _form = GlobalKey<FormState>();
  bool _busy = false;
  bool _showPassword = false;
  String? _error;

  @override
  void initState() {
    super.initState();
    _error = context.read<HubSession>().problem;
    PrefsSessionStore.lastUsed().then((last) {
      if (!mounted) return;
      if (_hub.text.isEmpty) _hub.text = last.hub ?? '';
      if (_username.text.isEmpty) _username.text = last.username ?? '';
    });
  }

  @override
  void dispose() {
    _hub.dispose();
    _username.dispose();
    _password.dispose();
    super.dispose();
  }

  Future<void> _submit() async {
    if (_busy || !(_form.currentState?.validate() ?? false)) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await context.read<HubSession>().signIn(address: _hub.text, username: _username.text, password: _password.text);
    } on HubException catch (e) {
      if (mounted) setState(() => _error = e.message);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final still = MediaQuery.disableAnimationsOf(context);
    final border = OutlineInputBorder(
      borderRadius: BorderRadius.circular(14),
      borderSide: BorderSide(color: colors.outlineVariant),
    );
    InputDecoration field(String name, IconData icon, {String? hint, Widget? action}) => InputDecoration(
      labelText: name,
      hintText: hint,
      prefixIcon: Icon(icon, size: 20),
      prefixIconConstraints: const BoxConstraints(minWidth: 54),
      suffixIcon: action,
      filled: true,
      fillColor: colors.surfaceContainerLow,
      enabledBorder: border,
      border: border,
      focusedBorder: border.copyWith(borderSide: BorderSide(color: colors.primary, width: 1.6)),
    );

    final form = Form(
      key: _form,
      child: AutofillGroup(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                const ExcludeSemantics(child: CouchMark(size: 50)),
                const SizedBox(width: 12),
                Flexible(child: Text('Couchmates', style: theme.textTheme.headlineMedium)),
              ],
            ),
            const SizedBox(height: 12),
            Text(
              'Sign in with the details your admin sent you.',
              style: theme.textTheme.bodyLarge?.copyWith(color: colors.onSurfaceVariant),
            ),
            const SizedBox(height: 32),
            TextFormField(
              controller: _hub,
              decoration: field('Hub address', Icons.dns_outlined, hint: 'hub.example.com'),
              keyboardType: TextInputType.url,
              autocorrect: false,
              textInputAction: TextInputAction.next,
              validator: (v) => parseHubAddress(v ?? '') == null ? 'Enter the Hub address.' : null,
            ),
            const SizedBox(height: 18),
            TextFormField(
              controller: _username,
              decoration: field('Username', Icons.person_outline_rounded),
              autocorrect: false,
              autofillHints: const [AutofillHints.username],
              textInputAction: TextInputAction.next,
              validator: (v) => normalizeUsername(v ?? '') == null ? 'Enter your username.' : null,
            ),
            const SizedBox(height: 18),
            TextFormField(
              controller: _password,
              decoration: field(
                'Password',
                Icons.lock_outline_rounded,
                action: IconButton(
                  tooltip: _showPassword ? 'Hide password' : 'Show password',
                  icon: Icon(_showPassword ? Icons.visibility_off_outlined : Icons.visibility_outlined, size: 20),
                  onPressed: () => setState(() => _showPassword = !_showPassword),
                ),
              ),
              obscureText: !_showPassword,
              autofillHints: const [AutofillHints.password],
              onFieldSubmitted: (_) => _submit(),
              validator: (v) => (v ?? '').isEmpty ? 'Enter your password.' : null,
            ),
            if (_error != null) ...[
              const SizedBox(height: 14),
              Semantics(
                liveRegion: true,
                child: Text(_error!, style: TextStyle(color: colors.error)),
              ),
            ],
            const SizedBox(height: 26),
            FilledButton(
              onPressed: _busy ? null : _submit,
              style: FilledButton.styleFrom(
                minimumSize: const Size.fromHeight(54),
                shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(14)),
                textStyle: theme.textTheme.titleMedium,
              ),
              child: _busy
                  ? SizedBox.square(
                      dimension: 20,
                      child: CircularProgressIndicator(
                        strokeWidth: 2,
                        color: colors.onSurfaceVariant,
                        semanticsLabel: 'Signing in',
                      ),
                    )
                  : const Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Flexible(child: Text('Sign in')),
                        SizedBox(width: 10),
                        Icon(Icons.arrow_forward_rounded, size: 20),
                      ],
                    ),
            ),
          ],
        ),
      ),
    );
    return Scaffold(
      body: LayoutBuilder(
        builder: (context, constraints) {
          final wide = constraints.maxWidth >= 860 && constraints.maxHeight >= 480;
          return Row(
            children: [
              if (wide) const Expanded(flex: 11, child: _LakeView()),
              Expanded(
                flex: 10,
                child: SafeArea(
                  child: Center(
                    child: SingleChildScrollView(
                      padding: EdgeInsets.all(wide ? 40 : 24),
                      child: ConstrainedBox(
                        constraints: const BoxConstraints(maxWidth: 380),
                        child: TweenAnimationBuilder<double>(
                          tween: Tween(begin: still ? 1.0 : 0.0, end: 1.0),
                          curve: Curves.easeOutCubic,
                          duration: still ? Duration.zero : const Duration(milliseconds: 450),
                          builder: (context, t, child) => Transform.translate(
                            offset: Offset(0, 14 * (1 - t)),
                            child: Opacity(opacity: t, child: child),
                          ),
                          child: form,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ],
          );
        },
      ),
    );
  }
}

/// An illustrated backdrop. Pan the cached painting slightly with the pointer,
/// without asking the form or the landscape to repaint on each frame.
class _LakeView extends StatefulWidget {
  const _LakeView();

  @override
  State<_LakeView> createState() => _LakeViewState();
}

class _LakeViewState extends State<_LakeView> {
  Offset _pan = Offset.zero;

  @override
  Widget build(BuildContext context) {
    final still = MediaQuery.disableAnimationsOf(context);
    return ClipRect(
      child: MouseRegion(
        onExit: still ? null : (_) => setState(() => _pan = Offset.zero),
        onHover: still
            ? null
            : (event) {
                final size = context.size!;
                setState(
                  () => _pan = Offset(
                    10 - 20 * event.localPosition.dx / size.width,
                    7 - 14 * event.localPosition.dy / size.height,
                  ),
                );
              },
        child: Stack(
          fit: StackFit.expand,
          children: [
            Positioned.fill(
              left: -12,
              right: -12,
              top: -14,
              bottom: -14,
              child: TweenAnimationBuilder<Offset>(
                duration: still ? Duration.zero : const Duration(milliseconds: 650),
                curve: Curves.easeOutCubic,
                tween: Tween(begin: still ? Offset.zero : const Offset(0, 12), end: still ? Offset.zero : _pan),
                builder: (context, offset, child) => Transform.translate(offset: offset, child: child),
                child: const RepaintBoundary(child: CustomPaint(painter: _MoonlitLake())),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _MoonlitLake extends CustomPainter {
  const _MoonlitLake();

  @override
  void paint(Canvas canvas, Size size) {
    final random = math.Random(32);
    final w = size.width, h = size.height, unit = size.shortestSide;
    final moon = Offset(w * .57, h * .365);
    final water = h * .64;
    final paint = Paint();
    void wash(Rect area, Gradient gradient) {
      canvas.drawRect(area, Paint()..shader = gradient.createShader(area));
    }

    wash(
      Offset.zero & size,
      const LinearGradient(
        begin: Alignment.topCenter,
        end: Alignment.bottomCenter,
        colors: [
          Color(0xff090d29),
          Color(0xff243778),
          Color(0xff877dce),
          Color(0xffffb9a2),
          Color(0xff495498),
          Color(0xff0e1432),
        ],
        stops: [0, .28, .48, .60, .7, 1],
      ),
    );
    for (var i = 0; i < 200; i++) {
      final y = random.nextDouble() * .45;
      paint.color = Colors.white.withValues(alpha: (1 - y * 2) * random.nextDouble());
      canvas.drawCircle(Offset(random.nextDouble() * w, h * y), .25 + random.nextDouble() * .96, paint);
    }
    wash(
      Rect.fromCircle(center: moon, radius: unit * .37),
      const RadialGradient(colors: [Color(0xa3ffdbc4), Color(0x53ffbcb6), Color(0x00ffbcb6)], stops: [0, .3, 1]),
    );
    canvas.drawCircle(moon, .102 * unit, paint..color = const Color(0xffffe8cf));

    // Irregular ridgelines recede into warm haze at the horizon.
    void ridge(Color color, List<double> heights) {
      final path = Path()..moveTo(0, water);
      for (var i = 0; i <= 320; i++) {
        final pos = i / 320 * (heights.length - 1);
        final left = pos.floor();
        final top = heights[left] + (heights[pos.ceil()] - heights[left]) * (pos - left);
        final detail = .006 * math.sin(i * .4) + .013 * math.sin(i * .12) + random.nextDouble() * .006;
        path.lineTo(i / 320 * w, (top + detail) * h);
      }
      path.lineTo(w, water);
      canvas.drawPath(path..close(), paint..color = color);
    }

    ridge(const Color(0xff8673ac), [.45, .42, .47, .52, .49, .40, .47, .45, .51, .47, .45, .42]);
    ridge(const Color(0xff544e91), [.49, .45, .54, .56, .53, .56, .5, .47, .44, .48]);
    ridge(const Color(0xff353e78), [.42, .48, .51, .57, .59, .57, .55, .51, .45]);
    ridge(const Color(0xff1d2853), [.47, .54, .56, .60, .63, .58, .57, .54]);
    for (var i = 0; i < 760; i++) {
      final y = random.nextDouble();
      final x = random.nextDouble() * w;
      final shimmer = (x - moon.dx).abs() < (.02 + y * .19) * unit * random.nextDouble();
      paint.color = (shimmer ? const Color(0xffffd9b2) : const Color(0xffa5beff)).withValues(
        alpha: (1 - y) * random.nextDouble() * (shimmer ? .95 : .28),
      );
      canvas.drawRect(
        Rect.fromCenter(
          center: Offset(x, water + y * .28 * h),
          width: unit * (.008 + random.nextDouble() * .065),
          height: .6 + y * 1.5,
        ),
        paint,
      );
    }

    // Silhouettes of overlapping fir trees framing the water.
    void forest(Color color, double base, double scale) {
      paint.color = color;
      for (var i = 0; i <= 100; i++) {
        final x = w * i / 100;
        final edge = math.pow((x / w - .54).abs() * 1.8, 3).toDouble();
        final height = (.038 + random.nextDouble() * .11 + edge * scale * (.28 + .72 * random.nextDouble())) * h;
        final y = (base - edge * .12) * h;
        final trunk = Path()..moveTo(x, y - height);
        for (final side in [-1, 1]) {
          trunk.moveTo(x, y - height);
          for (var j = 1; j <= 14; j++) {
            final t = j / 14;
            final span = height * (.018 + .15 * t) * (.6 + .4 * random.nextDouble()) * side;
            trunk.lineTo(x + span, y - height + height * t);
            trunk.lineTo(x + span * .35, y - height + height * (t - .028));
          }
          trunk.lineTo(x, y);
          trunk.close();
        }
        canvas.drawPath(trunk, paint);
        canvas.drawRect(Rect.fromLTRB(x - w * .006, y - height * .29, x + w * .006, h), paint);
      }
    }

    forest(const Color(0xff172049), .96, .33);
    forest(const Color(0xff0a1028), 1.03, .49);
  }

  @override
  bool shouldRepaint(_MoonlitLake oldDelegate) => false;
}
