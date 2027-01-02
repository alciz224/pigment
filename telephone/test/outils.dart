/// Conduire l'application dans un essai : de vraies attentes, de vrais textes, des images.
library;

import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:telephone/classeur.dart';
import 'package:telephone/composants.dart';
import 'package:telephone/main.dart';
import 'package:telephone/mise_a_jour.dart';
import 'package:telephone/telephone.dart';

import 'faux_serveur.dart';

final _image = GlobalKey();

/// Un essai en temps réel, sur de vraies prises réseau.
Future<void> preparer() async {
  LiveTestWidgetsFlutterBinding.ensureInitialized();
  HttpOverrides.global = null;
  await chargerLesLettres();
}

/// Les lettres d'Android (Roboto) et les icônes : sans elles, l'essai écrit des carrés.
Future<void> chargerLesLettres() async {
  final flutter = File(Platform.resolvedExecutable).parent.parent.parent.parent.parent.parent;
  final dossiers = [
    Directory('${flutter.path}/bin/cache/artifacts/material_fonts'),
    Directory('${Platform.environment['FLUTTER_ROOT']}/bin/cache/artifacts/material_fonts'),
  ];
  final ou = dossiers.firstWhere((d) => d.existsSync());
  final roboto = FontLoader('Roboto');
  for (final f in ou.listSync().whereType<File>().where((f) => f.path.contains('Roboto-'))) {
    roboto.addFont(f.readAsBytes().then((o) => ByteData.sublistView(o)));
  }
  await roboto.load();
  final icone = LucideIcons.check;
  final lucide = FontLoader('packages/${icone.fontPackage}/${icone.fontFamily}')
    ..addFont(rootBundle.load('packages/${icone.fontPackage}/assets/lucide.ttf'));
  await lucide.load();
}

/// L'heure du téléphone pendant l'essai.
DateTime heure = DateTime.utc(2026, 11, 2, 8, 5);

/// Jusqu'à la liste du jour.
Future<(FauxServeur, CoffreDEssai)> entrer(
  WidgetTester t, {
  ThemeMode? clarte,
  FauxServeur? serveur,
  Installateur? installateur,
  Duration rythme = const Duration(seconds: 1),
  String accueil = 'Lundi 2 novembre 2026',
}) async {
  final s = serveur ?? (await t.runAsync(FauxServeur.ouvrir))!;
  addTearDown(s.fermer);
  final c = CoffreDEssai();
  await t.ouvrir(c, heure: () => heure, clarte: clarte, rythme: rythme, installateur: installateur);
  await t.toucher('Taper le code');
  await t.taper("Adresse du serveur de l'école", s.adresse.replaceFirst('http://', ''));
  await t.taper("Code affiché à l'école", 'ABCD2345');
  await t.toucher('Relier');
  await t.voir('Entrer avec votre compte');
  await t.taper('Téléphone ou nom de connexion', 'fanta');
  await t.taper('Mot de passe', 'secret');
  await t.toucher('Entrer');
  await t.voir(accueil);
  return (s, c);
}

/// Ce texte tel quel ; une espace insécable compte comme une espace.
Finder dit(String texte) =>
    find.byWidgetPredicate((w) => w is Text && _ordinaire(w) == texte, description: '« $texte »');

String _ordinaire(Text t) => (t.data ?? '').replaceAll('\u00a0', ' ');

extension Conduire on WidgetTester {
  /// Un téléphone de `largeur` × `hauteur` points.
  Future<void> taille(double largeur, double hauteur, {double lettres = 1}) async {
    await binding.setSurfaceSize(Size(largeur, hauteur));
    view.physicalSize = Size(largeur, hauteur) * view.devicePixelRatio;
    platformDispatcher.textScaleFactorTestValue = lettres;
    addTearDown(() async {
      await binding.setSurfaceSize(null);
      view.reset();
      platformDispatcher.clearAllTestValues();
    });
  }

  Future<void> ouvrir(
    Coffre coffre, {
    DateTime Function()? heure,
    ThemeMode? clarte,
    Duration rythme = const Duration(seconds: 1),
    Installateur? installateur,
  }) async {
    await pumpWidget(
      RepaintBoundary(
        key: _image,
        child: Application(
          key: UniqueKey(),
          clarte: clarte,
          rythme: rythme,
          ouvrir: () => Telephone.ouvrir(coffre, installateur: installateur, maintenant: heure),
        ),
      ),
    );
    await pump();
  }

  /// L'application passe derrière, puis revient devant : elle repasse à l'école.
  Future<void> reprendre() async {
    revenir();
    await calmer();
  }

  /// [reprendre], sans rien dessiner encore.
  void revenir() {
    for (final e in [AppLifecycleState.inactive, AppLifecycleState.hidden, AppLifecycleState.paused]) {
      binding.handleAppLifecycleStateChanged(e);
    }
    for (final e in [AppLifecycleState.hidden, AppLifecycleState.inactive, AppLifecycleState.resumed]) {
      binding.handleAppLifecycleStateChanged(e);
    }
  }

  /// Attendre pour de vrai (réseau, fichiers) que quelque chose paraisse.
  Future<void> attendre(Finder f, {int secondes = 15}) async {
    final fin = DateTime.now().add(Duration(seconds: secondes));
    while (f.evaluate().isEmpty) {
      if (DateTime.now().isAfter(fin)) {
        final vus = [for (final t in widgetList<Text>(find.byType(Text))) t.data ?? '…'];
        fail('Jamais vu : $f\nÀ l\'écran : ${vus.join(' | ')}');
      }
      await pump(const Duration(milliseconds: 40));
    }
    await calmer();
  }

