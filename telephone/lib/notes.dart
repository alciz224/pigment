/// Les notes (D-121) : ce que le carnet en dit, ce que la personne a tapé, et ce qui part vers
/// l'école. Aucune règle ici : les élèves, les choix permis et les raisons viennent du moteur.
library;

import 'modele.dart';

/// « 14,5 » → 1450 ; rien si ce n'est pas un nombre. L'école relit la note de toute façon.
int? centiemes(String texte) {
  final m = RegExp(r'^(\d{1,3})(?:[.,](\d{1,2}))?$').firstMatch(texte.trim());
  return m == null ? null : int.parse(m[1]!) * 100 + int.parse((m[2] ?? '').padRight(2, '0'));
}

/// 1450 → « 14,5 », comme l'école l'écrit.
String nombre(int c) {
  final (e, d) = (c ~/ 100, c % 100);
  return d == 0 ? '$e' : '$e,${d % 10 == 0 ? d ~/ 10 : '$d'.padLeft(2, '0')}';
}

/// « 2026-11-12 » → « 12/11/2026 ».
String dateCourte(String d) => d.split('-').reversed.join('/');

class Note {
  const Note(this.statut, this.valeur, [this.version]);

  Note.lue(dynamic j)
    : statut = j is Json ? j['statut'] as String : non,
      valeur = j is Json && j['valeur'] != null ? centiemes(j['valeur'] as String) : null,
      version = j is Json ? j['version'] as int? : null;

  static const non = 'non_saisie';
  static const notee = 'notee';
  static const absent = 'absent';
  static const justifie = 'absent_justifie';
  static const dispense = 'dispense';
  static const rien = Note(non, null);

  static const noms = {absent: 'Absent', justifie: 'Absent justifié', dispense: 'Dispensé'};

  final String statut;
  final int? valeur;

  /// Celle que cette personne a lue : l'école voit ainsi qu'une note a changé entre-temps.
  final int? version;

  bool pareille(Note n) => statut == n.statut && valeur == n.valeur;

  /// « 14,5 », « Absent », « pas de note ».
  String get texte => valeur != null ? nombre(valeur!) : noms[statut] ?? 'pas de note';

  Json get json => {'statut': statut, 'valeur': valeur == null ? null : nombre(valeur!), 'version': version};
}

// --- Dans le carnet ------------------------------------------------------------------------------

class NotesDuCarnet {
  NotesDuCarnet(Json j)
    : resume = j['resume'] as String,
      classes = {for (final c in liste(j['classes'], ClasseNotee.new)) c.id: c},
      cours = liste(j['cours'], Cours.new),
      examens = liste(j['examens'], Evaluation.new);

  final String resume;
  final Map<String, ClasseNotee> classes;
  final List<Cours> cours;

  /// Les épreuves d'examen blanc données à corriger.
  final List<Evaluation> examens;

  Evaluation? evaluation(String id) =>
      cours.expand((c) => c.evaluations).followedBy(examens).where((v) => v.id == id).firstOrNull;

  String? nomDe(String inscription) =>
      classes.values.expand((c) => c.eleves).where((e) => e.inscription == inscription).firstOrNull?.nom;
}

class ClasseNotee {
  ClasseNotee(Json j)
    : id = j['classe'] as String,
      nom = j['nom'] as String,
      eleves = liste(j['eleves'], EleveNote.new);
  final String id;
  final String nom;
  final List<EleveNote> eleves;
}

class EleveNote {
  EleveNote(Json j)
    : inscription = j['inscription'] as String,
      nom = j['nom'] as String,
      _du = j['du'] as String,
      _au = j['au'] as String?,
      _justifie = {for (final d in j['justifie'] as List? ?? const []) d as String},
      _dispenses = liste(
        j['dispenses'],
        (d) => (matiere: d['matiere'] as String, du: d['du'] as String, au: d['au'] as String),
      );
  final String inscription;
  final String nom;
  final String _du;
  final String? _au;
  final Set<String> _justifie;
  final List<({String matiere, String du, String au})> _dispenses;

