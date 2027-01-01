/// Sur cette machine, à la taille d'un téléphone ; le coffre est celui des essais.
library;

import 'package:flutter_test/flutter_test.dart';

import '../test/faux_serveur.dart';
import '../test/outils.dart';
import 'parcours.dart';

void main() {
  LiveTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(preparer);
  parcours(coffre: CoffreDEssai.new, avant: (t) => t.taille(360, 740));
}
