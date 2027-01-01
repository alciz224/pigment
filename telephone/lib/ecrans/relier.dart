import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import '../composants.dart';
import '../serveur.dart';
import '../telephone.dart';
import 'scanner.dart';

/// Relier ce téléphone à l'école : lire l'image montrée par le bureau (D-097), ou taper.
class Relier extends StatefulWidget {
  const Relier(this.t, {super.key});
  final Telephone t;

  @override
  State<Relier> createState() => _RelierState();
}

class _RelierState extends State<Relier> {
  final _adresse = TextEditingController();
  final _code = TextEditingController();
  bool _taper = false;
  bool _attente = false;
  String? _refus;

  @override
  void initState() {
    super.initState();
    _adresse.text = (widget.t.ecole?.adresse ?? '').replaceFirst('http://', '');
    _adresse.addListener(_rafraichir);
    _code.addListener(_rafraichir);
  }

  void _rafraichir() => setState(() {});

  @override
  void dispose() {
    _adresse.dispose();
    _code.dispose();
    super.dispose();
  }

  Future<void> _scanner() async {
    final lu = await Navigator.of(context).push<String>(MaterialPageRoute(builder: (_) => const Scanner()));
    if (lu == null || !mounted) return;
    final image = lireImage(lu);
    if (image == null) {
      return setState(() => _refus = "Cette image n'est pas celle de l'école.");
    }
    await _relier(image.adresse, image.code);
  }

  Future<void> _envoyer() async {
    final a = adresseNormale(_adresse.text);
    if (a == null) {
      return setState(() => _refus = "Cette adresse ne convient pas (exemple : 192.168.1.10:8080).");
    }
    await _relier(a, _code.text);
  }

  Future<void> _relier(String adresse, String code) async {
    setState(() {
      _attente = true;
      _refus = null;
    });
    try {
      await widget.t.relier(adresse, code);
    } on Object catch (e) {
      if (mounted) setState(() => _refus = phrase(e));
    } finally {
      if (mounted) setState(() => _attente = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final t = widget.t;
    final perdue = t.ecole;
    final autres = t.ecoles.where((e) => e.cle != null).toList();
    final pret = _adresse.text.trim().isNotEmpty && _code.text.trim().isNotEmpty;
    final gardes = perdue?.envois.where((x) => x.etat == 'attente').length ?? 0;
    return PageFormulaire(
      enfants: [
        Titre(
          perdue == null ? "Relier ce téléphone à l'école" : 'Relier de nouveau à ${perdue.nom}',
          aide:
              "Sur l'ordinateur de l'école, la direction ouvre « Postes et téléphones » et ajoute ce "
              "téléphone : une image et un code s'affichent.",
        ),
        if (perdue?.message case final m?) Bandeau(Ton.attention, m),
        if (gardes > 0)
          Bandeau(
            Ton.info,
            gardes == 1
                ? "Un appel n'est pas encore parti. Il partira quand son auteur sera de nouveau entré."
                : "$gardes appels ne sont pas encore partis. Ils partiront quand leur auteur sera de nouveau entré.",
          ),
        if (_refus != null) Bandeau(Ton.alerte, _refus!),
        if (!_taper) ...[
          Principal("Scanner l'image", attente: _attente, icone: LucideIcons.scanLine, geste: _scanner),
          Center(
            child: TextButton(
              onPressed: () => setState(() => _taper = true),
              child: const Text('Taper le code'),
            ),
          ),
        ] else ...[
          Champ(
            etiquette: "Adresse du serveur de l'école",
            icone: LucideIcons.server,
            valeur: _adresse,
            exemple: '192.168.1.10:8080',
            clavier: TextInputType.url,
          ),
          Champ(
            etiquette: "Code affiché à l'école",
            icone: LucideIcons.keyRound,
            valeur: _code,
            majuscules: TextCapitalization.characters,
            clavier: TextInputType.visiblePassword,
            action: TextInputAction.done,
            fini: pret ? _envoyer : null,
          ),
          Principal('Relier', attente: _attente, geste: pret ? _envoyer : null),
          Center(
            child: TextButton(
              onPressed: () => setState(() => _taper = false),
              child: const Text("Scanner l'image"),
            ),
          ),
        ],
        for (final e in autres)
          Ligne(icone: LucideIcons.school, titre: 'Revenir à ${e.nom}', geste: () => t.ouvrirEcole(e)),
      ],
    );
  }
}