  static bool _entre(String du, String jour, String? au) =>
      du.compareTo(jour) <= 0 && (au == null || jour.compareTo(au) <= 0);

  bool dansLaClasse(String jour) => _entre(_du, jour, _au);

  /// Ce que le moteur permet de dire de lui ce jour-là, en plus d'une note et d'« absent ».
  List<String> permis(String matiere, String jour) => [
    if (_justifie.contains(jour)) Note.justifie,
    if (_dispenses.any((d) => d.matiere == matiere && _entre(d.du, jour, d.au))) Note.dispense,
  ];
}

class Cours {
  Cours(Json j)
    : attribution = j['attribution'] as String,
      classe = j['classe'] as String,
      matiere = j['matiere'] as String,
      nom = j['nom'] as String,
      phrase = j['phrase'] as String,
      aJour = j['a_jour'] as bool,
      evaluations = liste(j['evaluations'], Evaluation.new),
      closes = j['closes'] as String?,
      types = liste(j['types'], (t) => (code: t['code'] as String, libelle: t['libelle'] as String)),
      periodes = liste(j['periodes'], Periode.new),
      noteSur = j['note_sur'] as String,
      creationImpossible = j['creation_impossible'] as String?;
  final String attribution;
  final String classe;
  final String matiere;
  final String nom;
  final String phrase;
  final bool aJour;
  final List<Evaluation> evaluations;
  final String? closes;
  final List<({String code, String libelle})> types;
  final List<Periode> periodes;
  final String noteSur;
  final String? creationImpossible;
}

class Periode {
  Periode(Json j)
    : libelle = j['libelle'] as String,
      du = j['du'] as String,
      au = j['au'] as String,
      dates = j['dates'] as String;
  final String libelle;
  final String du;
  final String au;
  final String dates;

  /// Ce jour, ou le plus proche dans la période.
  String ramener(String jour) => jour.compareTo(du) < 0
      ? du
      : jour.compareTo(au) > 0
      ? au
      : jour;
}

class Evaluation {
  Evaluation(Json j)
    : id = j['evaluation'] as String,
      classe = j['classe'] as String,
      matiere = j['matiere'] as String,
      titre = j['titre'] as String,
      type = j['type_evaluation'] as String,
      periode = j['periode'] as String,
      date = j['date'] as String,
      libelle = j['libelle'] as String?,
      noteSur = j['note_sur'] as String,
      compteDansMoyenne = j['compte_dans_moyenne'] as bool,
      compte = j['compte'] as String? ?? '',
      complete = j['complete'] as bool? ?? false,
      fermee = j['fermee'] as String?,
      notes = {for (final n in liste(j['notes'], (n) => n)) n['inscription'] as String: Note.lue(n)};
  final String id;
  final String classe;
  final String matiere;

  /// « CM2 A · Mathématiques ».
  final String titre;
  final String type;
  final String periode;
  final String date;
  final String? libelle;
  final String noteSur;
  final bool compteDansMoyenne;
  final String compte;
  final bool complete;
  final String? fermee;
  final Map<String, Note> notes;

  /// De quoi la montrer encore quand le carnet ne l'a pas (pas encore, ou plus).
  Json get fiche => {
    'evaluation': id,
    'classe': classe,
    'matiere': matiere,
    'titre': titre,
    'type_evaluation': type,
    'periode': periode,
    'date': date,
    'libelle': libelle,
    'note_sur': noteSur,
    'compte_dans_moyenne': compteDansMoyenne,
  };
}

// --- Ce que la personne tape ---------------------------------------------------------------------

/// Une ligne touchée : ce qui est tapé, même mal écrit, et la note qu'on avait sous les yeux.
class Touche {
  const Touche(this.statut, this.texte, this.vu);
  final String statut;
  final String texte;
  final Note vu;

