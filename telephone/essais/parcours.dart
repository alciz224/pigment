/// Le parcours d'un enseignant, contre un vrai serveur d'école (scripts/essai-application.sh) : le
/// même sur cette machine et sur un téléphone Android simulé. La direction agit par les routes du
/// bureau. Une coupure du réseau est une vraie coupure : tout passe par un relais qu'on débranche.
library;

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:telephone/classeur.dart';
import 'package:telephone/composants.dart';
import 'package:telephone/modele.dart';
import 'package:telephone/serveur.dart';

import '../test/outils.dart';

/// Où est le serveur, vu d'ici ; et la clé du poste de la direction.
const _hote = String.fromEnvironment('PIGMENT_SERVEUR');
const _clePoste = String.fromEnvironment('PIGMENT_CLE');

/// Le réseau de l'école : on peut le débrancher.
class Relais {
  Relais._(this._prise);
  ServerSocket? _prise;
  final int _dest = int.parse(_hote.split(':').last);
  final Set<Socket> _ouvertes = {};

  static Future<Relais> ouvrir() async {
    final r = Relais._(await ServerSocket.bind('127.0.0.1', 0));
    r.port = r._prise!.port;
    r._servir();
    return r;
  }

  late final int port;
  String get adresse => '127.0.0.1:$port';

  void _servir() => _prise!.listen((a) async {
    _ouvertes.add(a);
    try {
      final b = await Socket.connect(_hote.split(':').first, _dest);
      _ouvertes.add(b);
      unawaited(a.cast<List<int>>().pipe(b).catchError((_) {}));
      unawaited(b.cast<List<int>>().pipe(a).catchError((_) {}));
    } on SocketException {
      a.destroy();
    }
  });

  Future<void> couper() async {
    await _prise?.close();
    _prise = null;
    for (final s in _ouvertes) {
      s.destroy();
    }
    _ouvertes.clear();
  }

  Future<void> retablir() async {
    _prise = await ServerSocket.bind('127.0.0.1', port);
    _servir();
  }
}

/// La directrice, à son poste.
class Direction {
  Direction._(this._jeton);
  static final _serveur = Serveur(DateTime.now);
  final String _jeton;

  static Future<Direction> entrer() async {
    final s = await _serveur.envoyer('http://$_hote', '/appareil/session', {
      'cle': _clePoste,
      'identifiant': '622000111',
      'mot_de_passe': 'rentree2026',
    });
    return Direction._((s as Json)['jeton'] as String);
  }

  Future<Json> demander(String chemin, [Json corps = const {}]) async =>
      await _serveur.envoyer('http://$_hote', chemin, corps, jeton: _jeton) as Json? ?? {};

  /// Ce que le bureau affiche d'une classe : chaque élève signalé, et son état.
  Future<Map<String, String>> feuille(String classe, {String demi = 'matin', String? moment}) async {
    final f = await demander('/bureau/feuille_d_appel', {
      'classe': classe,
      'demi_journee': demi,
      'moment': moment,
    });
    return {
      for (final e in (f['lignes'] as List).cast<Json>())
        if (e['etat'] != 'present') '${e['nom_affiche']}': '${e['etat']}${e['minutes_retard'] ?? ''}',
    };
  }

  /// L'évaluation de ce type dans les maths du CM2 A.
  Future<String> evaluation(String type) async {
    final cours = ((await demander('/bureau/cours_a_noter'))['lignes'] as List).cast<Json>();
    final maths = [
      for (final x in cours)
        if (x['classe_nom'] == 'CM2 A' && x['matiere'] == 'Mathématiques') x['attribution'],
    ].single;
    final vues = (await demander('/bureau/notes_du_cours', {'attribution': maths}))['evaluations'] as List;
    return [
      for (final v in vues.cast<Json>())
        if (v['type_evaluation'] == type) v['evaluation'] as String,
    ].single;
  }

  /// Une évaluation au bureau : la feuille que la direction y lit.
  Future<Json> notes(String evaluation) => demander('/bureau/feuille_de_notes', {'evaluation': evaluation});

  /// Ce que la feuille dit de cet élève.
  Future<Json> note(String evaluation, String eleve) async => [
    for (final e in ((await notes(evaluation))['lignes'] as List).cast<Json>())
      if (e['nom_affiche'] == eleve) e,
  ].single;
}

