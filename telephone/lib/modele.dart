/// Ce que le moteur donne au téléphone (D-119) : le carnet. Aucune règle ici : on lit, on range.
library;

typedef Json = Map<String, dynamic>;

List<T> _liste<T>(dynamic v, T Function(Json) lire) => [
  for (final x in (v as List? ?? const [])) lire(x as Json),
];

Set<String> _ids(dynamic v) => {for (final x in (v as List? ?? const [])) x as String};

/// « 12:00:00.0 » → 720.
int _minutes(String heure) {
  final p = heure.split(':');
  return int.parse(p[0]) * 60 + int.parse(p[1]);
}

class Carnet {
  Carnet(Json j)
    : ecole = j['ecole'] as String,
      personne = j['personne'] as String,
      prepareLe = DateTime.parse(j['prepare_le'] as String).toUtc(),
      minutes = [for (final n in j['minutes_proposees'] as List) n as int],
      rien = j['rien'] as String?,
      classes = {for (final c in _liste(j['classes'], Classe.new)) c.id: c},
      jours = _liste(j['jours'], Jour.new);

  final String ecole;
  final String personne;
  final DateTime prepareLe;
  final List<int> minutes;
  final String? rien;
  final Map<String, Classe> classes;
  final List<Jour> jours;

  Jour? jour(DateTime t) {
    final date = t.toIso8601String().substring(0, 10);
    return jours.where((j) => j.date == date).firstOrNull;
  }
}

class Classe {
  Classe(Json j)
    : id = j['classe'] as String,
      nom = j['nom'] as String,
      eleves = _liste(j['eleves'], Eleve.new);
  final String id;
  final String nom;
  final List<Eleve> eleves;
}

class Eleve {
  Eleve(Json j) : inscription = j['inscription'] as String, nom = j['nom'] as String;
  final String inscription;
  final String nom;
}

class Jour {
  Jour(Json j)
    : date = j['date'] as String,
      titre = j['titre'] as String,
      rien = j['rien'] as String?,
      groupes = _liste(j['groupes'], Groupe.new);
  final String date;
  final String titre;
  final String? rien;
  final List<Groupe> groupes;
}

class Groupe {
  Groupe(Json j) : titre = j['titre'] as String?, feuilles = _liste(j['feuilles'], Feuille.new);
  final String? titre;
  final List<Feuille> feuilles;
}

class Feuille {
  Feuille(Json j)
    : classe = j['classe'] as String,
      matiere = j['matiere'] as String?,
      heures = j['heures'] as String?,
      choix = [for (final c in j['choix'] as List) c as String],
      pasInscrits = _ids(j['pas_inscrits']),
      exclus = _ids(j['exclus']),
      moments = _liste(j['moments'], Moment.new);
  final String classe;
  final String? matiere;
  final String? heures;
  final List<String> choix;
  final Set<String> pasInscrits;
  final Set<String> exclus;
  final List<Moment> moments;

  /// Le moment à montrer d'abord : le dernier qui a commencé ; un moment facultatif seulement
  /// quand l'autre est fait. Les autres restent à portée de doigt.
  Moment maintenant(DateTime t, bool Function(Moment) fait) {
    final m = t.hour * 60 + t.minute;
    final ouverts = moments.where((x) => x.ferme == null).toList();
    final commences = ouverts.where((x) => x.des <= m).toList();
    final courant = commences.where((x) => !x.facultatif).lastOrNull ?? ouverts.firstOrNull ?? moments.first;
    if (!fait(courant)) return courant;
    return commences.where((x) => x.facultatif && !fait(x)).lastOrNull ?? courant;
  }

  /// Ceux dont la liste du jour dit où ils en sont : l'après-midi, un matin oublié se voit encore.
  List<Moment> commences(DateTime t) {
    final c = moments.where((x) => x.des <= t.hour * 60 + t.minute).toList();
    return c.isEmpty ? [moments.first] : c;
  }
}

class Moment {
  Moment(Json j)
    : cle = j['cle'] as String,
      nom = j['nom'] as String,
      des = _minutes(j['des'] as String),
      facultatif = j['facultatif'] as bool,
      ferme = j['ferme'] as String?,
      fait = j['fait'] as String?,
      envoi = j['envoi'] as Json?,
      signales = {for (final s in _liste(j['signales'], Signale.new)) s.inscription: s};
  final String cle;
  final String nom;
  final int des;
  final bool facultatif;
  final String? ferme;
  final String? fait;

