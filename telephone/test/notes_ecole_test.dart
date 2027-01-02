/// D-121, avec les écrans : l'école a changé entre-temps, refuse, ou le téléphone s'éteint.
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart' hide Evaluation;
import 'package:material_ui/material_ui.dart';
import 'package:telephone/modele.dart';

import 'faux_serveur.dart';
import 'outils.dart';

void main() {
  LiveTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(preparer);
  setUp(() => heure = DateTime.utc(2026, 11, 2, 8, 5));

  testWidgets("l'application tuée en pleine saisie : les notes commencées se reprennent", (t) async {
    await t.taille(360, 740);
    final (s, c) = await entrer(t);
    await t.toucher('Notes');
    await t.ouvrirLesMaths();
    await t.toucher('Devoir du 19/10/2026');
    await t.noter('BAH Aïssatou', '7');
    await t.noter('DIALLO Kadiatou', '8,');
    await t.runAsync(() => Future<void>.delayed(const Duration(seconds: 1)));
    await t.calmer();
    await t.ouvrir(c, heure: () => heure);
    await t.voir(
      'Notes commencées et pas enregistrées : CM2 A · Mathématiques, devoir du 19/10/2026, 1er trimestre.',
    );
    await t.photo('notes-9-reprendre');
    await t.toucher('Reprendre');
    await t.voir('2 notes, 1 absent sur 3 élèves.');
    expect((t.noteTapee('BAH Aïssatou'), t.noteTapee('DIALLO Kadiatou')), ('7', '8,'));
    // Revenir sans rien toucher ne perd rien.
    await t.retour();
    await t.toucher('Reprendre');
    await t.noter('DIALLO Kadiatou', '8,5');
    await t.retour();
    await t.voir('Ces notes ne sont pas enregistrées');
    await t.toucher('Continuer');
    await t.toucher('Enregistrer');
    await t.perdre(find.text('Reprendre'));
    await t.toucher('Notes');
    await t.voir('Mathématiques');
    expect(s.noteDe('devoir-1', 'diallo')!['valeur'], '8,5');
    // Et oublier, c'est oublier.
    await t.ouvrirLesMaths();
    await t.toucher('Devoir du 19/10/2026');
    await t.noter('BAH Aïssatou', '3');
    await t.retour();
    await t.toucher('Oublier');
    await t.toucher('Devoir du 19/10/2026');
    await t.voir('sur 20 · Fractions');
    expect(t.noteTapee('BAH Aïssatou'), '7');
  });

  testWidgets("une note changée à l'école pendant la saisie : on garde ce qu'on tape, la direction choisit", (
    t,
  ) async {
    await t.taille(360, 740);
    final (s, _) = await entrer(t);
    await t.toucher('Notes');
    await t.ouvrirLesMaths();
    await t.toucher('Devoir du 19/10/2026');
    await t.noter('BAH Aïssatou', '16');
    s
      ..auBureau('devoir-1', 'bah', '18')
      ..auBureau('devoir-1', 'diallo', '10');
    await t.reprendre();
    await t.voir('3');
    await t.attendre(find.byWidgetPredicate((w) => w is TextField && w.controller?.text == '10'));
    expect(t.noteTapee('BAH Aïssatou'), '16', reason: 'ce qui est tapé reste');
    await t.toucher('Enregistrer');
    await t.voir('Une note attend le choix de la direction');
    await t.toucher('Devoir du 19/10/2026');
    await t.voir("Vous avez mis 16, l'école a 18 : la direction choisit.");
    expect(t.caseDe('BAH Aïssatou'), findsNothing, reason: "l'auteur ne choisit pas");
    await t.photo('notes-10-direction');
    await t.retour();
    await t.retour();
    await t.tap(find.byTooltip('Menu'));
    await t.calmer();
    await t.toucher('Mes envois');
    await t.voir("Une note avait changé à l'école entre-temps : la direction choisit.");
    await t.voir("BAH Aïssatou : vous avez mis 16, l'école a 18.");
    await t.photo('notes-11-envois');
    s.trancher(appareil: true);
    await t.reprendre();
    await t.voir('votre saisie est gardée');
  });

  testWidgets("la direction a choisi : la phrase et la note changent ensemble, même sur un écran lent", (
    t,
  ) async {
    await t.taille(360, 740);
    final (s, _) = await entrer(t);
    await t.toucher('Notes');
    await t.ouvrirLesMaths();
    await t.toucher('Devoir du 19/10/2026');
    await t.noter('BAH Aïssatou', '16');
    s.auBureau('devoir-1', 'bah', '18');
    await t.toucher('Enregistrer');
    await t.voir('Une note attend le choix de la direction');
    await t.toucher('Devoir du 19/10/2026');
    final phrase = find.textContaining('la direction choisit');
    await t.attendre(phrase);

    // L'école répond, et rend le carnet plus tard ; l'écran, lui, n'a encore rien dessiné (E-315).
    final carnet = Completer<void>();
    s.retenues['GET /appareil/carnet'] = carnet.future;
    s.trancher(appareil: true);
    final deja = s.chemins.where((c) => c == 'GET /appareil/carnet').length;
    t.revenir();
    while (s.chemins.where((c) => c == 'GET /appareil/carnet').length == deja) {
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
    for (var i = 0; i < 10; i++) {
      await t.pump(const Duration(milliseconds: 20));
      if (phrase.evaluate().isEmpty) expect(t.noteTapee('BAH Aïssatou'), '16');
    }
    carnet.complete();
    await t.perdre(phrase);
    expect(t.noteTapee('BAH Aïssatou'), '16');
  });

  testWidgets('une saisie refusée se relit, puis se reprend quand la période rouvre', (t) async {
    await t.taille(360, 740);
    final (s, _) = await entrer(t);
    await t.toucher('Notes');
    await t.ouvrirLesMaths();
    await t.toucher('Devoir du 19/10/2026');
    await t.noter('BAH Aïssatou', '17');
    // La direction clôture pendant ce temps.
    s
      ..accuse = ((g) => {
        'cle': g['cle'],
        'statut': 'refuse',
        'code': 'PERIODE_CLOTUREE',
        'message': 'Cette période est clôturée : la direction peut la rouvrir.',
        'resultat': null,
      })
      ..carnet = (p) => carnetDEssai(
        personne: p,
        notes: notesDEssai(maths: []),
      );
    await t.toucher('Enregistrer');
    await t.voir('Aucune évaluation dans ce cours');
    await t.retour();
    await t.voir("L'école n'a pas pris un de vos envois.");
    await t.toucher('Voir pourquoi');
    await t.voir('la direction peut la rouvrir');
    await t.toucher("J'ai vu, retirer");
    await t.voir('Oublier cette note ?');
    await t.toucher('Garder');
    await t.toucher('Reprendre');
    await t.voir('Cette période est clôturée');
    expect(find.text('17'), findsOneWidget, reason: 'ce qui a été tapé se relit');
    expect(find.text('Enregistrer'), findsNothing);
    await t.photo('notes-12-close');
    await t.retour();
    s
      ..accuse = null
      ..carnet = (p) => carnetDEssai(personne: p);
    await t.reprendre();
    await t.toucher('Reprendre');
    await t.voir('Cette période est clôturée');
    await t.attendre(t.caseDe('BAH Aïssatou'));
    expect(t.noteTapee('BAH Aïssatou'), '17');
    await t.toucher('Enregistrer');
    await t.voir("Reçu par l'école");
    expect(s.noteDe('devoir-1', 'bah')!['valeur'], '17');
  });

  testWidgets('un examen blanc à corriger, une épreuve publiée, un cours sans création', (t) async {
    await t.taille(360, 740);
    final s = (await t.runAsync(FauxServeur.ouvrir))!;
    final blanc = evaluationDEssai(
      'blanc',
      titre: 'CM2 B · Français',
      classe: 'cm2b',
      matiere: 'fr',
      libelle: 'CEE blanc n°1',
      notes: [],
    );
    final n = notesDEssai(
      examens: [blanc],
      maths: [evaluationDEssai('publie', fermee: 'Résultats publiés : la feuille se lit seulement.')],
    );
    ((n['cours'] as List)[1] as Json)
      ..['creation_impossible'] = 'Aucun type d\'évaluation : la direction les règle.'
      ..['closes'] = 'Période clôturée (1er trimestre) : ses évaluations se lisent au bureau.';
    s.carnet = (p) => carnetDEssai(personne: p, notes: n);
    await entrer(t, serveur: s);
    await t.toucher('Notes');
    await t.voir('Examens blancs à corriger');
    await t.photo('notes-13-examens');
    await t.toucher('CM2 B · Français');
    await t.noter('KABA Sékou', '13');
    await t.toucher('Enregistrer');
    await t.voir('Examens blancs à corriger');
    await t.perdre(find.text('1 note à envoyer'));
    expect(s.noteDe('blanc', 'kaba')!['valeur'], '13');
    await t.ouvrirLesMaths();
    await t.voir('la direction les règle');
    expect(find.text('Nouvelle évaluation'), findsNothing);
    expect(find.textContaining('se lisent au bureau'), findsOneWidget);
    await t.toucher('Devoir du 19/10/2026');
    await t.voir('Résultats publiés');
    expect(find.byType(TextField), findsNothing);
    expect(find.text('Absent'), findsOneWidget, reason: 'CAMARA');
  });
}
