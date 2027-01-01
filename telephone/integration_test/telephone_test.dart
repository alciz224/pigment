/// Sur un téléphone Android (`flutter test integration_test`) : le vrai coffre (Keystore) et la
/// vraie lecture d'image, puis le même parcours qu'ailleurs.
library;

import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:mobile_scanner/mobile_scanner.dart';
import 'package:telephone/classeur.dart';
import 'package:telephone/modele.dart';

import '../essais/parcours.dart';

/// L'image de l'école, dessinée comme au bureau, puis lue comme par l'appareil photo.
Future<String> _scanner(Json dessin) async {
  final cote = dessin['cote'] as int;
  final trace = dessin['trace'] as String;
  const grain = 10.0;
  final enregistreur = ui.PictureRecorder();
  final toile = ui.Canvas(enregistreur)..drawColor(const ui.Color(0xffffffff), ui.BlendMode.src);
  final encre = ui.Paint()..color = const ui.Color(0xff000000);
  // « M x y h n v 1 h -n z » : un trait plein par suite de points noirs.
  for (final m in RegExp(r'M\s*(\d+)[ ,]+(\d+)\s*h\s*(\d+)').allMatches(trace)) {
    final (x, y, n) = (double.parse(m[1]!), double.parse(m[2]!), double.parse(m[3]!));
    toile.drawRect(ui.Rect.fromLTWH(x * grain, y * grain, n * grain, grain), encre);
  }
  final cotePx = (cote * grain).toInt();
  final image = await enregistreur.endRecording().toImage(cotePx, cotePx);
  final octets = (await image.toByteData(format: ui.ImageByteFormat.png))!;
  final f = File('${await CoffreAndroid().dossier()}/image.png');
  await f.writeAsBytes(Uint8List.sublistView(octets));
  final photo = MobileScannerController(autoStart: false, formats: const [BarcodeFormat.qrCode]);
  final lu = await photo.analyzeImage(f.path);
  await photo.dispose();
  await f.delete();
  return lu?.barcodes.single.rawValue ?? 'rien lu';
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('le coffre du téléphone : rien de lisible, rien de perdu', (t) async {
    final c = CoffreAndroid();
    final clair = Uint8List.fromList(List.generate(200000, (i) => i % 251));
    final ferme = await c.chiffrer(clair);
    expect(ferme.length, clair.length + 28);
    expect(await c.chiffrer(clair), isNot(ferme), reason: 'jamais deux fois le même');
    expect(await c.dechiffrer(ferme), clair);
    final abime = Uint8List.fromList(ferme)..[5000] ^= 1;
    for (final x in [abime, Uint8List(0), Uint8List(20)]) {
      await expectLater(
        c.dechiffrer(x),
        throwsA(isA<PlatformException>().having((e) => e.code, 'code', 'PERDU')),
      );
    }
  });

  parcours(coffre: CoffreAndroid.new, scanner: _scanner);
}
