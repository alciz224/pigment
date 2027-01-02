/// L'état de l'application : les écoles reliées, la personne entrée, le carnet, les envois ; et
/// la synchronisation avec l'école. Aucune règle métier : le moteur les a déjà appliquées au
/// carnet, et les appliquera de nouveau à ce qu'il reçoit.
library;

import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:flutter/foundation.dart';

import 'classeur.dart';
import 'mise_a_jour.dart';
import 'modele.dart';
import 'notes.dart';
import 'serveur.dart';

/// Ce que le dernier passage à l'école a donné.
enum Reseau { jamais, enCours, aJour, horsDePortee, autreEcole, refus }

/// Un envoi reste dans la liste deux semaines, comme le carnet.
const _garde = Duration(days: 14);

class Telephone extends ChangeNotifier {
  Telephone._(this._classeur, this._installateur, this.maintenant) : serveur = Serveur(maintenant);

  final Classeur _classeur;
  final Installateur? _installateur;
  final Serveur serveur;

  /// L'heure de ce téléphone.
  final DateTime Function() maintenant;

  List<EcoleReliee> ecoles = [];
  EcoleReliee? ecole;

  Reseau reseau = Reseau.jamais;

  /// La phrase du serveur quand il a refusé, ou quand l'heure est à régler.
  String? refus;
  String? conseil;

  Future<void>? _passage;
  bool _encore = false;

  static Future<Telephone> ouvrir(
    Coffre coffre, {
    Installateur? installateur,
    DateTime Function()? maintenant,
  }) async {
    final t = Telephone._(await Classeur.ouvrir(coffre), installateur, maintenant ?? DateTime.now);
    await t._quelleVersion();
    final garde = await t._classeur.lire('ecoles');
    if (garde is Json) {
      t.ecoles = [for (final e in garde['ecoles'] as List) EcoleReliee.lue(e as Json)];
      t.ecole = t.ecoles.where((e) => e.id == garde['ouverte']).firstOrNull;
      for (final e in t.ecoles) {
        final c = await t._classeur.lire('carnet-${e.id}');
        if (c is Json) e.carnet = Carnet(c);
      }
    }
    return t;
  }

  bool _ferme = false;

  /// L'application peut se fermer pendant un échange : il se termine, sans plus rien montrer.
  @override
  void notifyListeners() {
    if (!_ferme) super.notifyListeners();
  }

  @override
  void dispose() {
    _ferme = true;
    super.dispose();
  }

  Future<void> _garder() => _classeur.ecrire('ecoles', {
    'ouverte': ecole?.id,
    'ecoles': [for (final e in ecoles) e.json],
  });

  Future<void> _effacerCarnet(EcoleReliee e) {
    e.carnet = null;
    return _classeur.effacer('carnet-${e.id}');
  }

  // --- Relier, entrer, sortir ------------------------------------------------------------------

  /// L'identité de l'école qui répond à cette adresse (D173), et si elle a une version plus récente
  /// de cette application.
  Future<({String id, String nom, MiseAJour? neuve})> _quiRepond(String adresse) async {
    final ici = version == null ? '' : '?application=${version!.numero}';
    final r = await serveur.lire(adresse, '/appareil/ecole$ici');
    if (r is! Json || r['ecole'] is! String || r['nom'] is! String) {
      throw Refus('PAS_UNE_ECOLE', "Cette adresse n'est pas celle d'un serveur d'école.");
    }
    final m = r['mise_a_jour'];
    return (id: r['ecole'] as String, nom: r['nom'] as String, neuve: m is Json ? MiseAJour.lue(m) : null);
  }

  /// Le code court devient la clé de ce téléphone. Une école déjà reliée garde ses envois.
  Future<void> relier(String adresse, String code) async {
    final ici = await _quiRepond(adresse);
    final r = await serveur.envoyer(adresse, '/appareil/relier', {'code': code.trim()}) as Json;
    var e = ecoles.where((e) => e.id == ici.id).firstOrNull;
    if (e == null) {
      e = EcoleReliee(id: ici.id, nom: ici.nom, adresse: adresse, cle: null);
      ecoles.add(e);
    }
    e
      ..nom = ici.nom
      ..adresse = adresse
      ..cle = r['cle'] as String
      ..jeton = null
      ..message = null;
    _montrer(e);
    await _garder();
  }