  Json get json => {'statut': statut, 'texte': texte, 'vu': vu.json};
  static Touche lue(Json j) => Touche(j['statut'] as String, j['texte'] as String, Note.lue(j['vu']));
}

/// Des notes commencées et pas enregistrées : elles se retrouvent si le téléphone s'éteint.
class Brouillon {
  Brouillon({required this.auteur, required this.fiche, this.demande, required this.touches});

  Brouillon.lu(Json j)
    : auteur = j['auteur'] as String,
      fiche = Evaluation(j['fiche'] as Json),
      demande = j['demande'] as Json?,
      touches = (j['touches'] as Json).map((k, t) => MapEntry(k, Touche.lue(t as Json)));

  final String auteur;
  final Evaluation fiche;

  /// L'évaluation est à créer.
  final Json? demande;
  final Map<String, Touche> touches;

  Json get json => {
    'auteur': auteur,
    'fiche': fiche.fiche,
    'demande': demande,
    'touches': touches.map((k, t) => MapEntry(k, t.json)),
  };
}

// --- Ce qui part ---------------------------------------------------------------------------------

/// Une note changée des deux côtés : la direction choisit (D38).
typedef Conflit = ({String inscription, Note ici, Note ecole});

/// « vous avez mis 16, l'école a 18 ».
String ditConflit(Conflit c) {
  final ici = c.ici.statut == Note.non
      ? 'vous avez effacé la note'
      : 'vous avez mis ${c.ici.texte.toLowerCase()}';
  final ecole = c.ecole.statut == Note.non
      ? "l'école n'en a plus"
      : "l'école a ${c.ecole.texte.toLowerCase()}";
  return '$ici, $ecole';
}

/// Les notes d'une évaluation, et l'évaluation elle-même quand l'école ne l'a pas encore.
class EnvoiNotes extends Envoi {
  EnvoiNotes({
    required super.cle,
    required super.faitLe,
    required super.auteur,
    required super.auteurNom,
    required this.evaluation,
    required this.saisies,
    this.demande,
    this.cleCreation,
  }) : nombre = saisies.length,
       super(titre: evaluation.titre);

  EnvoiNotes.lu(super.j)
    : evaluation = Evaluation(j['fiche'] as Json),
      demande = j['demande'] as Json?,
      cleCreation = j['cle_creation'] as String?,
      creee = j['creee'] as bool,
      nombre = j['nombre'] as int,
      saisies = _notes(j['saisies']),
      versions = (j['versions'] as Json).cast(),
      refusees = {for (final r in j['refusees'] as List) r as String},
      conflits = liste(j['conflits'], _conflit),
      super.lu();

  final Evaluation evaluation;
  final Json? demande;
  final String? cleCreation;
  bool creee = false;

  /// Combien de notes il portait ; elles s'effacent d'ici une fois relues dans le carnet.
  int nombre;
  Map<String, Note> saisies;

  /// La version de chaque note rangée par l'école.
  Map<String, int?> versions = {};
  Set<String> refusees = {};
  List<Conflit> conflits = [];

  bool get aCreer => demande != null && !creee;

  static Map<String, Note> _notes(dynamic j) => (j as Json).map((k, n) => MapEntry(k, Note.lue(n)));
  static Conflit _conflit(Json j) =>
      (inscription: j['inscription'] as String, ici: Note.lue(j['appareil']), ecole: Note.lue(j['serveur']));

  @override
  bool get aVoir => super.aVoir || lignes.isNotEmpty;

  @override
  List<Json> get gestes => [
    if (aCreer)
      {
        'cle': cleCreation,
        'fait_le': faitLe.toIso8601String(),
        'nature': 'creer_evaluation',
        'evaluation': evaluation.id,
        'demande': demande,
      },
    if (saisies.isNotEmpty)
      {
        'cle': cle,
        'fait_le': faitLe.toIso8601String(),
        'nature': 'saisir_notes',
        'evaluation': evaluation.id,
        'lignes': [
          for (final MapEntry(key: i, value: n) in saisies.entries) {'inscription': i, ...n.json},
        ],
      },
  ];

