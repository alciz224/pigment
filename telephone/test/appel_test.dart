/// Les écrans, sur un petit téléphone, avec un serveur d'essai : relier, entrer, faire l'appel.
library;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:telephone/main.dart';
import 'package:telephone/modele.dart';

import 'faux_serveur.dart';
import 'outils.dart';

void main() {
  LiveTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(preparer);
  setUp(() => heure = DateTime.utc(2026, 11, 2, 8, 5));

  testWidgets('relier, entrer, voir ses classes, faire un appel et le retrouver', (t) async {
    await t.taille(360, 740);
    final (s, c) = await entrer(t);
    expect(find.text('Vos cours du jour'), findsOneWidget);
    expect(find.text('08:00 à 10:00'), findsOneWidget);
    expect(find.text('Matin : appel à faire'), findsNWidgets(2));
    await t.toucher('CM2 A');
    await t.voir('Personne à signaler sur 3 élèves.');
    expect(find.text('SOW Ibrahima'), findsNothing, reason: 'pas inscrit ce jour-là');
    await t.dire('BAH Aïssatou', 'Absent');
    await t.dire('CAMARA Mamadou Lamarana', 'Retard');
    await t.dire('CAMARA Mamadou Lamarana', '10 min');
    expect(find.text('1 absent, 1 retard sur 3 élèves.'), findsOneWidget);
    await t.toucher("Enregistrer l'appel");
    await t.voir('Appel de CM2 A enregistré.');
    await t.attendre(find.text('Matin : fait par fanta à 08:05'));
    expect(s.gestes.single['appel']['manquants'], [
      {'inscription': 'bah', 'type': 'absence', 'commentaire': null},
      {'inscription': 'camara', 'type': 'retard', 'minutes_retard': 10, 'commentaire': null},
    ]);
    // Fermée puis rouverte : on retrouve ce qu'on a fait, sans entrer de nouveau.
    await t.ouvrir(c, heure: () => heure);
    await t.voir('Lundi 2 novembre 2026');
    await t.tap(find.byTooltip('Menu'));
    await t.toucher('Mes envois');
    await t.voir("Reçu par l'école");
    expect(find.text('CM2 A, matin'), findsOneWidget);
    expect(find.text("Appel fait aujourd'hui à 08:05"), findsOneWidget);
  });

  testWidgets("sans réseau, tout marche ; l'appel part au retour de l'école", (t) async {
    await t.taille(360, 740);
    final (s, _) = await entrer(t);
    final port = s.port;
    await t.runAsync(s.fermer);
    await t.toucher('CM2 B');
    await t.toucher('Tout le monde est là');
    await t.voir('à envoyer');
    await t.voir("Un appel attend le réseau de l'école.");
    // Rouvrir la feuille montre ce qui a été dit, pas le carnet.
    await t.toucher('CM2 B');
    await t.voir("Corriger l'appel");
    await t.dire('KABA Sékou', 'Absent');
    await t.toucher("Corriger l'appel");
    await t.voir('à envoyer');
    final s2 = (await t.runAsync(() => FauxServeur.ouvrir(port: port)))!;
    addTearDown(s2.fermer);
    // Au passage suivant, tout seul.
    await t.attendre(find.text('Matin : fait par fanta à 08:05'));
    expect(s2.gestes, hasLength(1), reason: 'le premier, jamais parti, est remplacé');
    expect((s2.gestes.single['appel']['manquants'] as List), hasLength(1));
  });

  testWidgets("le Wi-Fi de l'école revient : l'appel part aussitôt, sans attendre", (t) async {
    await t.taille(360, 740);
    final (s, _) = await entrer(t, rythme: const Duration(hours: 1));
    final port = s.port;
    await t.runAsync(s.fermer);
    await t.toucher('CM2 B');
    await t.toucher('Tout le monde est là');
    await t.voir("Un appel attend le réseau de l'école.");
    final s2 = (await t.runAsync(() => FauxServeur.ouvrir(port: port)))!;
    addTearDown(s2.fermer);
    // Ce que `MainActivity.kt` dit quand Android trouve un Wi-Fi.
    await t.binding.defaultBinaryMessenger.handlePlatformMessage(
      canalWifi.name,
      canalWifi.codec.encodeMethodCall(const MethodCall('la')),
      (_) {},
    );
    await t.attendre(find.text('Matin : fait par fanta à 08:05'));
    expect(s2.gestes, hasLength(1));
  });

  testWidgets("quitter sans enregistrer demande d'abord", (t) async {
    await t.taille(360, 740);
    await entrer(t);
    await t.toucher('CM2 A');
    await t.dire('BAH Aïssatou', 'Absent');
    await t.tap(find.byTooltip('Retour'));
    await t.voir("Cet appel n'est pas enregistré");
    await t.toucher("Continuer l'appel");
    expect(find.text('1 absent sur 3 élèves.'), findsOneWidget);
    await t.toucher('Après-midi');
    await t.voir("Cet appel n'est pas enregistré");
    await t.toucher('Oublier');
    expect(find.text('Personne à signaler sur 3 élèves.'), findsOneWidget);
    await t.tap(find.byTooltip('Retour'));
    await t.voir('Vos cours du jour');
  });

  testWidgets("ce qu'on a commencé à dire ne se défait pas quand le carnet se relit", (t) async {
    await t.taille(360, 740);
    final (s, _) = await entrer(t);
    await t.toucher('CM2 A');
    await t.dire('BAH Aïssatou', 'Absent');
    s.carnet = (p) => carnetDEssai(
      personne: p,
      momentsA: [
        moment(
          matinA,
          'Matin',
          '00:00:00.0',
          fait: 'Fait par Moussa Barry à 08:04',
          signales: [
            {'inscription': 'diallo', 'etat': 'absent'},
          ],
        ),
        moment(soirA, 'Après-midi', '12:00:00.0', demi: 'apres_midi'),
      ],
    );
    await t.reprendre();
    await t.voir('fait par Moussa Barry à 08:04');
    expect(find.text('1 absent sur 3 élèves.'), findsOneWidget, reason: 'la saisie en cours reste');
    await t.toucher("Corriger l'appel");
    await t.voir('Vos cours du jour');
    final m = s.gestes.single['appel']['manquants'] as List;
    expect([for (final l in m.cast<Json>()) l['inscription']], ['bah']);
  });

  testWidgets("une feuille restée ouverte la nuit se ferme : elle noterait aujourd'hui", (t) async {
    await t.taille(360, 740);
    final (s, _) = await entrer(t);
    await t.toucher('CM2 A');
    await t.dire('BAH Aïssatou', 'Absent');
    heure = DateTime.utc(2026, 11, 3, 7, 50);
    await t.toucher("Enregistrer l'appel");
    await t.voir("Cette feuille était d'un autre jour");
    await t.voir('Mardi 3 novembre 2026');
    expect(s.gestes, isEmpty);
    // Au réveil du téléphone aussi, sans rien toucher.
    heure = DateTime.utc(2026, 11, 2, 9);
    await t.reprendre();
    await t.toucher('CM2 A');
    heure = DateTime.utc(2026, 11, 3, 7, 50);
    await t.reprendre();
    await t.voir('Mardi 3 novembre 2026');
  });

  testWidgets("exclu et parti ne se touchent pas ; ce qui doit être redit l'est", (t) async {
    await t.taille(360, 740);
    final s = (await t.runAsync(FauxServeur.ouvrir))!;
    final redire = {
      'inscription': 'diallo',
      'type': 'depart_anticipe',
      'minutes_retard': null,
      'heure_depart': '10:30:00.0',
      'commentaire': 'Fièvre',
    };
    s.carnet = (p) => carnetDEssai(
      personne: p,
      exclus: ['bah'],
      momentsA: [
        moment(
          matinA,
          'Matin',
          '00:00:00.0',
          signales: [
            {'inscription': 'diallo', 'etat': 'depart', 'detail': 'Parti à 10:30', 'a_renvoyer': redire},
            {'inscription': 'camara', 'etat': 'absent', 'commentaire': 'Vu au marché', 'justifiee': true},
          ],
        ),
        moment(soirA, 'Après-midi', '12:00:00.0', demi: 'apres_midi'),
      ],
    );
    await entrer(t, serveur: s);
    await t.toucher('CM2 A');
    await t.voir('Exclu ce jour');
    expect(find.text('Parti à 10:30'), findsOneWidget);
    expect(find.text('Justifiée'), findsOneWidget);
    expect(find.bySemanticsLabel('Absent, BAH Aïssatou'), findsNothing);
    await t.toucher("Enregistrer l'appel");
    await t.attendre(find.text('Matin : fait par fanta à 08:05'));
    expect(s.gestes.single['appel']['manquants'], [
      {'inscription': 'camara', 'type': 'absence', 'commentaire': 'Vu au marché'},
      redire,
    ]);
  });

  testWidgets('en mode journée : présent ou absent, et le second appel part du premier', (t) async {
    await t.taille(360, 740);
    final s = (await t.runAsync(FauxServeur.ouvrir))!;
    s.carnet = (p) => carnetDEssai(
      personne: p,
      choix: ['present', 'absent'],
      momentsA: [
        moment('j|cm2a|journee|debut|', 'Premier appel', '00:00:00.0', demi: 'journee', quel: 'debut'),
        moment(
          'j|cm2a|journee|fin|',
          'Fin de journée',
          '12:00:00.0',
          demi: 'journee',
          quel: 'fin',
          facultatif: true,
        ),
      ],
    );
    await entrer(t, serveur: s);
    await t.runAsync(s.fermer);
    await t.toucher('CM2 A');
    expect(find.text('Retard'), findsNothing);
    await t.dire('BAH Aïssatou', 'Absent');
    await t.toucher("Enregistrer l'appel");
    await t.voir('à envoyer');
    heure = DateTime.utc(2026, 11, 2, 16);
    await t.reprendre();
    await t.voir('Fin de journée : facultatif');
    await t.toucher('CM2 A');
    await t.toucher('Fin de journée');
    expect(find.text('1 absent sur 3 élèves.'), findsOneWidget, reason: 'Bah manquait ce matin');
  });
}