  /// L'adresse de l'école a changé : elle ne se garde que si c'est bien la même école.
  Future<void> changerAdresse(String adresse) async {
    final e = ecole!;
    final ici = await _quiRepond(adresse);
    if (ici.id != e.id) {
      throw Refus('AUTRE_ECOLE', 'À cette adresse répond « ${ici.nom} », pas « ${e.nom} ».');
    }
    e
      ..adresse = adresse
      ..nom = ici.nom;
    await _garder();
    notifyListeners();
    unawaited(synchroniser());
  }

  void _montrer(EcoleReliee? e) {
    ecole = e;
    if (!telecharge) neuve = null;
    reseau = Reseau.jamais;
    refus = null;
    conseil = null;
    notifyListeners();
  }

  /// Passer à une autre école reliée, ou en relier une de plus (`null`).
  Future<void> ouvrirEcole(EcoleReliee? e) async {
    _montrer(e);
    await _garder();
    if (e != null) unawaited(synchroniser());
  }

  Future<void> entrer(String identifiant, String motDePasse) async {
    final e = ecole!;
    await _memeEcole(e);
    final Json s;
    try {
      s = await serveur.envoyer(e.adresse, '/appareil/session', {
        'cle': e.cle,
        'identifiant': identifiant.trim(),
        'mot_de_passe': motDePasse,
      }) as Json;
    } on Refus catch (r) {
      await _perdue(e, r);
      rethrow;
    }
    if (e.personne != s['utilisateur']) await _effacerCarnet(e);
    e
      ..jeton = s['jeton'] as String
      ..personne = s['utilisateur'] as String
      ..identifiant = identifiant.trim()
      ..message = null;
    await _garder();
    notifyListeners();
    unawaited(synchroniser());
  }

  /// Première connexion : le code donné par l'école devient un mot de passe.
  Future<void> activer(String identifiant, String code, String motDePasse) async {
    final e = ecole!;
    await _memeEcole(e);
    await serveur.envoyer(e.adresse, '/bureau/compte/activer', {
      'identifiant': identifiant.trim(),
      'code': code.trim(),
      'mot_de_passe': motDePasse,
    });
    await entrer(identifiant, motDePasse);
  }

  Future<void> _memeEcole(EcoleReliee e) async {
    final ici = await _quiRepond(e.adresse);
    if (ici.id != e.id) {
      throw Refus('AUTRE_ECOLE', "Le serveur trouvé ici est celui de « ${ici.nom} ». Rien n'a été envoyé.");
    }
  }

  /// Le carnet s'efface ; ce qui n'est pas encore parti reste, pour le retour de la personne.
  Future<void> sortir() async {
    final e = ecole!;
    final jeton = e.jeton;
    e
      ..jeton = null
      ..personne = null
      ..message = null;
    await _effacerCarnet(e);
    await _garder();
    _montrer(e);
    if (jeton != null) {
      unawaited(serveur.effacer(e.adresse, '/appareil/session', jeton: jeton).then((_) {}, onError: (_) {}));
    }
  }

  /// Ce que l'école dit de la clé ou du compte. Vrai quand il n'y a plus rien à essayer.
  Future<bool> _perdue(EcoleReliee e, Refus r) async {
    switch (r.code) {
      case 'SESSION_EXPIREE':
        // Rien n'est perdu (D-026, point 2) : le carnet sert encore, l'envoi attend.
        e.jeton = null;
      case 'CLE_APPAREIL_INCONNUE' || 'APPAREIL_NON_AUTORISE':
        e
          ..cle = null
          ..jeton = null
          ..personne = null
          ..message = r.message;
        await _effacerCarnet(e);
      case 'COMPTE_DESACTIVE':
        e
          ..jeton = null
          ..personne = null
          ..message = r.message;
        await _effacerCarnet(e);
      default:
        return false;
    }
    await _garder();
    notifyListeners();
    return true;
  }

  // --- Les envois ------------------------------------------------------------------------------

  /// Les envois de la personne entrée, du plus récent au plus ancien.
  List<Envoi> get envois =>
      (ecole?.envois.where((x) => x.auteur == ecole!.personne).toList() ?? []).reversed.toList();

