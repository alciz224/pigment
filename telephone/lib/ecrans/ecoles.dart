import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import '../composants.dart';
import '../serveur.dart';
import '../telephone.dart';
import '../theme.dart';

/// Les écoles reliées : en changer, en ajouter une, corriger l'adresse de celle qui est ouverte.
class Ecoles extends StatefulWidget {
  const Ecoles(this.t, {super.key});
  final Telephone t;

  @override
  State<Ecoles> createState() => _EcolesState();
}

class _EcolesState extends State<Ecoles> {
  late final _adresse = TextEditingController(text: widget.t.ecole?.adresse.replaceFirst('http://', ''));
  bool _attente = false;
  bool _fait = false;
  String? _refus;

  @override
  void initState() {
    super.initState();
    _adresse.addListener(() => setState(() => _fait = false));
  }

  @override
  void dispose() {
    _adresse.dispose();
    super.dispose();
  }

  Future<void> _garder() async {
    final a = adresseNormale(_adresse.text);
    if (a == null) {
      return setState(() => _refus = "Cette adresse ne convient pas (exemple : 192.168.1.10:8080).");
    }
    setState(() {
      _attente = true;
      _refus = null;
    });
    try {
      await widget.t.changerAdresse(a);
      if (mounted) setState(() => _fait = true);
    } on Object catch (e) {
      if (mounted) setState(() => _refus = phrase(e));
    } finally {
      if (mounted) setState(() => _attente = false);
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.t,
    builder: (context, _) {
      final c = Couleurs.de(context);
      final t = widget.t;
      final e = t.ecole;
      final change = e != null && adresseNormale(_adresse.text) != e.adresse;
      return PageFormulaire(
        barre: AppBar(title: const Text('Écoles')),
        enfants: [
          for (final x in t.ecoles)
            Ligne(
              icone: LucideIcons.school,
              titre: x.nom,
              detail: x == e ? 'Ouverte maintenant' : 'Appuyer pour ouvrir',
              bout: x == e ? Icon(LucideIcons.check, size: 20, color: c.succes) : null,
              geste: x == e
                  ? null
                  : () {
                      t.ouvrirEcole(x);
                      Navigator.of(context).popUntil((r) => r.isFirst);
                    },
            ),
          Ligne(
            icone: LucideIcons.plus,
            titre: 'Relier une autre école',
            detail: 'Pour qui enseigne dans deux écoles : chacune reste à part.',
            geste: () {
              t.ouvrirEcole(null);
              Navigator.of(context).popUntil((r) => r.isFirst);
            },
          ),
          if (e != null) ...[
            const SizedBox(height: 4),
            Champ(
              etiquette: 'Adresse de ${e.nom}',
              icone: LucideIcons.server,
              valeur: _adresse,
              exemple: '192.168.1.10:8080',
              clavier: TextInputType.url,
              action: TextInputAction.done,
              fini: change ? _garder : null,
            ),
            if (_refus != null) Bandeau(Ton.alerte, _refus!),
            if (_fait) const Bandeau(Ton.succes, "L'adresse est gardée."),
            if (change) Principal('Garder cette adresse', attente: _attente, geste: _garder),
          ],
          // Pour qui aide au téléphone : la première chose qu'il demandera.
          if (t.version case final v?)
            Center(
              child: Text("Version ${v.nom} de l'application", style: TextStyle(fontSize: 14, color: c.doux)),
            ),
        ],
      );
    },
  );
}
