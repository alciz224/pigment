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

/// Ce que contient l'image montrée par le bureau (D-097, D-120) :
/// « http://192.168.1.10:8080/telephone#ABCD2345 », ou, d'une école pas encore à jour,
/// « pigment:192.168.1.10:8080/ABCD2345 ».
({String adresse, String code})? lireImage(String contenu) {
  final m =
      RegExp(r'^(https?://[^/#]+)/telephone#([^/#]+)$').firstMatch(contenu) ??
      RegExp(r'^pigment:([^/#]+)/([^/#]+)$').firstMatch(contenu);
  final adresse = m == null ? null : adresseNormale(m[1]!);
  return adresse == null ? null : (adresse: adresse, code: m![2]!);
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

  /// Range dans `vers` le fichier de l'école, et reprend où il s'était arrêté si c'est encore le
  /// même (`sceau`). Une coupure garde ce qui est déjà là.
  Future<void> telecharger(
    String adresse,
    String chemin,
    File vers, {
    required String sceau,
    required void Function(int recus, int total) avance,
  }) async {
    HttpClientRequest? demande;
    RandomAccessFile? sortie;
    try {
      var la = await vers.exists() ? await vers.length() : 0;
      final d = demande = await _client.openUrl('GET', Uri.parse('$adresse$chemin')).timeout(_attente);
      d.followRedirects = false;
      if (la > 0) {
        d.headers
          ..set(HttpHeaders.rangeHeader, 'bytes=$la-')
          ..set(HttpHeaders.ifRangeHeader, sceau);
      }
      final r = await d.close().timeout(_attente);
      if (r.statusCode != HttpStatus.ok && r.statusCode != HttpStatus.partialContent) {
        throw Refus('REFUS', "Le serveur de l'école n'a pas donné l'application. Réessayer dans un moment.");
      }
      if (r.statusCode == HttpStatus.ok) la = 0;
      // Un serveur qui n'annonce pas la taille n'est pas le nôtre.
      if (r.contentLength <= 0) throw HorsDePortee();
      final total = la + r.contentLength;
      final s = sortie = await vers.open(mode: la == 0 ? FileMode.write : FileMode.append);
      await for (final o in r.timeout(_attente)) {
        await s.writeFrom(o);
        avance(la += o.length, total);
      }
    } on Refus {
      rethrow;
    } on FileSystemException {
      // Plus de place sur ce téléphone : l'école n'y est pour rien.
      demande?.abort();
      rethrow;
    } on Exception {
      demande?.abort();
      throw HorsDePortee();
    } finally {
      await sortie?.close();
    }
  }

  static const _attente = Duration(seconds: 25);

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
      }().timeout(_attente);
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
