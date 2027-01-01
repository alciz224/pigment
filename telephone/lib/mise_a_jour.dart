/// Mettre l'application à jour depuis l'école (D-120) : le serveur dit qu'une version plus récente
/// est là, le téléphone la prend par le même chemin que le reste (le Wi-Fi de l'école, même sans
/// Internet), et Android demande à la personne de confirmer.
library;

import 'package:flutter/services.dart';

import 'modele.dart';

/// Ce que l'école propose ; sa phrase se montre telle quelle.
class MiseAJour {
  MiseAJour.lue(Json j)
    : numero = j['numero'] as int,
      taille = j['taille'] as int,
      phrase = j['phrase'] as String;
  final int numero;
  final int taille;
  final String phrase;

  /// Le même fichier qu'à la demande précédente : un téléchargement coupé peut reprendre.
  String get sceau => '"$numero-$taille"';
}

/// Ce que seul Android sait de cette application, et peut lui faire.
abstract interface class Installateur {
  /// Son numéro et son nom (« 2027.1.1 ») ; rien hors d'un téléphone.
  Future<({int numero, String nom})?> version();

  /// Où ranger le fichier, le temps de l'installer : Android peut le vider.
  Future<String> dossier();

  /// L'écran allumé le temps du téléchargement : éteint, Android laisse le Wi-Fi et tout s'arrête.
  Future<void> garderAllume(bool oui);

  /// Montre la question d'Android.
  Future<void> installer(String chemin);
}

class InstallateurAndroid implements Installateur {
  static const _canal = MethodChannel('gn.pigment/application');

  @override
  Future<({int numero, String nom})?> version() async {
    final v = (await _canal.invokeMapMethod<String, Object?>('version'))!;
    return (numero: v['numero']! as int, nom: v['nom']! as String);
  }

  @override
  Future<String> dossier() async => (await _canal.invokeMethod<String>('dossier'))!;
  @override
  Future<void> garderAllume(bool oui) => _canal.invokeMethod('garder_allume', oui);
  @override
  Future<void> installer(String chemin) => _canal.invokeMethod('installer', chemin);
}