void parcours({
  required Coffre Function() coffre,
  Future<String> Function(Json dessin)? scanner,
  Future<void> Function(WidgetTester t)? avant,
}) {
  testWidgets("un enseignant relie son téléphone et fait l'appel, avec et sans réseau", (t) async {
    await avant?.call(t);
    final reseau = await Relais.ouvrir();
    final direction = await Direction.entrer();
    final c = coffre();
    final refus = find.byWidgetPredicate((w) => w is Bandeau && w.ton == Ton.alerte);
    await t.ouvrir(c);

    // --- Relier : l'image de l'écran « Postes et téléphones », ou le code.
    await t.voir("Relier ce téléphone à l'école");
    await t.photo('01-relier');
    final remise =
        (await direction.demander('/bureau/appareils/inscrire', {
              'genre': 'telephone',
              'nom': 'Téléphone de Fanta',
            }))['remise']
            as Json;
    if (scanner != null) {
      final image = lireImage(await scanner(remise['dessin'] as Json));
      expect(image?.code, (remise['code'] as String).replaceAll(' ', ''), reason: "l'image porte le code");
      expect(image?.adresse, 'http://${remise['adresse']}', reason: "et l'adresse");
    }
    await t.toucher('Taper le code');
    await t.taper("Adresse du serveur de l'école", reseau.adresse);
    await t.taper("Code affiché à l'école", 'ABCD 2345');
    await t.toucher('Relier');
    await t.attendre(refus);
    await t.photo('02-code-refuse');
    await t.taper("Code affiché à l'école", remise['code'] as String);
    await t.toucher('Relier');
    await t.voir('Entrer avec votre compte');

    // --- Entrer.
    await t.taper('Téléphone ou nom de connexion', '622000555');
    await t.taper('Mot de passe', 'autre chose');
    await t.toucher('Entrer');
    await t.attendre(refus);
    await t.photo('03-entrer');
    await t.taper('Mot de passe', 'rentree2026');
    await t.toucher('Entrer');
    await t.voir('Vos cours du jour');
    await t.photo('04-aujourd-hui');
    expect(find.text('CM2 A'), findsOneWidget);
    expect(find.text('CM2 B'), findsOneWidget);

    // --- L'appel du matin : une absente, un retard.
    await t.toucher('CM2 A');
    await t.toucher('Matin');
    await t.dire('BAH Aïssatou', 'Absent');
    await t.dire('BARRY Fatoumata Binta', 'Retard');
    await t.dire('BARRY Fatoumata Binta', '10 min');
    expect(find.text('1 absent, 1 retard sur 24 élèves.'), findsOneWidget);
    await t.photo('05-feuille');
    await t.toucher("Enregistrer l'appel");
    await t.voir('Matin : fait par Fanta S');
    await t.photo('06-fait');
    final classes = (await direction.demander('/bureau/classes_a_appeler'))['lignes'] as List;
    final cm2a = [
      for (final x in classes.cast<Json>())
        if (x['classe_nom'] == 'CM2 A') x['classe'] as String,
    ].first;
    var dits = await direction.feuille(cm2a);
    expect(dits, {'BAH Aïssatou': 'absent', 'BARRY Fatoumata Binta': 'retard10'});

    // --- Le réseau se coupe ; Bah est arrivée, Camara manque. L'application est même fermée.
    await reseau.couper();
    await t.toucher('CM2 A');
    await t.toucher('Matin');
    await t.dire('BAH Aïssatou', 'Absent'); // appuyer de nouveau : présente
    await t.dire('CAMARA Mamadou Lamarana', 'Absent');
    await t.toucher("Corriger l'appel");
    await t.voir("Un envoi attend le réseau de l'école.");
    await t.photo('07-hors-reseau');
    await t.ouvrir(c);
    await t.voir("Un envoi attend le réseau de l'école.");
    await t.tap(find.byTooltip('Menu'));
    await t.calmer();
    await t.toucher('Mes envois');
    await t.voir("En attente du réseau de l'école");
    await t.photo('08-envois');
    dits = await direction.feuille(cm2a);
    expect(dits, hasLength(2), reason: "l'école ne sait encore rien");

    // --- Le réseau revient : tout part seul, une seule fois.
    await reseau.retablir();
    await t.perdre(find.text("En attente du réseau de l'école"), secondes: 40);
    expect(find.text("Reçu par l'école"), findsNWidgets(2));
    dits = await direction.feuille(cm2a);
    expect(dits, {'CAMARA Mamadou Lamarana': 'absent', 'BARRY Fatoumata Binta': 'retard10'});
    await t.tap(find.byTooltip('Retour'));
    await t.calmer();

    // --- Ses notes (D-121) : un devoir où il en manque une.
    await t.toucher('Notes');
    await t.voir('1 cours sur 2 attend des notes.');
    await t.photo('09-vos-notes');
    await t.ouvrirLesMaths();
    await t.photo('10-un-cours');
    await t.toucher('Devoir du 12/11/2026');
    expect(t.noteTapee('BALDÉ Alpha Oumar'), '12');
    expect(t.noteTapee('BAH Aïssatou'), '');
    await t.noter('BAH Aïssatou', '15');
    await t.photo('11-la-feuille');
    await t.toucher('Enregistrer');
    await t.attendre(find.text('24 notes sur 24'));

    // --- Sans réseau : une composition créée et notée ; et une note que la direction change aussi.
    await reseau.couper();
    await t.toucher('Nouvelle évaluation');
    await t.toucher('Composition');
    await t.toucher('1er trimestre');
    await t.tap(find.byIcon(LucideIcons.calendarDays));
    await t.calmer();
    await t.toucher('15');
    await t.toucher('OK');
    await t.voir('mardi 15 décembre 2026');
    await t.taper('Titre (facultatif)', 'Problèmes');
    await t.photo('12-nouvelle');
    await t.toucher('Saisir les notes');
    await t.voir('Composition · 1er trimestre');
    await t.noter('BAH Aïssatou', '13,5');
    await t.noter('BALDÉ Alpha Oumar', '8');
    await t.dire('BARRY Fatoumata Binta', 'Absent');
    await t.toucher('Enregistrer');
    await t.voir('3 notes à envoyer');
    await t.toucher('Devoir du 12/11/2026');
    await t.noter('BAH Aïssatou', '16');
    await t.toucher('Enregistrer');
    await t.voir('1 note à envoyer');
    await t.photo('13-notes-en-attente');
    final devoir = await direction.evaluation('Devoir');
    final lue = await direction.note(devoir, 'BAH Aïssatou');
    expect(lue['valeur'], '15', reason: "l'école ne sait encore rien");
    await direction.demander('/bureau/evaluation/saisir_notes', {
      'evaluation': devoir,
      'lignes': [
        {'inscription': lue['inscription'], 'statut': 'notee', 'valeur': '17', 'version': lue['version']},
      ],
    });
    await t.ouvrir(c);
    await t.voir("2 envois attendent le réseau de l'école.");

    // --- Le réseau revient : la composition y est ; la note changée deux fois attend la direction.
    await reseau.retablir();
    await t.perdre(find.textContaining("attendent le réseau de l'école"), secondes: 40);
    await t.toucher('Notes');
    await t.ouvrirLesMaths();
    await t.voir('3 notes sur 24');
    await t.voir('Une note attend le choix de la direction');
    final composition = await direction.evaluation('Composition');
    final f = await direction.notes(composition);
    expect(
      (f['type_evaluation'], f['periode'], f['date'], f['libelle'], f['compte']),
      ('Composition', '1er trimestre', '15/12/2026', 'Problèmes', '3 notes sur 24'),
    );
    expect((await direction.note(composition, 'BAH Aïssatou'))['valeur'], '13,5');
    expect((await direction.note(composition, 'BARRY Fatoumata Binta'))['statut'], 'absent');
    expect((await direction.note(devoir, 'BAH Aïssatou'))['valeur'], '17');
    await t.toucher('Devoir du 12/11/2026');
    await t.voir("Vous avez mis 16, l'école a 17 : la direction choisit.");
    await t.photo('14-la-direction-choisit');
    final choix = ((await direction.demander('/bureau/appareils'))['conflits'] as List).cast<Json>().single;
    await direction.demander('/bureau/appareils/trancher', {
      'saisie': choix['saisie'],
      'choix': 'appliquer_appareil',
      'vu': choix['vu'],
    });
    expect((await direction.note(devoir, 'BAH Aïssatou'))['valeur'], '16');
    await t.reprendre();
    await t.perdre(find.textContaining('la direction choisit'), secondes: 40);
    expect(t.noteTapee('BAH Aïssatou'), '16');
    await t.retour();
    await t.retour();

    // --- Retiré par l'école : les noms quittent le téléphone.
    final ecran = await direction.demander('/bureau/appareils');
    final code = [
      for (final l in (ecran['lignes'] as List).cast<Json>())
        if (l['genre'] == 'telephone') l['code'] as String,
    ].single;
    await direction.demander('/bureau/appareils/retirer', {'appareil': code});
    await t.reprendre();
    await t.voir('Relier de nouveau à');
    expect(find.text('CM2 A'), findsNothing);
    await t.photo('15-retire');
    await reseau.couper();
  });
}
