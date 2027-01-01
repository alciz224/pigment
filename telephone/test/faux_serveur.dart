/// Un serveur d'école d'essai, en mémoire : il répond comme `synchro::http` et garde ce qu'il
/// reçoit. Les vraies réponses du moteur sont essayées par `scripts/essai-telephone.sh`.
library;

import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:telephone/classeur.dart';
import 'package:telephone/mise_a_jour.dart';
import 'package:telephone/modele.dart';

const matinA = '2026-11-02|cm2a|matin||';
const soirA = '2026-11-02|cm2a|apres_midi||';

Json eleve(String id, String nom) => {'inscription': id, 'nom': nom};

Json moment(
  String cle,
  String nom,
  String des, {
  String demi = 'matin',
  String? quel,
  bool facultatif = false,
  String? ferme,
  String? fait,
  List<Json> signales = const [],
}) => {
  'cle': cle,
  'demi_journee': demi,
  'moment': quel,
  'nom': nom,
  'des': des,
  'facultatif': facultatif,
  'ferme': ferme,
  'fait': fait,
  'envoi': ferme != null
      ? null
      : {'classe': cle.split('|')[1], 'demi_journee': demi, 'attribution': null, 'moment': quel},
  if (signales.isNotEmpty) 'signales': signales,
};

/// CM2 A et CM2 B, du lundi 2 au mardi 3 novembre 2026.
Json carnetDEssai({
  String personne = 'Fanta Sylla',
  List<Json>? momentsA,
  List<String> exclus = const [],
  List<String> choix = const ['present', 'absent', 'retard'],
}) => {
  'ecole': 'Groupe scolaire Kaloum',
  'personne': personne,
  'prepare_le': '2026-11-02T07:30:00Z',
  'minutes_proposees': [5, 10, 15, 30],
  'rien': null,
  'classes': [
    {
      'classe': 'cm2a',
      'nom': 'CM2 A',
      'eleves': [
        eleve('bah', 'BAH Aïssatou'),
        eleve('camara', 'CAMARA Mamadou Lamarana'),
        eleve('diallo', 'DIALLO Kadiatou'),
        eleve('sow', 'SOW Ibrahima'),
      ],
    },
    {
      'classe': 'cm2b',
      'nom': 'CM2 B',
      'eleves': [eleve('kaba', 'KABA Sékou'), eleve('toure', 'TOURÉ Mariama')],
    },
  ],
  'jours': [
    {
      'date': '2026-11-02',
      'titre': 'lundi 2 novembre 2026',
      'rien': null,
      'groupes': [
        {
          'titre': 'Vos cours du jour',
          'feuilles': [
            {
              'classe': 'cm2a',
              'matiere': null,
              'heures': '08:00 à 10:00',
              'choix': choix,
              'pas_inscrits': ['sow'],
              'exclus': exclus,
              'moments':
                  momentsA ??
                  [
                    moment(matinA, 'Matin', '00:00:00.0'),
                    moment(soirA, 'Après-midi', '12:00:00.0', demi: 'apres_midi'),
                  ],
            },
          ],
        },
        {
          'titre': 'Vos autres classes',
          'feuilles': [
            {
              'classe': 'cm2b',
              'matiere': null,
              'heures': null,
              'choix': choix,
              'moments': [
                moment('2026-11-02|cm2b|matin||', 'Matin', '00:00:00.0'),
                moment(
                  '2026-11-02|cm2b|apres_midi||',
                  'Après-midi',
                  '12:00:00.0',
                  demi: 'apres_midi',
                  ferme: 'Forte pluie',
                ),
              ],
            },
          ],
        },
      ],
    },
    {
      'date': '2026-11-03',
      'titre': 'mardi 3 novembre 2026',
      'rien': "Pas d'appel : Ville morte.",
      'groupes': <Json>[],
    },
  ],
};

typedef Recu = ({String chemin, String? jeton, dynamic corps});

class FauxServeur {
  FauxServeur._(this._s, this.id);

  final HttpServer _s;
  final String id;
  String nom = 'Groupe scolaire Kaloum';
  final List<Recu> recus = [];

  /// Ce que le carnet contiendra, selon la personne.
  Json Function(String personne) carnet = (p) => carnetDEssai(personne: p);

  /// Un accusé par geste ; par défaut, tout est appliqué.
  Json Function(Json geste)? accuse;