  int get enAttente => envois.where((x) => x.etat == Envoi.attente).length;
  int get aVoir => envois.where((x) => x.aVoir).length;

  /// Vu : il quitte la liste. Si la direction doit encore choisir une note, il y reste : seule la
  /// raison lue s'efface.
  Future<void> retirer(Envoi x) async {
    if (x.etat == Envoi.conflit) {
      x.lignes = const [];
    } else {
      ecole!.envois.remove(x);
    }
    await _garder();
    notifyListeners();
  }

  Future<void> _ajouter(EcoleReliee e, Envoi x) async {
    e.envois.add(x);
    await _garder();
    notifyListeners();
    unawaited(synchroniser());
  }

  // --- Les appels ------------------------------------------------------------------------------

  /// Le dernier appel de la personne pour ce moment, tant que le carnet ne le contient pas.
  EnvoiAppel? envoiDe(Moment m) =>
      envois.whereType<EnvoiAppel>().where((x) => x.moment == m.cle && !x.dansLeCarnet).firstOrNull;

  bool fait(Moment m) => switch (envoiDe(m)?.etat) {
    Envoi.refuse => false,
    null => m.fait != null,
    _ => true,
  };

  Future<void> enregistrer(Moment m, String titre, List<Json> manquants) {
    final e = ecole!;
    // Jamais parti : remplacé. Refusé : refait. Déjà parti : un second appel suit, l'école garde
    // le plus récent.
    e.envois.removeWhere(
      (x) => x is EnvoiAppel && x.auteur == e.personne && x.moment == m.cle && _seRemplace(x),
    );
    return _ajouter(
      e,
      EnvoiAppel(
        cle: uuid(),
        faitLe: maintenant().toUtc(),
        auteur: e.personne!,
        auteurNom: e.carnet?.personne ?? '',
        moment: m.cle,
        titre: titre,
        appel: {...m.envoi!, 'manquants': manquants},
      ),
    );
  }

  static bool _seRemplace(Envoi x) => x.etat == Envoi.refuse || (x.etat == Envoi.attente && !x.tente);

  // --- Les notes (D-121) -------------------------------------------------------------------------

  NotesDuCarnet? get notes => ecole?.carnet?.notes;

  /// Ce que la personne a envoyé pour cette évaluation, du plus ancien au plus récent.
  Iterable<EnvoiNotes> envoisNotes(String evaluation) =>
      envois.reversed.whereType<EnvoiNotes>().where((x) => x.evaluation.id == evaluation);

  /// L'évaluation telle que l'école la donne ; à défaut, telle que la personne vient de la créer.
  /// Rien quand l'école ne la donne plus (retirée, ou période close).
  Evaluation? evaluation(String id) =>
      notes?.evaluation(id) ??
      envoisNotes(id).where((x) => x.demande != null && !x.dansLeCarnet).firstOrNull?.evaluation;

  /// Celles d'un cours, avec celles que l'école n'a pas encore, la plus récente en haut.
  List<Evaluation> evaluationsDe(Cours c) {
    final connues = {for (final v in c.evaluations) v.id};
    final neuves = {
      for (final x in envois.whereType<EnvoiNotes>())
        if (x.demande?['attribution'] == c.attribution &&
            !x.dansLeCarnet &&
            !connues.contains(x.evaluation.id))
          x.evaluation.id: x.evaluation,
    };
    // Un tri qui garde l'ordre de l'école pour deux évaluations du même jour.
    final toutes = [...neuves.values, ...c.evaluations].indexed.toList()
      ..sort((a, b) {
        final n = b.$2.date.compareTo(a.$2.date);
        return n != 0 ? n : a.$1 - b.$1;
      });
    return [for (final (_, v) in toutes) v];
  }

  /// Ce que la personne sait de chaque note : ce que l'école a donné, puis ce qu'elle a elle-même
  /// saisi depuis.
  Map<String, Note> notesSues(Evaluation v) {
    final sues = {...v.notes};
    for (final x in envoisNotes(v.id)) {
      if (x.dansLeCarnet || x.etat == Envoi.refuse) continue;
      for (final MapEntry(key: i, value: n) in x.saisies.entries) {
        if (x.refusees.contains(i)) continue;
        sues[i] =
            x.conflits.where((c) => c.inscription == i).firstOrNull?.ecole ??
            Note(n.statut, n.valeur, x.etat == Envoi.attente ? n.version : x.versions[i]);
      }
    }
    return sues;
  }

