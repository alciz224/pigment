import 'dart:async';

import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'classeur.dart';
import 'composants.dart';
import 'ecrans/accueil.dart';
import 'ecrans/connexion.dart';
import 'ecrans/relier.dart';
import 'mise_a_jour.dart';
import 'telephone.dart';
import 'theme.dart';

void main() {
  runApp(Application(ouvrir: () => Telephone.ouvrir(CoffreAndroid(), installateur: InstallateurAndroid())));
}

const _rythme = Duration(seconds: 30);

/// Android vient de trouver un Wi-Fi (`MainActivity.kt`) : peut-être celui de l'école.
const canalWifi = MethodChannel('gn.pigment/wifi');

class Application extends StatelessWidget {
  const Application({super.key, required this.ouvrir, this.clarte, this.rythme = _rythme});

  final Future<Telephone> Function() ouvrir;

  /// Clair ou sombre comme le téléphone ; imposé par les essais seulement.
  final ThemeMode? clarte;

  /// Entre deux essais d'atteindre l'école ; raccourci par les essais seulement.
  final Duration rythme;

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: 'Pigment',
    debugShowCheckedModeBanner: false,
    theme: theme(Brightness.light),
    darkTheme: theme(Brightness.dark),
    themeMode: clarte ?? ThemeMode.system,
    locale: const Locale('fr'),
    supportedLocales: const [Locale('fr')],
    localizationsDelegates: GlobalMaterialLocalizations.delegates,
    home: _Ouverture(ouvrir, rythme),
  );
}

/// Lit ce que le téléphone garde, puis montre la page qui convient.
class _Ouverture extends StatefulWidget {
  const _Ouverture(this.ouvrir, this.rythme);
  final Future<Telephone> Function() ouvrir;
  final Duration rythme;

  @override
  State<_Ouverture> createState() => _OuvertureState();
}

class _OuvertureState extends State<_Ouverture> with WidgetsBindingObserver {
  Telephone? _t;
  bool _panne = false;
  Timer? _minuteur;
  Type? _page;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    canalWifi.setMethodCallHandler((_) async {
      if (mounted) unawaited(_t?.synchroniser());
    });
    _ouvrir();
  }

  Future<void> _ouvrir() async {
    setState(() => _panne = false);
    try {
      final t = await widget.ouvrir();
      if (!mounted) return t.dispose();
      t.addListener(_change);
      setState(() => _t = t);
      _reprendre();
    } on Exception {
      if (mounted) setState(() => _panne = true);
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _minuteur?.cancel();
    _t
      ?..removeListener(_change)
      ..dispose();
    super.dispose();
  }

  /// L'application est devant : on passe à l'école, puis toutes les 30 secondes tant qu'un appel
  /// attend (ou toutes les 5 minutes, pour un carnet frais).
  void _reprendre() {
    _minuteur?.cancel();
    final t = _t;
    if (t == null) return;
    unawaited(t.synchroniser());
    var tours = 0;
    _minuteur = Timer.periodic(widget.rythme, (_) {
      tours++;
      if (t.enAttente > 0 || t.reseau == Reseau.horsDePortee || tours % 10 == 0) {
        unawaited(t.synchroniser());
      }
    });
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState etat) {
    if (etat == AppLifecycleState.resumed) {
      _reprendre();
    } else if (etat == AppLifecycleState.paused) {
      _minuteur?.cancel();
    }
  }

  void _change() => setState(() {});

  Widget _choisir(Telephone t) {
    final e = t.ecole;
    if (e == null || e.cle == null) return Relier(t);
    if (e.personne == null) return Connexion(t);
    return Accueil(t);
  }

  @override
  Widget build(BuildContext context) {
    final t = _t;
    final Widget page;
    if (_panne) {
      page = Scaffold(
        body: Center(
          child: Vide(
            LucideIcons.lock,
            "Ce téléphone n'a pas pu ouvrir ses fichiers protégés. Rien n'est effacé.",
            action: 'Réessayer',
            geste: _ouvrir,
          ),
        ),
      );
    } else if (t == null) {
      page = const Scaffold(body: SizedBox.expand());
    } else {
      page = _choisir(t);
      // Le téléphone n'est plus relié, la personne est sortie ou entrée : les pages ouvertes
      // par-dessus n'ont plus de sens.
      if (_page != null && _page != page.runtimeType) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted) Navigator.of(context).popUntil((r) => r.isFirst);
        });
      }
      _page = page.runtimeType;
    }
    final sombre = Theme.of(context).brightness == Brightness.dark;
    return AnnotatedRegion(
      value: sombre ? SystemUiOverlayStyle.light : SystemUiOverlayStyle.dark,
      child: page,
    );
  }
}
