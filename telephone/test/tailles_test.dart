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
      await t.attendre(dit('Matin : fait par fanta à 08:05'));
      await t.toucher('Notes');
      await t.voir('Vos notes');
      await t.photo('petit-${largeur.toInt()}-notes');
      await t.ouvrirLesMaths();
      await t.toucher('Nouvelle évaluation');
      await t.photo('petit-${largeur.toInt()}-creation');
      await t.toucher('Saisir les notes');
      await t.noter('CAMARA Mamadou Lamarana', '25');
      await t.dire('DIALLO Kadiatou', 'Absent justifié');
      await t.toucher('Enregistrer');
      await t.voir('Une note est à corriger');
      await t.photo('petit-${largeur.toInt()}-saisie');
      await t.noter('CAMARA Mamadou Lamarana', '15');
      await t.toucher('Enregistrer');
      await t.voir('Devoir du 02/11/2026');
      await t.retour();
      await t.tap(find.byTooltip('Menu'));
      await t.calmer();
      await t.toucher('Écoles');
      await t.voir('Relier une autre école');
    });
  }
}