  /// La note que la direction doit choisir pour cet élève, s'il y en a une.
  Conflit? conflitDe(String evaluation, String inscription) =>
      envoisNotes(evaluation)
          .where((x) => x.etat == Envoi.conflit)
          .expand((x) => x.conflits)
          .where((c) => c.inscription == inscription)
          .lastOrNull;

  /// L'école a cette évaluation, ou est en train de la recevoir.
  bool dejaPartie(String evaluation) =>
      notes?.evaluation(evaluation) != null ||
      envoisNotes(evaluation).any((x) => x.demande != null && (x.creee || !_seRemplace(x)));

  Future<void> enregistrerNotes(Evaluation v, Json? demande, Map<String, Note> saisies) {
    final e = ecole!;
    final remplaces = envoisNotes(v.id).where(_seRemplace).toList();
    e.brouillons.removeWhere((b) => _sien(b, v.id));
    final creation = dejaPartie(v.id)
        ? null
        : demande ?? remplaces.where((x) => x.aCreer).firstOrNull?.demande;
    e.envois.removeWhere(remplaces.contains);
    // Les notes que l'école n'avait pas prises ont été revues sur la feuille.
    for (final x in envoisNotes(v.id)) {
      x.lignes = const [];
    }
    return _ajouter(
      e,
      EnvoiNotes(
        cle: uuid(),
        faitLe: maintenant().toUtc(),
        auteur: e.personne!,
        auteurNom: e.carnet?.personne ?? '',
        evaluation: v,
        demande: creation,
        cleCreation: creation == null ? null : uuid(),
        // Un envoi refusé a déjà été repris sur la feuille ; un envoi pas encore parti se complète.
        saisies: {
          for (final x in remplaces)
            if (x.etat == Envoi.attente) ...x.saisies,
          ...saisies,
        },
      ),
    );
  }

  bool _sien(Brouillon b, String evaluation) => b.auteur == ecole?.personne && b.fiche.id == evaluation;

  /// Les notes commencées et pas enregistrées de la personne entrée.
  List<Brouillon> get brouillons =>
      ecole?.brouillons.where((b) => b.auteur == ecole!.personne).toList() ?? const [];
  Brouillon? brouillon(String evaluation) => brouillons.where((b) => b.fiche.id == evaluation).firstOrNull;

  /// Garde ce qui est tapé, ou l'oublie (`null`).
  Future<void> garderBrouillon(Evaluation v, Json? demande, Map<String, Touche>? touches) async {
    final e = ecole;
    if (e == null || e.personne == null) return;
    e.brouillons.removeWhere((b) => _sien(b, v.id));
    if (touches != null && touches.isNotEmpty) {
      e.brouillons.add(Brouillon(auteur: e.personne!, fiche: v, demande: demande, touches: {...touches}));
    }
    await _garder();
    notifyListeners();
  }

  // --- Mettre l'application à jour (D-120) ------------------------------------------------------

  /// La version de cette application ; rien hors d'un téléphone.
  ({int numero, String nom})? version;

  /// La version plus récente que l'école propose. Rien ne l'impose : l'appel se fait sans elle (T12).
  MiseAJour? neuve;

  /// Le téléchargement en cours : ce qui est arrivé, de 0 à 1.
  double? avancement;
  bool get telecharge => avancement != null;

  /// Le fichier est remis à Android, qui demande de confirmer.
  bool aConfirmer = false;
  String? refusInstaller;

  static final _unFichier = RegExp(r'pigment-(\d+)\.apk$');

  Future<void> _quelleVersion() async {
    try {
      version = await _installateur?.version();
      if (version == null) return;
      // Installée, ou dépassée : le fichier ne sert plus.
      await for (final f in Directory(await _installateur!.dossier()).list()) {
        final n = _unFichier.firstMatch(f.path)?[1];
        if (n != null && int.parse(n) <= version!.numero) await f.delete();
      }
    } on Exception {
      // Sans cela, l'application marche : elle ne se mettra pas à jour seule.
    }
  }

