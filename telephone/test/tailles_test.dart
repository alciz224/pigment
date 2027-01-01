/// Petits écrans, grandes lettres, téléphone couché.
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'outils.dart';

void main() {
  LiveTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(preparer);
  setUp(() => heure = DateTime.utc(2026, 11, 2, 8, 5));

  // Un débordement fait échouer l'essai : le plus petit téléphone, les plus grandes lettres.
  for (final (largeur, hauteur, lettres, clarte) in [
    (320.0, 568.0, 1.0, ThemeMode.light),
    (360.0, 640.0, 2.0, ThemeMode.dark),
    (740.0, 360.0, 1.3, ThemeMode.light),
  ]) {
    testWidgets('rien ne déborde à $largeur × $hauteur, lettres × $lettres', (t) async {
      await t.taille(largeur, hauteur, lettres: lettres);
      await entrer(t, clarte: clarte);
      await t.photo('petit-${largeur.toInt()}-accueil');
      await t.toucher('CM2 A');
      await t.dire('CAMARA Mamadou Lamarana', 'Retard');
      await t.photo('petit-${largeur.toInt()}-feuille');
      await t.toucher("Enregistrer l'appel");
      await t.attendre(find.text('Matin : fait par fanta à 08:05'));
      await t.tap(find.byTooltip('Menu'));
      await t.calmer();
      await t.toucher('Écoles');
      await t.voir('Relier une autre école');
    });
  }
}