  /// Un refus à rendre à la place de la réponse, par chemin.
  final Map<String, (int, String, String)> refus = {};

  /// Le serveur reçoit, puis la ligne se coupe avant la réponse.
  final Set<String> coupes = {};
  Duration lenteur = Duration.zero;
  String? conseil;

  /// L'application que l'école donne (D-120) : son numéro, son contenu ; et, pour un essai, après
  /// combien d'octets la ligne se coupe.
  ({int numero, List<int> octets})? application;
  int? coupeApres;
  final List<int> donneDepuis = [];

  /// Les gestes déjà vus : renvoyés, ils ne s'appliquent pas deux fois.
  final Map<String, Json> vus = {};

  String get adresse => 'http://127.0.0.1:${_s.port}';
  List<String> get chemins => [for (final r in recus) r.chemin];
  List<Json> get gestes => [
    for (final r in recus.where((r) => r.chemin == 'POST /appareil/gestes'))
      ...(r.corps as List).cast<Json>(),
  ];

  static Future<FauxServeur> ouvrir({String id = 'ecole-1', int port = 0}) async {
    final f = FauxServeur._(await HttpServer.bind('127.0.0.1', port), id);
    f._s.listen(f._repondre);
    return f;
  }

  int get port => _s.port;
  Future<void> fermer() => _s.close(force: true);

  Future<void> _repondre(HttpRequest q) async {
    final texte = await utf8.decodeStream(q);
    final chemin = '${q.method} ${q.uri.path}';
    final jeton = q.headers.value('authorization')?.replaceFirst('Bearer ', '');
    final corps = texte.isEmpty ? null : jsonDecode(texte);
    if (chemin == 'GET /telephone/pigment.apk') return _donner(q);
    version = q.uri.queryParameters['application'] ?? version;
    assert(q.headers.value('x-heure-appareil')!.endsWith('Z'));
    recus.add((chemin: chemin, jeton: jeton, corps: corps));
    if (lenteur > Duration.zero) await Future<void>.delayed(lenteur);
    final illisible =
        chemin == 'POST /appareil/gestes' &&
        (corps as List).any((g) => (g as Json)['appel']['classe'] == 'illisible');
    final (int, Object?) r = illisible
        ? (422, {'code': 'CORPS_INVALIDE', 'message': 'Le corps de la demande ne convient pas.'})
        : refus[chemin] != null
        ? (refus[chemin]!.$1, {'code': refus[chemin]!.$2, 'message': refus[chemin]!.$3})
        : (200, _reponse(chemin, jeton, corps));
    if (coupes.contains(chemin)) {
      (await q.response.detachSocket(writeHeaders: false)).destroy();
      return;
    }
    q.response
      ..statusCode = r.$1
      ..headers.contentType = ContentType.json
      ..write(jsonEncode(r.$2));
    await q.response.close();
  }

  /// Le numéro de version que le téléphone a donné.
  String? version;

  Future<void> _donner(HttpRequest q) async {
    final a = application!;
    final sceau = '"${a.numero}-${a.octets.length}"';
    final range = q.headers.value('range');
    final depuis = range != null && q.headers.value('if-range') == sceau
        ? int.parse(range.substring('bytes='.length, range.length - 1))
        : 0;
    donneDepuis.add(depuis);
    final suite = a.octets.sublist(depuis);
    q.response
      ..statusCode = depuis > 0 ? 206 : 200
      ..contentLength = suite.length
      ..headers.set('etag', sceau);
    final coupe = coupeApres;
    if (coupe != null) {
      coupeApres = null;
      final prise = await q.response.detachSocket();
      prise.add(suite.sublist(0, coupe));
      await prise.flush();
      await prise.close();
      prise.destroy();
      return;
    }
    q.response.add(suite);
    await q.response.close();
  }