  Future<void> mettreAJour() async {
    final (e, m, i) = (ecole, neuve, _installateur);
    if (e == null || m == null || i == null || telecharge) return;
    avancement = 0;
    aConfirmer = false;
    refusInstaller = null;
    notifyListeners();
    File? f;
    try {
      final fichier = f = File('${await i.dossier()}/pigment-${m.numero}.apk');
      // Prise à l'école, elle s'installe aussi plus tard, loin de son réseau.
      if (!await fichier.exists() || await fichier.length() != m.taille) {
        await i.garderAllume(true);
        await serveur.telecharger(
          e.adresse,
          '/telephone/pigment.apk',
          fichier,
          sceau: m.sceau,
          avance: (recus, total) {
            final a = (recus / total * 100).floor() / 100;
            if (a == avancement) return;
            avancement = a;
            notifyListeners();
          },
        );
      }
      await i.installer(fichier.path);
      aConfirmer = true;
    } on HorsDePortee {
      refusInstaller = "Le téléchargement s'est arrêté. Il reprendra où il en était.";
    } on Refus catch (r) {
      refusInstaller = r.message;
    } on Exception {
      // Plein, ou un fichier qu'Android ne lit pas : on ne garde pas ce qui ne servira pas.
      await f?.delete().then((_) {}, onError: (_) {});
      refusInstaller =
          "Ce téléphone n'a pas pu prendre la nouvelle version. Vérifier qu'il lui reste de la place.";
    } finally {
      await i.garderAllume(false).then((_) {}, onError: (_) {});
      avancement = null;
      notifyListeners();
    }
  }

  // --- La synchronisation ----------------------------------------------------------------------

  /// Un seul passage à la fois ; demandé pendant un autre, il recommence après.
  Future<void> synchroniser() {
    final enCours = _passage;
    if (enCours != null) {
      _encore = true;
      return enCours;
    }
    return _passage = () async {
      try {
        do {
          _encore = false;
          await _passer();
        } while (_encore);
      } finally {
        _passage = null;
      }
    }();
  }

  Future<void> _passer() async {
    final e = ecole;
    final jeton = e?.jeton;
    if (e == null || jeton == null) return;
    // La personne est sortie, ou a changé d'école, pendant une attente : ce passage s'arrête.
    bool encoreLa() => e.jeton == jeton;
    void dire(Reseau r, [String? phrase]) {
      if (ecole != e) return;
      reseau = r;
      refus = phrase;
      notifyListeners();
    }

    dire(Reseau.enCours);
    try {
      // D173 : l'identité de l'école d'abord. À une autre, rien ne part, pas même le jeton.
      final ici = await _quiRepond(e.adresse);
      if (ici.id != e.id) {
        return dire(
          Reseau.autreEcole,
          "Le serveur trouvé ici est celui de « ${ici.nom} ». Rien n'a été envoyé.",
        );
      }
      if (ecole == e && !telecharge) neuve = ici.neuve;
      // Les envois avant le carnet (T17) : il revient avec ce que l'école a gardé.
      var complet = true;
      while (encoreLa()) {
        final lot = _lot(e);
        if (lot.isEmpty) break;
        for (final x in lot) {
          x.tente = true;
        }
        await _garder();
        complet = await _envoyer(e, jeton, lot) == lot.length;
        await _garder();
        notifyListeners();
        // La suite peut dépendre de ce qui n'est pas passé : elle attend.
        if (!complet) break;
      }
      // Ce que la direction a choisi depuis : la même clé rend la réponse du jour (D-026).
      final disputes = e.envois.where((x) => x.auteur == e.personne && x.etat == Envoi.conflit).toList();
      if (disputes.isNotEmpty && encoreLa()) await _envoyer(e, jeton, disputes);
      if (!encoreLa()) return;
      final ranges = e.envois
          .where((x) => x.auteur == e.personne && (x.etat == Envoi.envoye || x.etat == Envoi.conflit))
          .toList();
      final lu = await serveur.lire(e.adresse, '/appareil/carnet', jeton: jeton) as Json;
      if (!encoreLa()) return;
      e.carnet = Carnet(lu);
      e.nom = e.carnet!.ecole;
      if (ecole == e) conseil = lu['conseil'] as String?;
      final limite = maintenant().toUtc().subtract(_garde);
      for (final x in ranges) {
        x.relu();
      }
      e.envois.removeWhere(
        (x) => x.etat == Envoi.envoye && !x.aVoir && x.dansLeCarnet && x.faitLe.isBefore(limite),
      );
      await _classeur.ecrire('carnet-${e.id}', lu);
      await _garder();
      // Ce que l'école n'a pas pu ranger (panne) repartira au prochain passage.
      dire(complet ? Reseau.aJour : Reseau.refus, complet ? null : _aReessayer);
    } on HorsDePortee {
      dire(Reseau.horsDePortee);
    } on Refus catch (r) {
      if (encoreLa()) await _perdue(e, r);
      dire(Reseau.refus, r.message);
    }
  }

