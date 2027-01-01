/// Le parcours d'un enseignant, contre un vrai serveur d'école (scripts/essai-application.sh) : le
/// même sur cette machine et sur un téléphone Android simulé. La direction agit par les routes du
/// bureau. Une coupure du réseau est une vraie coupure : tout passe par un relais qu'on débranche.
library;

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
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
    await t.attendre(find.textContaining(RegExp('^Matin : fait par Fanta S')));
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
    await t.voir("Un appel attend le réseau de l'école.");
    await t.photo('07-hors-reseau');
    await t.ouvrir(c);
    await t.voir("Un appel attend le réseau de l'école.");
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
    await t.photo('09-retire');
    await reseau.couper();
  });
}