  /// Le carnet rendu contient les appels appliqués, comme celui du moteur.
  Json _avecLesAppels(Json c) {
    for (final g in gestes.where((g) => vus[g['cle']]?['statut'] == 'applique')) {
      final a = g['appel'] as Json;
      for (final j in (c['jours'] as List).cast<Json>()) {
        for (final f in [
          for (final x in j['groupes'] as List) ...((x as Json)['feuilles'] as List),
        ].cast<Json>()) {
          for (final m in (f['moments'] as List).cast<Json>()) {
            final envoi = m['envoi'] as Json?;
            if (f['classe'] != a['classe'] ||
                envoi?['demi_journee'] != a['demi_journee'] ||
                envoi?['moment'] != a['moment']) {
              continue;
            }
            m['fait'] = 'Fait par ${c['personne']} à ${(g['fait_le'] as String).substring(11, 16)}';
            m['signales'] = [
              for (final l in (a['manquants'] as List).cast<Json>())
                if (l['type'] != 'depart_anticipe')
                  {
                    'inscription': l['inscription'],
                    'etat': l['type'] == 'retard' ? 'retard' : 'absent',
                    'minutes_retard': l['minutes_retard'],
                  },
            ];
          }
        }
      }
    }
    return c;
  }

  Object? _reponse(String chemin, String? jeton, dynamic corps) => switch (chemin) {
    'GET /appareil/ecole' => {
      'ecole': id,
      'nom': nom,
      // Le vrai serveur compare les numéros ; ici aussi, pour que l'application n'ait rien à comparer.
      if (application case final a? when int.parse(version ?? '${a.numero}') < a.numero)
        'mise_a_jour': {
          'numero': a.numero,
          'taille': a.octets.length,
          'phrase': "Une nouvelle version de l'application est prête à l'école (1 Mo).",
        },
    },
    'POST /appareil/relier' => {'appareil': 'a', 'code': 'T1', 'cle': 'cle-$id', 'ecole': id},
    'POST /appareil/session' => {
      'jeton': 'jeton-${(corps as Json)['identifiant']}-${recus.length}',
      'expire_le': '2026-12-02T07:30:00Z',
      'ecole': id,
      'appareil': 'a',
      'utilisateur': 'u-${corps['identifiant']}',
      'horloge': {'ecart_secondes': 0, 'a_regler': false},
    },
    'POST /bureau/compte/activer' => 'u',
    'GET /appareil/carnet' => {
      ..._avecLesAppels(carnet(jeton!.split('-')[1])),
      'horloge': {'ecart_secondes': 0, 'a_regler': false},
      'conseil': conseil,
    },
    'POST /appareil/gestes' => {
      'accuses': [
        for (final g in (corps as List).cast<Json>())
          vus.putIfAbsent(
            g['cle'] as String,
            () =>
                accuse?.call(g) ??
                {
                  'cle': g['cle'],
                  'statut': 'applique',
                  'deja_recu': false,
                  'code': null,
                  'message': null,
                  'resultat': {'refus': <Json>[]},
                },
          ),
      ],
      'horloge': {'ecart_secondes': 0, 'a_regler': false},
      'conseil': conseil,
    },
    _ => null,
  };
}

/// Un coffre d'essai : il brouille seulement. Le vrai (AES, Keystore) est essayé sur Android.
class CoffreDEssai implements Coffre {
  CoffreDEssai([Directory? d]) : ou = d ?? Directory.systemTemp.createTempSync('pigment_tel_');
  final Directory ou;
  bool perdu = false;

  @override
  Future<String> dossier() async => ou.path;
  @override
  Future<Uint8List> chiffrer(Uint8List clair) async => _brouiller(clair);
  @override
  Future<Uint8List> dechiffrer(Uint8List chiffre) async => _brouiller(chiffre);

  Uint8List _brouiller(Uint8List o) => Uint8List.fromList([for (final x in o) x ^ 0x5a]);
}

/// Android, pour un essai : il garde ce qu'on lui demande d'installer.
class InstallateurDEssai implements Installateur {
  InstallateurDEssai(this.numero, [Directory? d])
    : ou = d ?? Directory.systemTemp.createTempSync('pigment_apk_');
  final int numero;
  final Directory ou;
  final List<List<int>> installes = [];
  bool enPanne = false;
  final List<bool> allume = [];

  @override
  Future<({int numero, String nom})?> version() async => (numero: numero, nom: '2026.11.$numero');
  @override
  Future<String> dossier() async => ou.path;
  @override
  Future<void> garderAllume(bool oui) async => allume.add(oui);
  @override
  Future<void> installer(String chemin) async {
    if (enPanne) throw PlatformException(code: 'VERSION');
    installes.add(await File(chemin).readAsBytes());
  }

  List<String> get fichiers => [for (final f in ou.listSync()) f.uri.pathSegments.last]..sort();
}