  /// Une longue absence part en plusieurs fois, chacune rangée avant la suivante.
  static const _parEnvoi = 40;

  static const _aReessayer =
      "L'école n'a pas encore pu ranger tous vos envois. Ils repartiront au prochain passage.";

  /// Les prochains à partir, dans l'ordre. Deux saisies d'une même évaluation ne partent jamais
  /// ensemble : la seconde porte ce que l'école répond à la première.
  List<Envoi> _lot(EcoleReliee e) {
    final lot = <Envoi>[];
    final evaluations = <String>{};
    var gestes = 0;
    for (final x in e.envois) {
      if (x.auteur != e.personne || x.etat != Envoi.attente) continue;
      gestes += x.gestes.length;
      if (lot.isNotEmpty && gestes > _parEnvoi) break;
      if (x is EnvoiNotes && !evaluations.add(x.evaluation.id)) break;
      lot.add(x);
    }
    return lot;
  }

  /// Rend le nombre d'envois réglés. Un envoi que l'école ne sait pas lire est refusé, seul : il ne
  /// retient pas les autres.
  Future<int> _envoyer(EcoleReliee e, String jeton, List<Envoi> lot) async {
    try {
      final r = await serveur.envoyer(e.adresse, '/appareil/gestes', [
        for (final x in lot) ...x.gestes,
      ], jeton: jeton);
      return _ranger(e, lot, (r as Json)['accuses']);
    } on Refus catch (r) {
      if (r.code != 'CORPS_INVALIDE') rethrow;
      if (lot.length == 1) {
        lot.single
          ..etat = Envoi.refuse
          ..message = r.message;
        return 1;
      }
      var regles = 0;
      for (final x in lot) {
        regles += await _envoyer(e, jeton, [x]);
      }
      return regles;
    }
  }

  /// Chaque accusé à son envoi. Rend le nombre d'envois réglés.
  int _ranger(EcoleReliee e, List<Envoi> lot, dynamic accuses) {
    final par = {for (final a in liste(accuses, (a) => a)) a['cle'] as String: a};
    var regles = 0;
    for (final x in lot) {
      if (!x.ranger(par, e.carnet)) continue;
      regles++;
      if (x is EnvoiNotes) _suite(e, x);
    }
    return regles;
  }

  /// Ce qui a été tapé ensuite pour la même évaluation, et attend encore.
  void _suite(EcoleReliee e, EnvoiNotes x) {
    final apres = e.envois
        .skip(e.envois.indexOf(x) + 1)
        .whereType<EnvoiNotes>()
        .where((y) => y.auteur == x.auteur && y.evaluation.id == x.evaluation.id && y.etat == Envoi.attente)
        .toList();
    for (final y in apres) {
      if (x.etat == Envoi.refuse) {
        x.avaler(y);
        e.envois.remove(y);
      } else {
        y.suivre(x);
      }
    }
  }
}

final _hasard = Random.secure();

/// Une clé au hasard (UUID version 4) : l'école reconnaît ce qu'elle a déjà reçu.
String uuid() {
  final o = [for (var i = 0; i < 16; i++) _hasard.nextInt(256)];
  o[6] = (o[6] & 0x0f) | 0x40;
  o[8] = (o[8] & 0x3f) | 0x80;
  final h = [for (final x in o) x.toRadixString(16).padLeft(2, '0')].join();
  return '${h.substring(0, 8)}-${h.substring(8, 12)}-${h.substring(12, 16)}-'
      '${h.substring(16, 20)}-${h.substring(20)}';
}
