/// Mettre l'application à jour depuis l'école (D-120), sur de vraies prises réseau.
library;

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:telephone/telephone.dart';

import 'faux_serveur.dart';

final _apk = [for (var i = 0; i < 300000; i++) i % 251];

/// Relié à une école qui donne la version 9, avec la version 7 sur le téléphone.
Future<(Telephone, FauxServeur, CoffreDEssai, InstallateurDEssai)> _pret() async {
  final s = await FauxServeur.ouvrir()
    ..application = (numero: 9, octets: _apk);
  addTearDown(s.fermer);
  final c = CoffreDEssai();
  final i = InstallateurDEssai(7);
  final t = await Telephone.ouvrir(c, installateur: i, maintenant: () => DateTime.utc(2026, 11, 2, 8, 5));
  await t.relier(s.adresse, 'ABCD2345');
  await t.entrer('fanta', 'secret');
  await t.synchroniser();
  return (t, s, c, i);
}

void main() {
  test("l'école la propose ; le fichier arrive entier et va à Android", () async {
    final (t, s, _, i) = await _pret();
    expect((s.version, t.neuve!.numero), ('7', 9));
    final vus = <double?>{};
    t.addListener(() => vus.add(t.avancement));
    await t.mettreAJour();
    expect(i.installes.single, _apk);
    expect(vus, containsAll([0, 1, null]));
    expect((t.aConfirmer, t.refusInstaller, t.telecharge), (true, null, false));
    expect(i.allume, [true, false]);
  });

  test('coupé, il reprend où il en était ; le même fichier à la fin', () async {
    final (t, s, _, i) = await _pret();
    s.coupeApres = 120000;
    await t.mettreAJour();
    expect(t.refusInstaller, contains('reprendra'));
    expect(i.allume.last, false, reason: "l'écran peut s'éteindre de nouveau");
    expect(i.installes, isEmpty);
    await t.mettreAJour();
    expect(s.donneDepuis, [0, inInclusiveRange(1, 120000)]);
    expect(i.installes.single, _apk);
    expect(t.refusInstaller, isNull);
  });

  test("l'école a changé de fichier pendant la coupure : on repart du début", () async {
    final (t, s, _, i) = await _pret();
    s.coupeApres = 120000;
    await t.mettreAJour();
    final neuf = [for (final o in _apk.take(200000)) 255 - o];
    s.application = (numero: 10, octets: neuf);
    await t.mettreAJour();
    expect(i.installes.single, neuf);
  });

  test("remise à plus tard, elle s'installe loin de l'école, sans rien reprendre", () async {
    final (t, s, _, i) = await _pret();
    await t.mettreAJour();
    await s.fermer();
    await t.mettreAJour();
    expect(s.donneDepuis, [0]);
    expect(i.installes, [_apk, _apk]);
    expect(t.refusInstaller, isNull);
  });

  test("Android n'a pas pu l'ouvrir : on le dit, et l'appel se fait quand même", () async {
    final (t, _, _, i) = await _pret();
    i.enPanne = true;
    await t.mettreAJour();
    expect(t.refusInstaller, contains('place'));
    expect((t.aConfirmer, t.reseau), (false, Reseau.aJour));
    // Le fichier ne se garde pas : le suivant sera repris en entier.
    expect(i.fichiers, isEmpty);
  });

  test("installée, l'école ne la propose plus, et son fichier s'efface", () async {
    final (t, s, c, i) = await _pret();
    await t.mettreAJour();
    File('${i.ou.path}/pigment-12.apk').writeAsStringSync("d'une autre école, plus récente");
    expect(i.fichiers, ['pigment-12.apk', 'pigment-9.apk']);
    final t2 = await Telephone.ouvrir(c, installateur: InstallateurDEssai(9, i.ou));
    expect(i.fichiers, ['pigment-12.apk']);
    await t2.synchroniser();
    expect((s.version, t2.neuve, t2.ecole!.personne), ('9', null, 'u-fanta'));
  });

  test("dans une autre école, la proposition de la première s'oublie", () async {
    final (t, _, _, _) = await _pret();
    final b = await FauxServeur.ouvrir(id: 'ecole-2');
    addTearDown(b.fermer);
    await t.relier(b.adresse, 'ABCD2345');
    expect(t.neuve, isNull);
  });
}
