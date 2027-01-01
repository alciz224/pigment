/// Ce que le téléphone garde, chiffré : un téléphone perdu ne livre aucun nom d'élève (T13).
library;

import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';

/// Chiffrer avec une clé que seul ce téléphone connaît.
abstract interface class Coffre {
  Future<String> dossier();
  Future<Uint8List> chiffrer(Uint8List clair);
  Future<Uint8List> dechiffrer(Uint8List chiffre);
}

/// Le coffre d'Android (`MainActivity.kt`) : la clé ne quitte jamais le Keystore.
class CoffreAndroid implements Coffre {
  static const _canal = MethodChannel('gn.pigment/coffre');

  @override
  Future<String> dossier() async => (await _canal.invokeMethod<String>('dossier'))!;
  @override
  Future<Uint8List> chiffrer(Uint8List clair) async =>
      (await _canal.invokeMethod<Uint8List>('chiffrer', clair))!;
  @override
  Future<Uint8List> dechiffrer(Uint8List chiffre) async =>
      (await _canal.invokeMethod<Uint8List>('dechiffrer', chiffre))!;
}

class Classeur {
  Classeur._(this._coffre, this._dossier);

  final Coffre _coffre;
  final Directory _dossier;

  /// Les écritures se suivent : la dernière demandée est la dernière posée.
  Future<void> _suite = Future.value();

  static Future<Classeur> ouvrir(Coffre coffre) async {
    final d = Directory('${await coffre.dossier()}/pigment');
    await d.create(recursive: true);
    return Classeur._(coffre, d);
  }

  File _fichier(String nom) => File('${_dossier.path}/$nom');

  /// Rien si le fichier n'existe pas, ou ne se lira plus jamais (clé du téléphone perdue). Une
  /// panne du coffre, peut-être passagère, remonte : ne rien écraser.
  Future<dynamic> lire(String nom) async {
    final f = _fichier(nom);
    if (!await f.exists()) return null;
    try {
      final clair = await _coffre.dechiffrer(await f.readAsBytes());
      return jsonDecode(utf8.decode(gzip.decode(clair)));
    } on PlatformException catch (e) {
      if (e.code == 'PERDU') return null;
      rethrow;
    } on FormatException {
      return null;
    }
  }

  /// Posé d'un coup : une coupure laisse l'ancien fichier entier.
  Future<void> ecrire(String nom, Object contenu) {
    final octets = Uint8List.fromList(gzip.encode(utf8.encode(jsonEncode(contenu))));
    return _ensuite(() async {
      final neuf = _fichier('$nom.neuf');
      await neuf.writeAsBytes(await _coffre.chiffrer(octets), flush: true);
      await neuf.rename(_fichier(nom).path);
    });
  }

  Future<void> effacer(String nom) => _ensuite(() async {
    final f = _fichier(nom);
    if (await f.exists()) await f.delete();
  });

  Future<void> _ensuite(Future<void> Function() faire) {
    final r = _suite.then((_) => faire());
    _suite = r.then((_) {}, onError: (_) {});
    return r;
  }
}
