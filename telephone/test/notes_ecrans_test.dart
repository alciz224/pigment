/// D-121, avec les écrans : choisir un cours, créer une évaluation, taper les notes.
library;

import 'package:flutter_test/flutter_test.dart' hide Evaluation;
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:telephone/modele.dart';

import 'faux_serveur.dart';
import 'outils.dart';

void main() {
  LiveTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(preparer);
  setUp(() => heure = DateTime.utc(2026, 11, 2, 8, 5));

  testWidgets('sans réseau : créer une évaluation, taper les notes, et elles partent au retour', (t) async {
    await t.taille(360, 740);
    final (s, _) = await entrer(t);
    await t.toucher('Notes');
    await t.voir('1 cours sur 3 attend des notes.');
    await t.photo('notes-1-cours');
    final port = s.port;
    await t.runAsync(s.fermer);
    await t.ouvrirLesMaths();
    await t.voir('1er trimestre');
    await t.photo('notes-2-cours');
    await t.toucher('Nouvelle évaluation');
    await t.voir('Lundi 2 novembre 2026'.toLowerCase());
    expect(find.text('Du 01/10/2026 au 20/12/2026'), findsOneWidget);
    await t.toucher('Composition');
    await t.taper('Titre (facultatif)', 'Les fractions');
    await t.photo('notes-3-creation');
    await t.toucher('Saisir les notes');
    await t.voir('Composition · 1er trimestre');
    expect(find.text('02/11/2026 · sur 20 · Les fractions'), findsOneWidget);
    expect(find.text('ZOUMANIGUI Paul'), findsNothing, reason: 'parti le 12 octobre');
    await t.noter('BAH Aïssatou', '14,5');
    await t.suivant();
    await t.ecrire('25');
    await t.voir('Une note entre 0 et 20');
    await t.photo('notes-4-faute');
    await t.toucher('Enregistrer');
    await t.voir('Une note est à corriger : CAMARA Mamadou Lamarana.');
    await t.noter('CAMARA Mamadou Lamarana', '9');
    await t.dire('DIALLO Kadiatou', 'Absent justifié');
    await t.dire('SOW Ibrahima', 'Absent');
    await t.voir('2 notes, 2 absents sur 4 élèves.');
    await t.fermerLeClavier();
    await t.photo('notes-5-feuille');
    await t.toucher('Enregistrer');
    await t.voir('4 notes à envoyer');
    await t.photo('notes-6-attente');
    await t.retour();
    await t.voir("Un envoi attend le réseau de l'école.");
    expect(find.text('Notes à envoyer'), findsOneWidget);
    await t.photo('notes-7-accueil');
    final s2 = (await t.runAsync(() => FauxServeur.ouvrir(port: port)))!;
    addTearDown(s2.fermer);
    await t.perdre(find.text('Notes à envoyer'));
    expect([for (final g in s2.gestes) g['nature']], ['creer_evaluation', 'saisir_notes']);
    final id = s2.creees.keys.single;
    expect(s2.creees[id]!['demande'], {
      'attribution': 'a-math',
      'type_evaluation': 'COMPO',
      'libelle': 'Les fractions',
      'date': '2026-11-02',
      'note_sur': '20',
      'compte_dans_moyenne': true,
    });
    expect(s2.noteDe(id, 'bah')!['valeur'], '14,5');
    expect(s2.noteDe(id, 'diallo')!['statut'], 'absent_justifie');
    expect(s2.noteDe(id, 'sow')!['statut'], 'absent');
  });

  testWidgets('la feuille dit ce que l\'école a ; corriger, effacer, et rien ne part pour rien', (t) async {
    await t.taille(360, 740);
    final (s, _) = await entrer(t, clarte: ThemeMode.dark);
    await t.toucher('Notes');
    await t.ouvrirLesMaths();
    await t.toucher('Devoir du 19/10/2026');
    await t.voir('1 note, 1 absent sur 3 élèves.');
    expect(t.noteTapee('BAH Aïssatou'), '12');
    // Une case ouverte se prend en entier : taper remplace.
    await t.tap(t.caseDe('BAH Aïssatou'));
    await t.calmer();
    final champ = t.widget<TextField>(t.caseDe('BAH Aïssatou')).controller!;
    expect((champ.selection.start, champ.selection.end), (0, 2));
    await t.noter('BAH Aïssatou', '15');
    await t.noter('BAH Aïssatou', '12');
    await t.dire('CAMARA Mamadou Lamarana', 'Absent');
    await t.dire('CAMARA Mamadou Lamarana', 'Absent');
    await t.photo('notes-8-sombre');
    await t.toucher('Enregistrer');
    await t.voir("Rien n'a changé.");
    expect(s.gestes, isEmpty);
    await t.toucher('Devoir du 19/10/2026');
    await t.perdre(find.text("Rien n'a changé."), secondes: 2); // il couvrirait « Enregistrer »
    await t.noter('BAH Aïssatou', '');
    await t.noter('CAMARA Mamadou Lamarana', '11');
    await t.voir('1 note sur 3 élèves.');
    await t.toucher('Enregistrer');
    await t.voir('1 notes sur 4');
    final lignes = (s.gestes.single['lignes'] as List).cast<Json>();
    expect(
      [for (final l in lignes) (l['inscription'], l['statut'], l['valeur'], l['version'])],
      [('bah', 'non_saisie', null, 1), ('camara', 'notee', '11', 2)],
    );
  });

  testWidgets("une évaluation pas encore partie se modifie ; partie, c'est au bureau", (t) async {
    await t.taille(360, 740);
    final (s, _) = await entrer(t);
    await t.toucher('Notes');
    await t.ouvrirLesMaths();
    await t.toucher('Nouvelle évaluation');
    await t.toucher('Saisir les notes');
    await t.dire('DIALLO Kadiatou', 'Dispensé');
    await t.noter('SOW Ibrahima', '5');
    await t.tap(find.byTooltip("Modifier l'évaluation"));
    await t.calmer();
    await t.toucher('Composition');
    await t.taper('Note sur', '0');
    await t.toucher('Saisir les notes');
    await t.voir('Écrire sur combien');
    await t.taper('Note sur', '10');
    await t.toucher('2e trimestre');
    await t.voir('lundi 4 janvier 2027');
    await t.toucher('Saisir les notes');
    await t.voir('Composition · 2e trimestre');
    // « Dispensé » ne valait que pour la semaine du 2 novembre ; la note, elle, reste.
    await t.voir('1 note sur 4 élèves.');
    await t.retour();
    await t.voir('Ces notes ne sont pas enregistrées');
    await t.toucher('Continuer');
    await t.toucher('Enregistrer');
    await t.voir('Composition du 04/01/2027');
    await t.attendre(find.text('1 notes sur 4'));
    expect(s.creees.values.single['demande']['note_sur'], '10');
    await t.toucher('Composition du 04/01/2027');
    await t.voir('04/01/2027');
    expect(find.byTooltip("Modifier l'évaluation"), findsNothing);
  });

  testWidgets("qui ne fait que noter n'a pas d'onglet ; qui ne note pas non plus", (t) async {
    await t.taille(360, 740);
    final s = (await t.runAsync(FauxServeur.ouvrir))!;
    s.carnet = (p) => {...carnetDEssai(personne: p), 'rien': "L'appel se fait au bureau."};
    await entrer(t, serveur: s, accueil: 'Vos notes');
    expect(find.byType(NavigationBar), findsNothing);
    s.carnet = (p) => carnetDEssai(personne: p)..remove('notes');
    await t.reprendre();
    await t.voir('Lundi 2 novembre 2026');
    expect(find.byType(NavigationBar), findsNothing);
    s.carnet = (p) => carnetDEssai(personne: p);
    await t.reprendre();
    await t.attendre(find.byIcon(LucideIcons.notebookPen));
  });
}