  /// Attendre que quelque chose ne soit plus là.
  Future<void> perdre(Finder f, {int secondes = 15}) async {
    final fin = DateTime.now().add(Duration(seconds: secondes));
    while (f.evaluate().isNotEmpty) {
      if (DateTime.now().isAfter(fin)) fail('Toujours là : $f');
      await pump(const Duration(milliseconds: 40));
    }
    await calmer();
  }

  Future<void> voir(String texte) =>
      attendre(find.byWidgetPredicate((w) => w is Text && _ordinaire(w).contains(texte)));

  /// Laisser finir les mouvements, sans attendre une roue qui tourne sans fin.
  Future<void> calmer() async {
    for (var i = 0; i < 12; i++) {
      await pump(const Duration(milliseconds: 35));
      if (binding.transientCallbackCount == 0) return;
    }
  }

  /// Comme un doigt : on fait défiler la page jusqu'à voir, puis on appuie.
  Future<void> montrer(Finder f) async {
    for (var i = 0; i < 12 && f.hitTestable().evaluate().isEmpty; i++) {
      if (f.evaluate().isNotEmpty) {
        await ensureVisible(f.last);
      } else if (find.byType(ListView).hitTestable().evaluate().isNotEmpty) {
        await drag(find.byType(ListView).hitTestable().last, const Offset(0, -150));
      }
      await calmer();
    }
  }

  /// Rend la main à l'instant où [f] peut se toucher. Sur un téléphone, le clavier va et vient à son
  /// rythme et recouvre un bouton entre deux images : aucune ne se dessine entre ce retour et le geste.
  Future<Finder> _sousLeDoigt(Finder f) async {
    for (final fin = DateTime.now().add(const Duration(seconds: 15)); ;) {
      await calmer();
      await montrer(f);
      if (f.hitTestable().evaluate().isNotEmpty) return f.hitTestable().last;
      if (DateTime.now().isAfter(fin)) await attendre(f.hitTestable(), secondes: 0);
    }
  }

  Future<void> toucher(String texte) async {
    await tap(await _sousLeDoigt(find.text(texte)));
    await calmer();
  }

  /// « Absent » sur la ligne de cet élève.
  Future<void> dire(String eleve, String etat) async {
    await tap(await _sousLeDoigt(find.bySemanticsLabel('$etat, $eleve')));
    await calmer();
  }

  Future<void> taper(String etiquette, String texte) async {
    final champ = find.descendant(
      of: find.byWidgetPredicate((w) => w is Champ && w.etiquette == etiquette),
      matching: find.byType(TextField),
    );
    await montrer(champ);
    await enterText(champ, texte);
    await calmer();
  }

  /// Une image de ce que l'application dessine, si l'essai en demande.
  Future<void> photo(String nom) async {
    final ou = Platform.environment['PIGMENT_CAPTURES'] ?? '';
    if (ou.isEmpty) return;
    await runAsync(() async {
      final b = _image.currentContext!.findRenderObject()! as RenderRepaintBoundary;
      final image = await b.toImage(pixelRatio: 2);
      final o = await image.toByteData(format: ui.ImageByteFormat.png);
      await File('$ou/$nom.png').writeAsBytes(Uint8List.sublistView(o!));
    });
  }
}

/// La feuille de notes : la case d'un élève, et le clavier.
extension Noter on WidgetTester {
  /// Les maths du CM2 A, la première classe de la page.
  Future<void> ouvrirLesMaths() async {
    final maths = find.text('Mathématiques');
    for (final fin = DateTime.now().add(const Duration(seconds: 15)); ;) {
      await calmer();
      if (maths.evaluate().isEmpty && find.byType(ListView).evaluate().isNotEmpty) {
        await drag(find.byType(ListView).last, const Offset(0, -150));
      } else if (maths.evaluate().isNotEmpty) {
        await ensureVisible(maths.first);
        await calmer();
        if (maths.first.hitTestable().evaluate().isNotEmpty) break;
      }
      if (DateTime.now().isAfter(fin)) await attendre(maths.first.hitTestable(), secondes: 0);
    }
    await tap(maths.first);
    await calmer();
  }

  Finder caseDe(String eleve) => find.descendant(
    of: find.byWidgetPredicate((w) => w is Semantics && w.properties.label == 'Note, $eleve'),
    matching: find.byType(TextField),
  );

  String noteTapee(String eleve) => widget<TextField>(caseDe(eleve)).controller!.text;

  Future<void> noter(String eleve, String note) async {
    await montrer(caseDe(eleve));
    await enterText(caseDe(eleve), note);
    await calmer();
  }

  /// Dans la case où est le curseur.
  Future<void> ecrire(String note) async {
    await enterText(find.byWidgetPredicate((w) => w is TextField && w.focusNode?.hasFocus == true), note);
    await calmer();
  }

  Future<void> suivant() async {
    await testTextInput.receiveAction(TextInputAction.next);
    await calmer();
  }

  Future<void> fermerLeClavier() async {
    FocusManager.instance.primaryFocus?.unfocus();
    await calmer();
  }

  Future<void> retour() async {
    await binding.handlePopRoute();
    await calmer();
  }
}
