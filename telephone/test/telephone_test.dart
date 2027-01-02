/// Sans écran : ce que le téléphone garde, envoie et efface.
library;

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:telephone/modele.dart';
import 'package:telephone/serveur.dart';
import 'package:telephone/telephone.dart';

import 'faux_serveur.dart';

DateTime _heure = DateTime.utc(2026, 11, 2, 8, 5);

Future<Telephone> _ouvrir(CoffreDEssai c) => Telephone.ouvrir(c, maintenant: () => _heure);

/// Relié, entré, carnet reçu.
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

Moment _matin(Telephone t) => t.ecole!.carnet!.jours.first.groupes.first.feuilles.first.moments.first;

Json _absent(String qui) => {'inscription': qui, 'type': 'absence'};

Future<void> _appeler(Telephone t, [List<Json> manquants = const []]) async {
  await t.enregistrer(_matin(t), 'CM2 A, matin', manquants);
  await t.synchroniser();
}

Matcher _refuse(String code) => throwsA(isA<Refus>().having((r) => r.code, 'code', code));

void main() {
  setUp(() => _heure = DateTime.utc(2026, 11, 2, 8, 5));

  test("l'image de l'école et les adresses", () {
    for (final image in [
      'http://192.168.1.10:8080/telephone#ABCD2345',
      'pigment:192.168.1.10:8080/ABCD2345',
    ]) {
      expect(lireImage(image), (adresse: 'http://192.168.1.10:8080', code: 'ABCD2345'), reason: image);
    }
    for (final faux in [
      'http://192.168.1.10:8080/telephone',
      'http://192.168.1.10:8080/telephone#',
      'http://192.168.1.10:8080/autre#ABCD2345',
      'http://192.168.1.10:8080/telephone#A/B',
      'https://exemple.gn',
      'pigment:',
      'pigment:192.168.1.10',
      'pigment:/A',
      'pigment:a b/C',
    ]) {
      expect(lireImage(faux), isNull, reason: faux);
    }
    expect(adresseNormale(' 192.168.1.10:8080/ '), 'http://192.168.1.10:8080');
    expect(adresseNormale('https://ecole.gn'), 'https://ecole.gn');
    for (final faux in ['', '  ', 'a b', 'http://', 'ecole.gn/page']) {
      expect(adresseNormale(faux), isNull, reason: faux);
    }
  });

  test('relier, entrer, recevoir ses classes, et tout retrouver en rouvrant', () async {
    final (t, s, c) = await _pret();
    expect(s.chemins.take(2), ['GET /appareil/ecole', 'POST /appareil/relier']);
    expect(t.ecole!.nom, 'Groupe scolaire Kaloum');
    expect(t.ecole!.carnet!.classes, hasLength(2));
    expect(t.reseau, Reseau.aJour);
    final t2 = await _ouvrir(c);
    expect(t2.ecole!.jeton, t.ecole!.jeton);
    expect(t2.ecole!.carnet!.jour(_heure)!.titre, 'lundi 2 novembre 2026');
    // Rien de lisible dans les fichiers.
    for (final f in Directory('${c.ou.path}/pigment').listSync().whereType<File>()) {
      final brut = String.fromCharCodes(f.readAsBytesSync());
      expect(brut.contains('BAH') || brut.contains('cle-ecole-1'), isFalse, reason: f.path);
    }
  });

  test("sans réseau, l'appel attend ; au retour il part avant la lecture du carnet", () async {
    final (t, s, c) = await _pret();
    final port = s.port;
    await s.fermer();
    await _appeler(t, [_absent('bah')]);
    expect(t.reseau, Reseau.horsDePortee);
    expect(t.enAttente, 1);
    expect(t.fait(_matin(t)), isTrue);
    // L'application est fermée, puis rouverte : l'appel est toujours là.
    final t2 = await _ouvrir(c);
    expect(t2.enAttente, 1);
    final s2 = await FauxServeur.ouvrir(port: port);
    addTearDown(s2.fermer);
    await t2.synchroniser();
    expect(s2.chemins, ['GET /appareil/ecole', 'POST /appareil/gestes', 'GET /appareil/carnet']);
    final g = s2.gestes.single;
    expect(g['nature'], 'faire_l_appel');
    expect(g['fait_le'], '2026-11-02T08:05:00.000Z');
    expect(g['appel'], {
      'classe': 'cm2a',
      'demi_journee': 'matin',
      'attribution': null,
      'moment': null,
      'manquants': [_absent('bah')],
    });
    expect(t2.enAttente, 0);
    // Le carnet relu fait foi : l'envoi ne cache plus ce que l'école a gardé.
    expect(t2.envoiDe(_matin(t2)), isNull);
    expect(t2.envois.single.etat, Envoi.envoye);
  });

  test("corriger un appel jamais parti le remplace ; déjà parti, un second suit", () async {
    final (t, s, _) = await _pret();
    final port = s.port;
    await s.fermer();
    await _appeler(t, [_absent('bah')]);
    await _appeler(t, [_absent('diallo')]);
    expect(t.envois, hasLength(1), reason: "jamais parti : l'école était hors de portée");
    expect(((t.envois.single as EnvoiAppel).appel['manquants'] as List).single, _absent('diallo'));
    // Cette fois l'école reçoit, mais la réponse se perd.
    final s2 = await FauxServeur.ouvrir(port: port)
      ..coupes.add('POST /appareil/gestes');
    addTearDown(s2.fermer);
    await t.synchroniser();
    expect(t.enAttente, 1);
    _heure = _heure.add(const Duration(minutes: 2));
    s2.coupes.clear();
    await _appeler(t, [_absent('bah'), _absent('diallo')]);
    expect(t.enAttente, 0);
    // Le même geste est revenu avec la même clé, suivi du nouveau.
    final cles = [for (final g in s2.gestes) g['cle']];
    expect(cles, hasLength(3));
    expect(cles[0], cles[1]);
    expect(cles[2], isNot(cles[0]));
    expect(s2.vus, hasLength(2), reason: 'deux appels seulement pour le moteur');
  });

  test('un refus garde sa raison ; refaire le remplace ; une panne repart', () async {
    final (t, s, _) = await _pret();
    s.accuse = (g) => {
      'cle': g['cle'],
      'statut': 'refuse',
      'code': 'APPEL_PLUS_RECENT',
      'message': 'Un appel plus récent existe déjà.',
      'resultat': null,
    };
    await _appeler(t);
    expect(t.aVoir, 1);
    expect(t.envois.single.message, 'Un appel plus récent existe déjà.');
    expect(t.fait(_matin(t)), isFalse);
    // Relu après le carnet, le refus se voit toujours.
    await t.synchroniser();
    expect(t.envoiDe(_matin(t))!.etat, Envoi.refuse);
    s.accuse = (g) => {'cle': g['cle'], 'statut': 'a_reessayer', 'message': 'Panne.', 'resultat': null};
    await _appeler(t);
    expect(t.envois, hasLength(1), reason: 'refait, le refus part');
    expect(t.enAttente, 1);
    expect(t.reseau, Reseau.refus);
    s
      ..accuse = null
      ..vus.clear();
    await t.synchroniser();
    expect(t.enAttente, 0);
    expect(t.reseau, Reseau.aJour);
  });

  test("un appel que l'école ne sait pas lire ne retient pas les autres", () async {
    final (t, s, _) = await _pret();
    final port = s.port;
    await s.fermer();
    final m = Moment(moment('2026-11-02|illisible|matin||', 'Matin', '00:00:00.0'));
    await t.enregistrer(m, 'Une classe', []);
    for (var i = 0; i < 90; i++) {
      await t.enregistrer(Moment(moment('j$i|cm2a|matin||', 'Matin', '00:00:00.0')), 'Jour $i', []);
    }
    await t.synchroniser();
    expect(t.enAttente, 91);
    final s2 = await FauxServeur.ouvrir(port: port);
    addTearDown(s2.fermer);
    await t.synchroniser();
    expect((t.enAttente, t.aVoir), (0, 1));
    expect(s2.vus, hasLength(90));
    expect(t.envois.last.message, 'Le corps de la demande ne convient pas.');
  });

  test("les élèves que l'école n'a pas pris sont nommés", () async {
    final (t, s, _) = await _pret();
    s.accuse = (g) => {
      'cle': g['cle'],
      'statut': 'applique',
      'message': null,
      'resultat': {
        'refus': [
          {'inscription': 'diallo', 'code': 'ELEVE_EXCLU', 'message': 'Cet élève est exclu ce jour-là.'},
        ],
      },
    };
    await _appeler(t, [_absent('diallo')]);
    expect(t.envois.single.lignes, ['DIALLO Kadiatou : Cet élève est exclu ce jour-là.']);
  });

  test("session finie : rien n'est perdu, l'appel part après être entré de nouveau", () async {
    final (t, s, _) = await _pret();
    const fini = (401, 'SESSION_EXPIREE', 'La session a expiré.');
    s.refus['GET /appareil/carnet'] = fini;
    s.refus['POST /appareil/gestes'] = fini;
    await _appeler(t, [_absent('bah')]);
    expect(t.ecole!.jeton, isNull);
    expect(t.ecole!.personne, 'u-fanta');
    expect(t.ecole!.carnet, isNotNull, reason: "on continue l'appel sans session");
    expect(t.enAttente, 1);
    s.refus.clear();
    await t.entrer('fanta', 'secret');
    await t.synchroniser();
    expect(t.enAttente, 0);
  });

  test("téléphone retiré par l'école : les noms s'effacent, les appels restent", () async {
    final (t, s, c) = await _pret();
    const retire = (403, 'APPAREIL_NON_AUTORISE', "Cet appareil n'est plus autorisé.");
    s.refus['POST /appareil/gestes'] = retire;
    await _appeler(t, [_absent('bah')]);
    final e = t.ecole!;
    expect((e.cle, e.jeton, e.personne, e.carnet), (null, null, null, null));
    expect(e.message, "Cet appareil n'est plus autorisé.");
    expect(e.envois, hasLength(1));
    final t2 = await _ouvrir(c);
    expect(t2.ecole!.carnet, isNull);
    expect(File('${c.ou.path}/pigment/carnet-ecole-1').existsSync(), isFalse);
    // Relié de nouveau, la même personne envoie ce qui attendait.
    s.refus.clear();
    await t2.relier(s.adresse, 'EFGH6789');
    expect(t2.ecoles, hasLength(1));
    await t2.entrer('fanta', 'secret');
    await t2.synchroniser();
    expect(t2.enAttente, 0);
    expect(s.vus, hasLength(1));
  });

  test("le compte désactivé perd ses classes, avec la phrase de l'école", () async {
    final (t, s, _) = await _pret();
    s.refus['GET /appareil/carnet'] = (403, 'COMPTE_DESACTIVE', 'Ce compte est désactivé.');
    await t.synchroniser();
    expect((t.ecole!.personne, t.ecole!.carnet), (null, null));
    expect(t.ecole!.cle, isNotNull, reason: 'le téléphone reste relié pour les autres');
    expect(t.ecole!.message, 'Ce compte est désactivé.');
  });

  test("une autre école répond à l'adresse : rien ne part, pas même le jeton", () async {
    final (t, s, _) = await _pret();
    final port = s.port;
    await s.fermer();
    await _appeler(t, [_absent('bah')]);
    final autre = await FauxServeur.ouvrir(id: 'ecole-2', port: port)
      ..nom = 'Lycée Donka';
    addTearDown(autre.fermer);
    await t.synchroniser();
    expect(t.reseau, Reseau.autreEcole);
    expect(t.refus, contains('Lycée Donka'));
    expect(t.enAttente, 1);
    expect(autre.chemins, ['GET /appareil/ecole']);
    expect(autre.recus.single.jeton, isNull);
    await expectLater(t.entrer('fanta', 'secret'), _refuse('AUTRE_ECOLE'));
    await expectLater(t.changerAdresse(autre.adresse), _refuse('AUTRE_ECOLE'));
    expect(autre.chemins.toSet(), {'GET /appareil/ecole'});
  });

  test("un appel ne part que sous le compte de son auteur", () async {
    final (t, s, _) = await _pret();
    final port = s.port;
    await s.fermer();
    await _appeler(t, [_absent('bah')]);
    await t.sortir();
    expect(t.ecole!.carnet, isNull);
    final s2 = await FauxServeur.ouvrir(port: port);
    addTearDown(s2.fermer);
    await t.entrer('moussa', 'secret');
    await t.synchroniser();
    expect(s2.gestes, isEmpty);
    expect(t.envois, isEmpty, reason: "Moussa ne voit pas les envois d'une autre");
    expect(t.envoiDe(_matin(t)), isNull);
    await t.sortir();
    await t.entrer('fanta', 'secret');
    await t.synchroniser();
    expect(s2.gestes, hasLength(1));
  });

  test("sortir pendant un échange : le carnet ne revient pas", () async {
    final (t, s, c) = await _pret();
    s.lenteur = const Duration(milliseconds: 80);
    final passage = t.synchroniser();
    await Future<void>.delayed(const Duration(milliseconds: 120)); // la lecture du carnet est en route
    await t.sortir();
    await passage;
    expect(t.ecole!.carnet, isNull);
    expect((await _ouvrir(c)).ecole!.carnet, isNull);
  });

  test("l'application fermée pendant un échange : l'échange se termine sans bruit", () async {
    final (t, s, c) = await _pret();
    s.lenteur = const Duration(milliseconds: 50);
    await t.enregistrer(_matin(t), 'CM2 A, matin', [_absent('bah')]);
    final passage = t.synchroniser();
    t.dispose();
    await passage;
    expect((await _ouvrir(c)).enAttente, 0, reason: "l'appel est parti, et c'est noté");
  });

  test('deux écoles restent à part ; une seule est ouverte', () async {
    final (t, s, _) = await _pret();
    final autre = await FauxServeur.ouvrir(id: 'ecole-2')
      ..nom = 'Lycée Donka';
    addTearDown(autre.fermer);
    await t.ouvrirEcole(null);
    await t.relier(autre.adresse, 'WXYZ2345');
    expect(t.ecoles, hasLength(2));
    await t.entrer('fanta', 'secret');
    await t.synchroniser();
    await _appeler(t, [_absent('bah')]);
    expect(autre.gestes, hasLength(1));
    expect(s.gestes, isEmpty);
    await t.ouvrirEcole(t.ecoles.first);
    expect(t.envois, isEmpty);
    expect(t.ecole!.carnet, isNotNull);
  });

  test("l'adresse du serveur change : même école, tout reste", () async {
    final (t, s, _) = await _pret();
    await s.fermer();
    final ailleurs = await FauxServeur.ouvrir();
    addTearDown(ailleurs.fermer);
    await t.changerAdresse(ailleurs.adresse);
    await t.synchroniser();
    expect(t.reseau, Reseau.aJour);
  });

  test('une page web ordinaire à cette adresse est dite comme telle', () async {
    final web = await HttpServer.bind('127.0.0.1', 0);
    web.listen(
      (q) => q.response
        ..write('<html>Bienvenue</html>')
        ..close(),
    );
    addTearDown(() => web.close(force: true));
    final t = await _ouvrir(CoffreDEssai());
    await expectLater(t.relier('http://127.0.0.1:${web.port}', 'A'), _refuse('PAS_UNE_ECOLE'));
    expect(t.ecoles, isEmpty);
  });

  test('une écriture coupée laisse le fichier précédent', () async {
    final (_, _, c) = await _pret();
    File('${c.ou.path}/pigment/ecoles.neuf').writeAsBytesSync([1, 2, 3]);
    expect((await _ouvrir(c)).ecole!.personne, 'u-fanta');
  });

  test('première visite : le code devient un mot de passe, puis on entre', () async {
    final s = await FauxServeur.ouvrir();
    addTearDown(s.fermer);
    final t = await _ouvrir(CoffreDEssai());
    await t.relier(s.adresse, 'ABCD2345');
    await t.activer(' 622000555 ', ' abcd-efgh ', 'mon secret');
    final r = s.recus.firstWhere((r) => r.chemin == 'POST /bureau/compte/activer');
    expect(r.corps, {'identifiant': '622000555', 'code': 'abcd-efgh', 'mot_de_passe': 'mon secret'});
    expect(t.ecole!.personne, 'u-622000555');
  });

  test('les envois reçus depuis plus de deux semaines quittent la liste', () async {
    final (t, _, _) = await _pret();
    await _appeler(t);
    _heure = _heure.add(const Duration(days: 15));
    await t.synchroniser();
    expect(t.envois, isEmpty);
  });

  test("le moment proposé suit l'heure, et le facultatif vient après l'autre", () {
    final f = Carnet(carnetDEssai()).jours.first.groupes.first.feuilles.first;
    Moment a(int h, [Set<String> faits = const {}]) =>
        f.maintenant(DateTime.utc(2026, 11, 2, h), (m) => faits.contains(m.cle));
    expect(a(8).nom, 'Matin');
    expect(a(8, {matinA}).nom, 'Matin', reason: "l'après-midi n'a pas commencé");
    expect(a(12).nom, 'Après-midi');
    final b = Carnet(carnetDEssai()).jours.first.groupes.last.feuilles.single;
    expect(
      b.maintenant(DateTime.utc(2026, 11, 2, 15), (_) => false).nom,
      'Matin',
      reason: 'après-midi fermé',
    );
    final j = Carnet(
      carnetDEssai(
        momentsA: [
          moment('d|cm2a', 'Premier appel', '00:00:00.0', demi: 'journee', quel: 'debut'),
          moment('f|cm2a', 'Fin de journée', '12:00:00.0', demi: 'journee', quel: 'fin', facultatif: true),
        ],
      ),
    ).jours.first.groupes.first.feuilles.first;
    Moment k(int h, Set<String> faits) =>
        j.maintenant(DateTime.utc(2026, 11, 2, h), (m) => faits.contains(m.cle));
    expect(k(15, {}).nom, 'Premier appel');
    expect(k(15, {'d|cm2a'}).nom, 'Fin de journée');
    expect(k(9, {'d|cm2a'}).nom, 'Premier appel');
    expect(k(15, {'d|cm2a', 'f|cm2a'}).nom, 'Premier appel');
  });
}
