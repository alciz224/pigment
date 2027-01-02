/// D-121 : une classe de 60 élèves, notée d'un bout à l'autre au clavier.
library;

import 'package:flutter_test/flutter_test.dart' hide Evaluation;
import 'package:material_ui/material_ui.dart';
import 'package:telephone/modele.dart';

import 'faux_serveur.dart';
import 'outils.dart';

void main() {
  LiveTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(preparer);

  testWidgets('soixante élèves : « suivant » mène de la première note à la dernière', (t) async {
    await t.taille(360, 740);
    final s = (await t.runAsync(FauxServeur.ouvrir))!;
    final n = notesDEssai();
    final classe = (n['classes'] as List).cast<Json>().first;
    classe['eleves'] = [
      for (var i = 0; i < 60; i++)
        {'inscription': 'e$i', 'nom': 'ÉLÈVE ${'$i'.padLeft(2, '0')}', 'du': '2026-10-01'},
    ];
    final devoir = ((n['cours'] as List).cast<Json>().expand((x) => (x['evaluations'] as List).cast<Json>()))
        .first;
    devoir['notes'] = <Json>[];
    s.carnet = (p) => carnetDEssai(personne: p, notes: n);
    await entrer(t, serveur: s);
    await t.toucher('Notes');
    await t.ouvrirLesMaths();
    await t.toucher('Devoir du 19/10/2026');
    await t.attendre(t.caseDe('ÉLÈVE 00'));
    await t.tap(t.caseDe('ÉLÈVE 00'));
    await t.calmer();
    List<Widget> lignes() =>
        t.widgetList(find.byWidgetPredicate((w) => '${w.runtimeType}' == '_LigneNote')).toList();
    for (var i = 0; i < 60; i++) {
      final avant = lignes();
      await t.enterText(
        find.byWidgetPredicate((w) => w is TextField && w.focusNode?.hasFocus == true),
        '${i % 21}',
      );
      await t.pump();
      final apres = lignes();
      expect(
        [
          for (var k = 0; k < 60; k++)
            if (!identical(avant[k], apres[k])) k,
        ],
        [i],
        reason: 'un chiffre ne redessine que sa ligne',
      );
      await t.testTextInput.receiveAction(i == 59 ? TextInputAction.done : TextInputAction.next);
      await t.calmer();
    }
    await t.voir('60 notes sur 60 élèves.');
    await t.toucher('Enregistrer');
    await t.attendre(find.textContaining(RegExp(r'^\d+ notes sur \d+$')));
    expect(
      [for (var i = 0; i < 60; i++) s.noteDe('devoir-1', 'e$i')!['valeur']],
      [for (var i = 0; i < 60; i++) '${i % 21}'],
    );
  });
}