  /// Le premier geste qui n'est pas passé parle pour les deux.
  @override
  bool ranger(Map<String, Json> accuses, Carnet? carnet) {
    if (aCreer) {
      final a = accuses[cleCreation];
      switch (a?['statut']) {
        case 'applique' || 'force':
          creee = true;
        case null || 'a_reessayer':
          return false;
        default:
          return _refuser(a!);
      }
    }
    if (saisies.isEmpty) {
      etat = Envoi.envoye;
      return true;
    }
    final a = accuses[cle];
    final r = a?['resultat'];
    switch (a?['statut']) {
      case null || 'a_reessayer':
        return false;
      case 'applique':
        _lire(r as Json, carnet);
        etat = Envoi.envoye;
      case 'conflit':
        _lire(r as Json, carnet);
        etat = Envoi.conflit;
      case 'force':
        _enregistrees((r as Json)['force']);
        conflits = [];
        etat = Envoi.envoye;
        dansLeCarnet = false;
        message = 'La direction a choisi : votre saisie est gardée.';
      case 'abandonne':
        etat = Envoi.envoye;
        dansLeCarnet = false;
        message = "La direction a choisi : les notes de l'école restent.";
      default:
        return _refuser(a!);
    }
    return true;
  }

  bool _refuser(Json a) {
    etat = Envoi.refuse;
    message = a['message'] as String?;
    return true;
  }

  void _enregistrees(dynamic bilan) {
    for (final n in liste((bilan as Json)['enregistrees'], (n) => n)) {
      versions[n['inscription'] as String] = n['version'] as int?;
    }
  }

  void _lire(Json bilan, Carnet? carnet) {
    conflits = liste(bilan['conflits'], _conflit);
    // Redemandé pendant que la direction choisit : le reste est déjà rangé.
    if (etat == Envoi.conflit) return;
    _enregistrees(bilan);
    final refus = liste(
      bilan['refus'],
      (r) => r,
    ).where((r) => !conflits.any((c) => c.inscription == r['inscription'])).toList();
    refusees = {for (final r in refus) r['inscription'] as String};
    lignes = [
      for (final r in refus)
        '${carnet?.notes?.nomDe(r['inscription'] as String) ?? 'Un élève'} : ${r['message']}',
    ];
  }

  /// Une note changée une seconde fois avant que la première ne soit partie porte la version que
  /// l'école vient de rendre : personne n'est en conflit avec soi-même.
  void suivre(EnvoiNotes avant) {
    for (final MapEntry(key: i, value: n) in saisies.entries.toList()) {
      if (avant.versions.containsKey(i) && avant.saisies[i]?.version == n.version) {
        saisies[i] = Note(n.statut, n.valeur, avant.versions[i]);
      }
    }
  }

  /// Refusé : ce qui a été tapé ensuite pour la même évaluation l'aurait été aussi. Un seul envoi
  /// le garde, à reprendre d'un coup.
  void avaler(EnvoiNotes apres) {
    saisies = {...saisies, ...apres.saisies};
    nombre = saisies.length;
  }

  @override
  void relu() {
    super.relu();
    final disputees = etat == Envoi.conflit ? {for (final c in conflits) c.inscription} : <String>{};
    saisies.removeWhere((i, _) => !disputees.contains(i));
    if (etat != Envoi.conflit) conflits = [];
  }

  @override
  Json get json => {
    ...super.json,
    'fiche': evaluation.fiche,
    'demande': demande,
    'cle_creation': cleCreation,
    'creee': creee,
    'nombre': nombre,
    'saisies': saisies.map((i, n) => MapEntry(i, n.json)),
    'versions': versions,
    'refusees': refusees.toList(),
    'conflits': [
      for (final c in conflits)
        {'inscription': c.inscription, 'appareil': c.ici.json, 'serveur': c.ecole.json},
    ],
  };
}
