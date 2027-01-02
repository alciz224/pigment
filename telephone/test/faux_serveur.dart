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

Json evaluationDEssai(
  String id, {
  String classe = 'cm2a',
  String matiere = 'math',
  String titre = 'CM2 A · Mathématiques',
  String type = 'Devoir',
  String date = '2026-10-19',
  String? libelle = 'Fractions',
  String compte = '2 notes sur 3',
  String? fermee,
  List<Json> notes = const [
    {'inscription': 'bah', 'statut': 'notee', 'valeur': '12', 'version': 1},
    {'inscription': 'camara', 'statut': 'absent', 'version': 2},
  ],
}) => {
  'evaluation': id,
  'classe': classe,
  'matiere': matiere,
  'titre': titre,
  'type_evaluation': type,
  'periode': '1er trimestre',
  'date': date,
  'libelle': libelle,
  'note_sur': '20',
  'compte_dans_moyenne': true,
  'compte': compte,
  'complete': false,
  'fermee': fermee,
  'notes': notes,
};

Json coursDEssai(String attribution, String classe, String matiere, String nom, List<Json> evaluations) => {
  'attribution': attribution,
  'classe': classe,
  'matiere': matiere,
  'nom': nom,
  'phrase': evaluations.isEmpty ? 'À jour' : '1 évaluation attend ses notes',
  'a_jour': evaluations.isEmpty,
  'evaluations': evaluations,
  'closes': null,
  'types': [
    {'code': 'DEVOIR', 'libelle': 'Devoir'},
    {'code': 'COMPO', 'libelle': 'Composition'},
  ],
  'periodes': [
    {
      'libelle': '1er trimestre',
      'du': '2026-10-01',
      'au': '2026-12-20',
      'dates': 'du 01/10/2026 au 20/12/2026',
    },
    {
      'libelle': '2e trimestre',
      'du': '2027-01-04',
      'au': '2027-03-20',
      'dates': 'du 04/01/2027 au 20/03/2027',
    },
  ],
  'note_sur': '20',
  'creation_impossible': null,
};

/// Fanta Sylla note les maths du CM2 A et du CM2 B, et le français du CM2 A. DIALLO est justifiée
/// le 2 novembre, dispensée de maths cette semaine-là ; SOW est arrivé le 2 novembre.
Json notesDEssai({List<Json>? maths, List<Json> examens = const []}) => {
  'resume': '1 cours sur 3 attend des notes.',
  'classes': [
    {
      'classe': 'cm2a',
      'nom': 'CM2 A',
      'eleves': [
        {'inscription': 'bah', 'nom': 'BAH Aïssatou', 'du': '2026-10-01'},
        {'inscription': 'camara', 'nom': 'CAMARA Mamadou Lamarana', 'du': '2026-10-01'},
        {
          'inscription': 'diallo',
          'nom': 'DIALLO Kadiatou',
          'du': '2026-10-01',
          'justifie': ['2026-11-02'],
          'dispenses': [
            {'matiere': 'math', 'du': '2026-11-02', 'au': '2026-11-07'},
          ],
        },
        {'inscription': 'sow', 'nom': 'SOW Ibrahima', 'du': '2026-11-02'},
        {'inscription': 'zoumana', 'nom': 'ZOUMANIGUI Paul', 'du': '2026-10-01', 'au': '2026-10-12'},
      ],
    },
    {
      'classe': 'cm2b',
      'nom': 'CM2 B',
      'eleves': [
        {'inscription': 'kaba', 'nom': 'KABA Sékou', 'du': '2026-10-01'},
        {'inscription': 'toure', 'nom': 'TOURÉ Mariama', 'du': '2026-10-01'},
      ],
    },
  ],
  'cours': [
    coursDEssai('a-fr', 'cm2a', 'fr', 'Français', []),
    coursDEssai('a-math', 'cm2a', 'math', 'Mathématiques', maths ?? [evaluationDEssai('devoir-1')]),
    coursDEssai('b-math', 'cm2b', 'math', 'Mathématiques', []),
  ],
  'examens': examens,
};

