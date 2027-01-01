/// Parler au serveur de l'école, sur son réseau. Chaque attente a une fin.
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'modele.dart';

/// Ce que l'école a refusé : sa phrase se montre telle quelle.
class Refus implements Exception {
  Refus(this.code, this.message);
  final String code;
  final String message;
}

/// Le serveur de l'école ne répond pas d'ici.
class HorsDePortee implements Exception {
  static const message =
      "Le serveur de l'école ne répond pas. Vérifier que ce téléphone est sur le Wi-Fi de l'école.";
}

/// « 192.168.1.10:8080/ » → « http://192.168.1.10:8080 ». Rien si ce n'est pas une adresse.
String? adresseNormale(String saisie) {
  var a = saisie.trim();
  while (a.endsWith('/')) {
    a = a.substring(0, a.length - 1);
  }
  if (a.isEmpty || a.endsWith(':') || a.contains(RegExp(r'\s'))) return null;
  if (!a.startsWith('http://') && !a.startsWith('https://')) a = 'http://$a';
  final u = Uri.tryParse(a);
  if (u == null || u.host.isEmpty || u.path.isNotEmpty || u.hasQuery) return null;
  return a;
}

/// Ce que contient l'image montrée par le bureau (D-097) : « pigment:192.168.1.10:8080/ABCD2345 ».
({String adresse, String code})? lireImage(String contenu) {
  const debut = 'pigment:';
  if (!contenu.startsWith(debut)) return null;
  final reste = contenu.substring(debut.length);
  final barre = reste.lastIndexOf('/');
  if (barre <= 0 || barre == reste.length - 1) return null;
  final adresse = adresseNormale(reste.substring(0, barre));
  return adresse == null ? null : (adresse: adresse, code: reste.substring(barre + 1));
}

class Serveur {
  Serveur(this._maintenant);

  final DateTime Function() _maintenant;
  final HttpClient _client = HttpClient()
    ..connectionTimeout = const Duration(seconds: 5)
    ..findProxy = (_) => 'DIRECT';

  Future<dynamic> lire(String adresse, String chemin, {String? jeton}) =>
      _demander('GET', adresse, chemin, jeton: jeton);

  Future<dynamic> envoyer(String adresse, String chemin, Object corps, {String? jeton}) =>
      _demander('POST', adresse, chemin, corps: corps, jeton: jeton);

  Future<dynamic> effacer(String adresse, String chemin, {String? jeton}) =>
      _demander('DELETE', adresse, chemin, jeton: jeton);

  Future<dynamic> _demander(
    String methode,
    String adresse,
    String chemin, {
    Object? corps,
    String? jeton,
  }) async {
    final int statut;
    final String texte;
    HttpClientRequest? demande;
    try {
      (statut, texte) = await () async {
        final d = demande = await _client.openUrl(methode, Uri.parse('$adresse$chemin'));
        d.followRedirects = false;
        // L'heure de ce téléphone : l'école la compare à la sienne (D174).
        d.headers.set('X-Heure-Appareil', _maintenant().toUtc().toIso8601String());
        if (jeton != null) d.headers.set(HttpHeaders.authorizationHeader, 'Bearer $jeton');
        if (corps != null) {
          d.headers.contentType = ContentType.json;
          d.add(utf8.encode(jsonEncode(corps)));
        }
        final r = await d.close();
        return (r.statusCode, await utf8.decodeStream(r));
      }().timeout(const Duration(seconds: 25));
    } on Exception {
      demande?.abort();
      throw HorsDePortee();
    }
    final dynamic lu;
    try {
      lu = texte.isEmpty ? null : jsonDecode(texte);
    } on FormatException {
      throw Refus('PAS_UNE_ECOLE', "Cette adresse n'est pas celle d'un serveur d'école.");
    }
    if (statut >= 200 && statut < 300) return lu;
    if (lu is Json && lu['code'] is String && lu['message'] is String) {
      throw Refus(lu['code'] as String, lu['message'] as String);
    }
    throw Refus('REFUS', "Le serveur de l'école n'a pas pu répondre. Réessayer dans un moment.");
  }
}
