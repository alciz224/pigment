/// Une couleur s'écrit une fois (D-104) : le téléphone a celles du bureau, clair et sombre.
library;

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:telephone/theme.dart';

void main() {
  final css = File('../bureau/src/theme.css').readAsStringSync();
  final coupe = css.indexOf(':root.sombre');
  Map<String, int> lues(String bloc) => {
    for (final m in RegExp(r'--([a-z-]+):\s*#([0-9a-f]{6});').allMatches(bloc))
      m[1]!: 0xff000000 | int.parse(m[2]!, radix: 16),
  };
  final clair = lues(css.substring(0, coupe));
  final sombre = {...clair, ...lues(css.substring(coupe))};

  for (final (nom, du, attendu) in [('clair', Couleurs.clair, clair), ('sombre', Couleurs.sombre, sombre)]) {
    test('mêmes couleurs que le bureau ($nom)', () {
      expect(
        {for (final c in du.parNom.entries) c.key: c.value.toARGB32()},
        {for (final k in du.parNom.keys) k: attendu[k]},
      );
    });
  }
}
