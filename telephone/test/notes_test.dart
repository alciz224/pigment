/// D-121, sans écran : ce que le téléphone sait des notes, garde, envoie et apprend de l'école.
library;

import 'dart:io';

import 'package:flutter_test/flutter_test.dart' hide Evaluation;
import 'package:telephone/modele.dart';
import 'package:telephone/notes.dart';
import 'package:telephone/telephone.dart';

import 'faux_serveur.dart';

final _heure = DateTime.utc(2026, 11, 2, 8, 5);
const _gestes = 'POST /appareil/gestes';

Future<Telephone> _ouvrir(CoffreDEssai c) => Telephone.ouvrir(c, maintenant: () => _heure);

Future<(Telephone, FauxServeur, CoffreDEssai)> _pret([String qui = 'fanta']) async {
  final s = await FauxServeur.ouvrir();
  final c = CoffreDEssai();
  final t = await _ouvrir(c);
  await t.relier(s.adresse, 'ABCD2345');
  await t.entrer(qui, 'secret');
  await t.synchroniser();
  addTearDown(s.fermer);
  return (t, s, c);
}

Evaluation _devoir(Telephone t) => t.evaluation('devoir-1')!;
Cours _maths(Telephone t) => t.notes!.cours.firstWhere((c) => c.attribution == 'a-math');
String _sue(Telephone t, String qui, [String evaluation = 'devoir-1']) =>
    t.notesSues(t.evaluation(evaluation)!)[qui]?.texte ?? '—';

Future<void> _noter(Telephone t, Map<String, Note> n, {bool partir = true}) async {
  final sues = t.notesSues(_devoir(t));
  await t.enregistrerNotes(_devoir(t), null, {
    for (final MapEntry(key: i, value: x) in n.entries) i: Note(x.statut, x.valeur, sues[i]?.version),
  });
  if (partir) await t.synchroniser();
}

Note _n(int centiemes) => Note(Note.notee, centiemes);

(Evaluation, Json) _neuve(String id, {String date = '2026-11-02'}) => (
  Evaluation({
    'evaluation': id,
    'classe': 'cm2a',
    'matiere': 'math',
    'titre': 'CM2 A · Mathématiques',
    'type_evaluation': 'Composition',
    'periode': '1er trimestre',
    'date': date,
    'note_sur': '20',
    'compte_dans_moyenne': true,
  }),
  {
    'attribution': 'a-math',
    'type_evaluation': 'COMPO',
    'libelle': 'Composition',
    'date': date,
    'note_sur': '20',
    'compte_dans_moyenne': true,
  },
);

List<Json> _lignes(Json geste) => (geste['lignes'] as List).cast<Json>();

