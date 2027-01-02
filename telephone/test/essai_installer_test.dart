import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// `essais/installer.mjs` ne tourne que sur un Android simulé, vingt minutes plus tard : ce qu'il
/// attend à l'écran se vérifie ici, tout de suite (E-314).
void main() {
  test("l'essai d'installation attend des phrases que l'application dit", () {
    String simple(String s) => s.replaceAll(r"\'", "'").replaceAll('\u00a0', ' ').replaceAll('\u202f', ' ');
    final application = simple(
      Directory('lib')
          .listSync(recursive: true)
          .whereType<File>()
          .where((f) => f.path.endsWith('.dart'))
          .map((f) => f.readAsStringSync())
          .join('\n'),
    );
    // Dites par Android, écrites par le serveur, ou faites avec un nom ou un nombre.
    const ailleurs = {
      'Allow from this source',
      'Une nouvelle version',
      'CM2 A',
      '1 absent',
      'Absent, BAH Aïssatou',
    };
    final essai = File('essais/installer.mjs').readAsStringSync();
    final attendues = RegExp(r'(?:voir|toucher|porte|repondre)\("([^"]+)"')
        .allMatches(essai)
        .map((m) => simple(m[1]!))
        .toSet();
    expect(attendues.length, greaterThan(10));
    expect(attendues.where((p) => !ailleurs.contains(p) && !application.contains(p)), isEmpty);
  });
}
