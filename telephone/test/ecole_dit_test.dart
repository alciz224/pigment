/// Ce que l'école répond, à l'écran : refus, session finie, téléphone retiré, jour sans cours.
library;

import 'package:flutter_test/flutter_test.dart';

import 'faux_serveur.dart';
import 'outils.dart';

void main() {
  LiveTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(preparer);
  setUp(() => heure = DateTime.utc(2026, 11, 2, 8, 5));

  testWidgets("un refus de l'école se lit, et se retire", (t) async {
    await t.taille(360, 740);
    final (s, _) = await entrer(t);
    s.accuse = (g) => {
      'cle': g['cle'],
      'statut': 'refuse',
      'code': 'X',
      'message': "L'heure de ce téléphone est en avance : la régler, puis refaire l'appel.",
      'resultat': null,
    };
    await t.toucher('CM2 A');
    await t.toucher('Tout le monde est là');
    await t.voir("L'école n'a pas pris un de vos appels.");
    await t.toucher('Voir pourquoi');
    await t.voir('refaire l\'appel');
    await t.toucher("J'ai vu, retirer");
    await t.voir('paraîtront ici');
  });

  testWidgets("la session finie ne gêne pas l'appel ; on entre de nouveau", (t) async {
    await t.taille(360, 740);
    final (s, _) = await entrer(t);
    s.refus['GET /appareil/carnet'] = (401, 'SESSION_EXPIREE', 'Session finie.');
    await t.reprendre();
    await t.voir("L'école demande de vous reconnaître.");
    await t.toucher('CM2 A');
    await t.toucher('Tout le monde est là');
    await t.voir('à envoyer');
    s.refus.clear();
    await t.toucher('Entrer de nouveau');
    await t.taper('Mot de passe', 'secret');
    await t.toucher('Entrer');
    await t.attendre(find.text('Matin : fait par fanta à 08:05'));
    expect(s.gestes, hasLength(1));
  });

  testWidgets("le téléphone retiré quitte la feuille et demande un nouveau code", (t) async {
    await t.taille(360, 740);
    final (s, _) = await entrer(t);
    await t.toucher('CM2 A');
    s.refus['GET /appareil/carnet'] = (403, 'APPAREIL_NON_AUTORISE', "Cet appareil n'est plus autorisé.");
    await t.reprendre();
    await t.voir('Relier de nouveau à Groupe scolaire Kaloum');
    expect(find.text('BAH Aïssatou'), findsNothing);
    expect(find.text("Cet appareil n'est plus autorisé."), findsOneWidget);
  });

  testWidgets('un jour sans cours, un jour que le carnet ne connaît pas', (t) async {
    await t.taille(360, 740);
    final (s, c) = await entrer(t);
    await t.runAsync(s.fermer);
    heure = DateTime.utc(2026, 11, 3, 8);
    await t.ouvrir(c, heure: () => heure);
    await t.voir('Ville morte.');
    heure = DateTime.utc(2026, 11, 20, 8);
    await t.ouvrir(c, heure: () => heure);
    await t.voir("n'a pas les classes d'aujourd'hui");
  });

  testWidgets("l'heure à régler se dit avec la phrase de l'école", (t) async {
    await t.taille(360, 740);
    final s = (await t.runAsync(FauxServeur.ouvrir))!
      ..conseil = "L'heure de cet appareil est en avance de 12 minutes : la régler, elle date les appels.";
    await entrer(t, serveur: s);
    await t.voir('avance de 12 minutes');
  });

  testWidgets('sortir avec un appel en attente prévient', (t) async {
    await t.taille(360, 740);
    final (s, _) = await entrer(t);
    await t.runAsync(s.fermer);
    await t.toucher('CM2 A');
    await t.toucher('Tout le monde est là');
    await t.voir('à envoyer');
    await t.tap(find.byTooltip('Menu'));
    await t.toucher('Sortir');
    await t.voir("Un appel n'est pas parti");
    await t.toucher('Sortir quand même');
    await t.voir('Des appels de fanta attendent sur ce téléphone.');
    expect(find.text('CM2 A'), findsNothing);
  });
}