void main() {
  test('les nombres se lisent et s\'écrivent comme à l\'école', () {
    for (final (texte, lu, ecrit) in [
      ('14', 1400, '14'),
      ('14,5', 1450, '14,5'),
      ('14.5', 1450, '14,5'),
      ('0,05', 5, '0,05'),
      ('9,75', 975, '9,75'),
      ('12.00', 1200, '12'),
    ]) {
      expect(centiemes(texte), lu, reason: texte);
      expect(nombre(lu), ecrit, reason: texte);
    }
    for (final faux in ['', '1,', ',5', '1,234', 'a', '-3', '1 2', '1000']) {
      expect(centiemes(faux), isNull, reason: faux);
    }
  });

  test("les élèves d'un jour, et ce qu'on peut dire d'eux", () async {
    final (t, _, _) = await _pret();
    final eleves = {for (final e in t.notes!.classes['cm2a']!.eleves) e.inscription: e};
    List<String> la(String jour) => [
      for (final e in eleves.values)
        if (e.dansLaClasse(jour)) e.inscription,
    ];
    expect(la('2026-10-12'), ['bah', 'camara', 'diallo', 'zoumana']);
    expect(la('2026-10-13'), ['bah', 'camara', 'diallo']);
    expect(la('2026-11-02'), ['bah', 'camara', 'diallo', 'sow']);
    final d = eleves['diallo']!;
    expect(d.permis('math', '2026-11-02'), [Note.justifie, Note.dispense]);
    expect(d.permis('fr', '2026-11-02'), [Note.justifie]);
    expect(d.permis('math', '2026-11-07'), [Note.dispense]);
    expect(d.permis('math', '2026-11-08'), isEmpty);
    // Un serveur d'avant D-121 : pas de notes, l'appel marche.
    final c = carnetDEssai()..remove('notes');
    expect(Carnet(c).notes, isNull);
  });

  test("sans réseau, des notes attendent ; au retour elles partent, puis le carnet les dit", () async {
    final (t, s, c) = await _pret();
    final port = s.port;
    await s.fermer();
    await _noter(t, {'bah': _n(1450)});
    await _noter(t, {'diallo': _n(800), 'camara': _n(1000)});
    await _noter(t, {'diallo': const Note(Note.non, null)});
    // Jamais parties : un seul envoi, complété à mesure.
    final x = t.envois.single as EnvoiNotes;
    expect(x.nombre, 3);
    expect((_sue(t, 'bah'), _sue(t, 'camara'), _sue(t, 'diallo')), ('14,5', '10', 'pas de note'));
    // Fermé puis rouvert.
    final t2 = await _ouvrir(c);
    expect(_sue(t2, 'bah'), '14,5');
    final s2 = await FauxServeur.ouvrir(port: port);
    addTearDown(s2.fermer);
    await t2.synchroniser();
    final g = s2.gestes.single;
    expect((g['nature'], g['evaluation']), ('saisir_notes', 'devoir-1'));
    expect(_lignes(g).first, {'inscription': 'bah', 'statut': 'notee', 'valeur': '14,5', 'version': 1});
    expect(t2.enAttente, 0);
    expect(_sue(t2, 'bah'), '14,5');
    expect(_devoir(t2).notes['bah']!.version, 2, reason: 'le carnet relu fait foi');
    // Rien ne se garde deux fois : les notes ne sont plus dans l'envoi (T13).
    final fini = t2.envois.single as EnvoiNotes;
    expect((fini.saisies.length, fini.nombre, fini.dansLeCarnet), (0, 3, true));
  });

  test('une évaluation créée hors réseau part avec ses notes, une seule fois', () async {
    final (t, s, _) = await _pret();
    final port = s.port;
    await s.fermer();
    final (v, demande) = _neuve('neuve');
    await t.enregistrerNotes(v, demande, {'bah': _n(1200)});
    await t.synchroniser();
    expect(t.evaluationsDe(_maths(t)).map((v) => v.id), [
      'neuve',
      'devoir-1',
    ], reason: 'la plus récente en haut');
    // Corrigée avant de partir : la dernière description est la bonne, et les notes restent.
    final (v2, demande2) = _neuve('neuve', date: '2026-10-29');
    await t.enregistrerNotes(v2, demande2, const {});
    await t.enregistrerNotes(v2, null, {'camara': const Note(Note.absent, null)});
    expect(t.envois, hasLength(1));
    // L'école reçoit, la réponse se perd ; une note de plus est saisie.
    final s2 = await FauxServeur.ouvrir(port: port)
      ..coupes.add(_gestes);
    addTearDown(s2.fermer);
    await t.synchroniser();
    expect(t.dejaPartie('neuve'), isTrue);
    await t.enregistrerNotes(v2, demande2, {'bah': Note(Note.notee, 1300, t.notesSues(v2)['bah']!.version)});
    await t.synchroniser();
    expect(t.enAttente, 2);
    s2.coupes.clear();
    await t.synchroniser();
    expect(t.enAttente, 0);
    expect(t.aVoir, 0);
    final creations = s2.gestes.where((g) => g['nature'] == 'creer_evaluation').toList();
    expect({for (final g in creations) g['cle']}, hasLength(1), reason: 'la même clé, renvoyée');
    expect(creations.first['demande']['date'], '2026-10-29');
    // Deux saisies de la même évaluation ne voyagent jamais ensemble, et la seconde suit la première.
    for (final r in s2.recus.where((r) => r.chemin == _gestes)) {
      final saisies = (r.corps as List).where((g) => (g as Json)['nature'] == 'saisir_notes');
      expect(saisies.length, lessThan(2));
    }
    expect(s2.noteDe('neuve', 'bah')!['valeur'], '13');
    expect(s2.noteDe('neuve', 'camara')!['statut'], 'absent');
    expect(t.evaluation('neuve')!.notes, hasLength(2));
    expect(t.evaluationsDe(_maths(t)).map((v) => v.id), ['neuve', 'devoir-1']);
  });

  test('créée sans note, elle part seule', () async {
    final (t, s, _) = await _pret();
    final (v, demande) = _neuve('vide');
    await t.enregistrerNotes(v, demande, const {});
    await t.synchroniser();
    expect(s.gestes.single['nature'], 'creer_evaluation');
    expect(t.envois.single.etat, Envoi.envoye);
    expect(t.evaluation('vide')!.compte, '2 notes sur 3');
  });

  test("personne n'est en conflit avec soi-même", () async {
    final (t, s, _) = await _pret();
    await _noter(t, {'bah': _n(1000)});
    await _noter(t, {'bah': _n(1100)});
    // Le carnet ne se relit pas : la version vient de la réponse de l'école.
    s.refus['GET /appareil/carnet'] = (503, 'INDISPONIBLE', 'Un instant.');
    await _noter(t, {'bah': _n(1200)});
    await _noter(t, {'bah': const Note(Note.non, null)});
    await _noter(t, {'bah': _n(1300)});
    // Et pendant que l'école répond lentement, une note se corrige deux fois.
    s.lenteur = const Duration(milliseconds: 60);
    await _noter(t, {'bah': _n(1400)}, partir: false);
    await Future<void>.delayed(const Duration(milliseconds: 90));
    await _noter(t, {'bah': _n(1500)}, partir: false);
    await _noter(t, {'bah': _n(1600)}, partir: false);
    await t.synchroniser();
    s.lenteur = Duration.zero;
    s.refus.clear();
    await t.synchroniser();
    expect({for (final x in t.envois) x.etat}, {Envoi.envoye});
    expect(s.noteDe('devoir-1', 'bah')!['valeur'], '16');
  });

  for (final gardee in [true, false]) {
    test(
      "une note changée à l'école attend le choix de la direction (${gardee ? 'la sienne' : "l'école"})",
      () async {
        final (t, s, c) = await _pret();
        s.auBureau('devoir-1', 'bah', '18');
        await _noter(t, {'bah': _n(900), 'diallo': _n(1100)});
        final x = t.envois.single as EnvoiNotes;
        expect(x.etat, Envoi.conflit);
        expect((x.conflits.single.ici.texte, x.conflits.single.ecole.texte), ('9', '18'));
        expect(t.conflitDe('devoir-1', 'bah')!.ecole.texte, '18');
        expect(t.conflitDe('devoir-1', 'diallo'), isNull);
        expect((_sue(t, 'bah'), _sue(t, 'diallo')), ('18', '11'), reason: "ce que l'école a");
        expect(t.aVoir, 0, reason: "rien à refaire : c'est à la direction");
        // Rouvert, il redemande avec la même clé, sans les notes déjà rangées.
        final t2 = await _ouvrir(c);
        await t2.synchroniser();
        expect({for (final g in s.gestes) g['cle']}, hasLength(1));
        expect(_lignes(s.gestes.last), hasLength(1));
        expect(t2.envois.single.etat, Envoi.conflit);
        s.trancher(appareil: gardee);
        await t2.synchroniser();
        expect(t2.envois.single.etat, Envoi.envoye);
        expect(
          t2.envois.single.message,
          contains(gardee ? 'votre saisie est gardée' : "les notes de l'école restent"),
        );
        expect(_sue(t2, 'bah'), gardee ? '9' : '18');
        expect(t2.conflitDe('devoir-1', 'bah'), isNull);
        // La suite se note normalement.
        await _noter(t2, {'bah': _n(1000)});
        expect(t2.envois.first.etat, Envoi.envoye);
        expect(s.noteDe('devoir-1', 'bah')!['valeur'], '10');
      },
    );
  }

  test('un refus garde les notes : elles se reprennent, avec ce qui a été tapé ensuite', () async {
    final (t, s, _) = await _pret();
    s.accuse = (g) => g['nature'] != 'saisir_notes'
        ? null
        : {
            'cle': g['cle'],
            'statut': 'refuse',
            'code': 'PERIODE_CLOTUREE',
            'message': 'Cette période est clôturée.',
            'resultat': null,
          };
    s.lenteur = const Duration(milliseconds: 60);
    await _noter(t, {'bah': _n(900), 'camara': _n(1000)}, partir: false);
    await Future<void>.delayed(const Duration(milliseconds: 90));
    await _noter(t, {'bah': _n(950)}, partir: false);
    expect(t.envois, hasLength(2), reason: "le premier est en route");
    await t.synchroniser();
    final x = t.envois.single as EnvoiNotes;
    expect((x.etat, x.message, x.nombre), (Envoi.refuse, 'Cette période est clôturée.', 2));
    expect(x.saisies['bah']!.texte, '9,5');
    expect(t.aVoir, 1);
    expect(_sue(t, 'bah'), '12', reason: "l'école a gardé la sienne");
    // La période rouverte, l'envoi repart sous une autre clé : l'école garde l'ancien refus.
    s.accuse = null;
    await _noter(t, {'bah': _n(950)});
    expect(t.envois.single.etat, Envoi.envoye);
    expect({for (final g in s.gestes) g['cle']}, hasLength(2));
  });

  test("la création refusée parle pour les notes ; corrigée, tout repart", () async {
    final (t, s, _) = await _pret();
    s.accuse = (g) => {
      'cle': g['cle'],
      'statut': 'refuse',
      'code': 'X',
      'message': g['nature'] == 'creer_evaluation'
          ? 'Aucune période à cette date.'
          : 'Évaluation introuvable.',
      'resultat': null,
    };
    final (v, demande) = _neuve('neuve', date: '2026-12-25');
    await t.enregistrerNotes(v, demande, {'bah': _n(1200)});
    await t.synchroniser();
    expect(t.envois.single.message, 'Aucune période à cette date.');
    expect(t.dejaPartie('neuve'), isFalse);
    s.accuse = null;
    final (v2, demande2) = _neuve('neuve');
    await t.enregistrerNotes(v2, demande2, {'bah': _n(1200)});
    await t.synchroniser();
    expect(t.envois.single.etat, Envoi.envoye);
    expect(s.creees['neuve']!['demande']['date'], '2026-11-02');
    expect(s.noteDe('neuve', 'bah')!['valeur'], '12');
    expect({for (final g in s.gestes) g['cle']}, hasLength(4), reason: "aucune clé refusée ne resert");
  });

  test("une panne au milieu : ce qui est passé l'est, le reste attend sa suite", () async {
    final (t, s, _) = await _pret();
    var panne = true;
    s.accuse = (g) => panne && g['nature'] == 'saisir_notes'
        ? {'cle': g['cle'], 'statut': 'a_reessayer', 'code': null, 'message': null, 'resultat': null}
        : null;
    final (v, demande) = _neuve('neuve');
    await t.enregistrerNotes(v, demande, {'bah': _n(1200)});
    await t.synchroniser();
    expect((t.enAttente, t.reseau), (1, Reseau.refus));
    expect(t.refus, contains('repartiront'));
    panne = false;
    s.vus.removeWhere((_, a) => a['statut'] == 'a_reessayer');
    final avant = s.gestes.length;
    await t.synchroniser();
    expect(t.enAttente, 0);
    expect(s.gestes.skip(avant).map((g) => g['nature']), ['saisir_notes'], reason: 'déjà créée');
  });

  test("une note que l'école ne prend pas se dit, les autres passent", () async {
    final (t, s, _) = await _pret();
    s.accuse = (g) => {
      'cle': g['cle'],
      'statut': 'applique',
      'code': null,
      'message': null,
      'resultat': {
        'enregistrees': [
          {'inscription': 'camara', 'version': 3},
        ],
        'refus': [
          {
            'inscription': 'bah',
            'code': 'JUSTIFICATION_INCONNUE',
            'message': "Aucune absence justifiée ce jour-là.",
          },
        ],
        'conflits': <Json>[],
      },
    };
    await _noter(t, {'bah': const Note(Note.justifie, null), 'camara': _n(1000)});
    expect(t.envois.single.lignes, ["BAH Aïssatou : Aucune absence justifiée ce jour-là."]);
    expect((t.envois.single.etat, t.aVoir), (Envoi.envoye, 1));
    expect(_sue(t, 'bah'), '12', reason: "ce que l'école a");
    s.accuse = null;
    await _noter(t, {'bah': _n(700)});
    expect(t.aVoir, 0, reason: 'revue sur la feuille');
  });

  test("vu : la raison s'efface, mais la note que la direction doit choisir reste suivie", () async {
    final (t, s, c) = await _pret();
    s.accuse = (g) => {
      'cle': g['cle'],
      'statut': 'conflit',
      'code': null,
      'message': 'Une note a changé entre-temps.',
      'resultat': {
        'enregistrees': <Json>[],
        'refus': [
          {'inscription': 'camara', 'code': 'JUSTIFICATION_INCONNUE', 'message': 'Aucune absence justifiée.'},
        ],
        'conflits': [
          {
            'inscription': 'bah',
            'appareil': {'statut': 'notee', 'valeur': '9'},
            'serveur': {'statut': 'notee', 'valeur': '18', 'version': 4},
          },
        ],
      },
    };
    await _noter(t, {'bah': _n(900), 'camara': const Note(Note.justifie, null)});
    expect(t.aVoir, 1);
    await t.retirer(t.envois.single);
    final t2 = await _ouvrir(c);
    await t2.synchroniser();
    expect((t2.aVoir, t2.conflitDe('devoir-1', 'bah')?.ecole.texte), (0, '18'));
  });

  test("la note choisie par la direction se voit, même si le carnet n'a pas pu se relire", () async {
    final (t, s, _) = await _pret();
    s.auBureau('devoir-1', 'bah', '18');
    await _noter(t, {'bah': _n(900)});
    expect(_sue(t, 'bah'), '18');
    s
      ..trancher(appareil: true)
      ..refus['GET /appareil/carnet'] = (503, 'INDISPONIBLE', 'Un instant.');
    await t.synchroniser();
    expect(_sue(t, 'bah'), '9');
  });

  test('deux personnes, une même épreuve : à chacune son brouillon', () async {
    final (t, _, _) = await _pret();
    Map<String, Touche> dit(String n) => {'bah': Touche(Note.notee, n, Note.rien)};
    await t.garderBrouillon(_devoir(t), null, dit('7'));
    await t.sortir();
    await t.entrer('bangoura', 'secret');
    await t.synchroniser();
    await t.garderBrouillon(_devoir(t), null, dit('8'));
    await t.garderBrouillon(_devoir(t), null, null);
    await t.sortir();
    await t.entrer('fanta', 'secret');
    expect(t.brouillon('devoir-1')!.touches['bah']!.texte, '7');
  });

  test('le brouillon se garde chiffré, pour son auteur seulement, et finit à l\'enregistrement', () async {
    final (t, _, c) = await _pret();
    final touches = {'bah': const Touche(Note.notee, '1,', Note(Note.notee, 1200, 1))};
    await t.garderBrouillon(_devoir(t), null, touches);
    for (final f in Directory('${c.ou.path}/pigment').listSync().whereType<File>()) {
      expect(String.fromCharCodes(f.readAsBytesSync()).contains('devoir-1'), isFalse);
    }
    final t2 = await _ouvrir(c);
    final b = t2.brouillons.single;
    expect((b.fiche.titre, b.touches['bah']!.texte), ('CM2 A · Mathématiques', '1,'));
    expect(b.touches['bah']!.vu.version, 1);
    await t2.sortir();
    await t2.entrer('bangoura', 'secret');
    expect(t2.brouillons, isEmpty);
    await t2.sortir();
    await t2.entrer('fanta', 'secret');
    await t2.synchroniser();
    expect(t2.brouillons, hasLength(1));
    await _noter(t2, {'bah': _n(1000)});
    expect(t2.brouillons, isEmpty);
  });

  test("les envois gardés par l'application d'avant se lisent encore", () {
    final x = Envoi.lire({
      'cle': 'k',
      'fait_le': '2026-11-02T08:05:00.000Z',
      'auteur': 'u',
      'auteur_nom': 'Fanta',
      'moment': matinA,
      'titre': 'CM2 A, matin',
      'appel': {'classe': 'cm2a', 'manquants': <Json>[]},
      'etat': 'attente',
      'tente': true,
      'dans_le_carnet': false,
      'message': null,
      'lignes': <String>[],
    });
    expect(x, isA<EnvoiAppel>());
    expect(x.gestes.single['nature'], 'faire_l_appel');
    final e = EcoleReliee.lue({
      'id': '1',
      'nom': 'E',
      'adresse': 'http://a',
      'cle': 'c',
      'envois': [x.json],
    });
    expect(e.brouillons, isEmpty);
    expect(e.envois.single.tente, isTrue);
  });
}