/// CM2 A et CM2 B, du lundi 2 au mardi 3 novembre 2026.
Json carnetDEssai({
  String personne = 'Fanta Sylla',
  List<Json>? momentsA,
  List<String> exclus = const [],
  List<String> choix = const ['present', 'absent', 'retard'],
  Json? notes,
}) => {
  'ecole': 'Groupe scolaire Kaloum',
  'personne': personne,
  'prepare_le': '2026-11-02T07:30:00Z',
  'minutes_proposees': [5, 10, 15, 30],
  'rien': null,
  'notes': notes ?? notesDEssai(),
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

  /// Un accusé par geste ; sans lui (ou s'il ne rend rien), la règle ordinaire.
  Json? Function(Json geste)? accuse;

  /// Un refus à rendre à la place de la réponse, par chemin.
  final Map<String, (int, String, String)> refus = {};

  /// Le serveur reçoit, puis la ligne se coupe avant la réponse.
  final Set<String> coupes = {};
  Duration lenteur = Duration.zero;

  /// Une réponse que l'essai retient, par chemin, jusqu'à ce qu'il la laisse partir.
  final Map<String, Future<void>> retenues = {};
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
    await retenues[chemin];
    final illisible =
        chemin == 'POST /appareil/gestes' &&
        (corps as List).any((g) => (g as Json)['appel']?['classe'] == 'illisible');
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
    for (final g in gestes.where((g) => g['appel'] != null && vus[g['cle']]?['statut'] == 'applique')) {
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

  // --- Les notes --------------------------------------------------------------------------------

  /// Ce que les téléphones ont créé, et chaque note changée depuis le carnet de départ.
  final Map<String, Json> creees = {};
  final Map<String, Map<String, Json>> ecrites = {};

  Json? noteDe(String evaluation, String inscription) {
    final e = ecrites[evaluation]?[inscription];
    if (e != null) return e['statut'] == 'non_saisie' ? null : e;
    for (final v in _evaluations((carnet('fanta')['notes'] as Json?) ?? const {})) {
      if (v['evaluation'] != evaluation) continue;
      return (v['notes'] as List).cast<Json>().where((n) => n['inscription'] == inscription).firstOrNull;
    }
    return null;
  }

  static Iterable<Json> _evaluations(Json n) => [
    for (final c in (n['cours'] as List? ?? const []).cast<Json>())
      ...(c['evaluations'] as List).cast<Json>(),
    ...(n['examens'] as List? ?? const []).cast<Json>(),
  ];

  /// Quelqu'un écrit cette note au bureau.
  void auBureau(String evaluation, String inscription, String? valeur, {String statut = 'notee'}) {
    final version = ((noteDe(evaluation, inscription)?['version'] ?? 0) as int) + 1;
    (ecrites[evaluation] ??= {})[inscription] = {
      'inscription': inscription,
      'statut': statut,
      'valeur': valeur,
      'version': version,
    };
  }

  /// Comme `synchro::geste` : une note changée depuis sa lecture ne s'écrase pas.
  Json _noter(Json g) {
    final e = g['evaluation'] as String;
    final enregistrees = <Json>[], conflits = <Json>[];
    for (final l in (g['lignes'] as List).cast<Json>()) {
      final i = l['inscription'] as String;
      final ici = noteDe(e, i);
      if (ici?['version'] != l['version']) {
        conflits.add({'inscription': i, 'appareil': l, 'serveur': ici});
        continue;
      }
      auBureau(e, i, l['valeur'] as String?, statut: l['statut'] as String);
      enregistrees.add({'inscription': i, 'version': noteDe(e, i)?['version']});
    }
    return {
      'cle': g['cle'],
      'statut': conflits.isEmpty ? 'applique' : 'conflit',
      'deja_recu': false,
      'code': null,
      'message': null,
      'resultat': {
        'evaluation': e,
        'enregistrees': enregistrees,
        'refus': [
          for (final c in conflits)
            {
              'inscription': c['inscription'],
              'code': 'MODIFIEE_ENTRE_TEMPS',
              'message': 'Cette note a changé entre-temps.',
            },
        ],
        'conflits': conflits,
      },
    };
  }

  /// La direction choisit, sur « Postes et téléphones ».
  void trancher({required bool appareil}) {
    for (final MapEntry(key: cle, value: a) in vus.entries.toList()) {
      if (a['statut'] != 'conflit') continue;
      final r = a['resultat'] as Json;
      final forcees = <Json>[];
      if (appareil) {
        for (final c in (r['conflits'] as List).cast<Json>()) {
          final l = c['appareil'] as Json;
          final (e, i) = (r['evaluation'] as String, c['inscription'] as String);
          auBureau(e, i, l['valeur'] as String?, statut: l['statut'] as String);
          forcees.add({'inscription': i, 'version': noteDe(e, i)?['version']});
        }
      }
      vus[cle] = {
        ...a,
        'statut': appareil ? 'force' : 'abandonne',
        'resultat': appareil
            ? {
                'avant': r,
                'force': {'enregistrees': forcees, 'refus': <Json>[], 'conflits': <Json>[]},
              }
            : r,
      };
    }
  }

  Json _avecLesNotes(Json c) {
    final n = c['notes'] as Json?;
    if (n == null) return c;
    for (final v in creees.values) {
      final d = v['demande'] as Json;
      final cours = (n['cours'] as List).cast<Json>().firstWhere((x) => x['attribution'] == d['attribution']);
      final type = (cours['types'] as List).cast<Json>().firstWhere((t) => t['code'] == d['type_evaluation']);
      final classe = (n['classes'] as List).cast<Json>().firstWhere((k) => k['classe'] == cours['classe']);
      cours['evaluations'] = [
        evaluationDEssai(
          v['evaluation'] as String,
          classe: cours['classe'] as String,
          matiere: cours['matiere'] as String,
          titre: '${classe['nom']} · ${cours['nom']}',
          type: type['libelle'] as String,
          date: d['date'] as String,
          libelle: d['libelle'] == type['libelle'] ? null : d['libelle'] as String,
          notes: const [],
        ),
        ...(cours['evaluations'] as List).cast<Json>(),
      ];
    }
    for (final v in _evaluations(n)) {
      final notes = {
        for (final x in (v['notes'] as List).cast<Json>()) x['inscription']: x,
        ...?ecrites[v['evaluation']],
      }..removeWhere((_, x) => x['statut'] == 'non_saisie');
      v['notes'] = notes.values.toList();
      if (ecrites.containsKey(v['evaluation'])) v['compte'] = '${notes.length} notes sur 4';
    }
    return c;
  }

  Json _applique(Json g) {
    if (g['nature'] == 'saisir_notes') return _noter(g);
    if (g['nature'] == 'creer_evaluation') creees[g['evaluation'] as String] = g;
    return {
      'cle': g['cle'],
      'statut': 'applique',
      'deja_recu': false,
      'code': null,
      'message': null,
      'resultat': {'refus': <Json>[]},
    };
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
      ..._avecLesNotes(_avecLesAppels(carnet(jeton!.split('-')[1]))),
      'horloge': {'ecart_secondes': 0, 'a_regler': false},
      'conseil': conseil,
    },
    'POST /appareil/gestes' => {
      'accuses': [
        for (final g in (corps as List).cast<Json>())
          vus.putIfAbsent(g['cle'] as String, () => accuse?.call(g) ?? _applique(g)),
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