  /// À renvoyer tel quel, avec les manquants ; rien quand il n'y a pas cours.
  final Json? envoi;
  final Map<String, Signale> signales;
}

class Signale {
  Signale(Json j)
    : inscription = j['inscription'] as String,
      etat = j['etat'] as String,
      minutes = j['minutes_retard'] as int?,
      commentaire = j['commentaire'] as String?,
      detail = j['detail'] as String?,
      aRenvoyer = j['a_renvoyer'] as Json?,
      justifiee = j['justifiee'] as bool? ?? false;
  final String inscription;
  final String etat;
  final int? minutes;
  final String? commentaire;
  final String? detail;
  final Json? aRenvoyer;
  final bool justifiee;
}

/// Un appel enregistré sur le téléphone : il part vers l'école dès qu'elle est à portée.
class Envoi {
  Envoi({
    required this.cle,
    required this.faitLe,
    required this.auteur,
    required this.auteurNom,
    required this.moment,
    required this.titre,
    required this.appel,
    this.etat = attente,
    this.tente = false,
    this.dansLeCarnet = false,
    this.message,
    this.lignes = const [],
  });

  Envoi.lu(Json j)
    : cle = j['cle'] as String,
      faitLe = DateTime.parse(j['fait_le'] as String).toUtc(),
      auteur = j['auteur'] as String,
      auteurNom = j['auteur_nom'] as String,
      moment = j['moment'] as String,
      titre = j['titre'] as String,
      appel = j['appel'] as Json,
      etat = j['etat'] as String,
      tente = j['tente'] as bool,
      dansLeCarnet = j['dans_le_carnet'] as bool,
      message = j['message'] as String?,
      lignes = [for (final l in j['lignes'] as List) l as String];

  static const attente = 'attente';
  static const envoye = 'envoye';
  static const refuse = 'refuse';

  final String cle;
  final DateTime faitLe;
  final String auteur;
  final String auteurNom;

  /// Le moment du carnet qu'il remplit.
  final String moment;

  /// « CM2 A · Mathématiques, matin ».
  final String titre;
  final Json appel;
  String etat;

  /// Parti au moins une fois : l'école l'a peut-être reçu, il ne se remplace plus.
  bool tente;

  /// Le carnet a été relu depuis : c'est lui qui dit ce que l'école a gardé.
  bool dansLeCarnet;
  String? message;

  /// Les élèves que l'école n'a pas pris en compte, et pourquoi.
  List<String> lignes;

  Json get geste => {
    'cle': cle,
    'fait_le': faitLe.toIso8601String(),
    'nature': 'faire_l_appel',
    'appel': appel,
  };

  Json get json => {
    'cle': cle,
    'fait_le': faitLe.toIso8601String(),
    'auteur': auteur,
    'auteur_nom': auteurNom,
    'moment': moment,
    'titre': titre,
    'appel': appel,
    'etat': etat,
    'tente': tente,
    'dans_le_carnet': dansLeCarnet,
    'message': message,
    'lignes': lignes,
  };
}

/// Une école reliée à ce téléphone. Chacune a sa clé, son carnet et ses envois (D173).
class EcoleReliee {
  EcoleReliee({required this.id, required this.nom, required this.adresse, required this.cle});

  EcoleReliee.lue(Json j)
    : id = j['id'] as String,
      nom = j['nom'] as String,
      adresse = j['adresse'] as String,
      cle = j['cle'] as String?,
      jeton = j['jeton'] as String?,
      personne = j['personne'] as String?,
      identifiant = j['identifiant'] as String?,
      message = j['message'] as String?,
      envois = _liste(j['envois'], Envoi.lu);

  final String id;
  String nom;
  String adresse;

  /// La clé de ce téléphone ; rien quand l'école l'a retirée.
  String? cle;
  String? jeton;

  /// Le compte entré, même quand sa session est à rouvrir.
  String? personne;
  String? identifiant;

  /// Pourquoi il faut se relier ou entrer de nouveau, tel que l'école l'a dit.
  String? message;
  List<Envoi> envois = [];
  Carnet? carnet;

  Json get json => {
    'id': id,
    'nom': nom,
    'adresse': adresse,
    'cle': cle,
    'jeton': jeton,
    'personne': personne,
    'identifiant': identifiant,
    'message': message,
    'envois': [for (final e in envois) e.json],
  };
}
