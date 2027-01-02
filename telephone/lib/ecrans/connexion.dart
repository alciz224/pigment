import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import '../composants.dart';
import '../modele.dart';
import '../telephone.dart';
import 'ecoles.dart';

/// Entrer avec son compte de l'école, ou choisir son mot de passe avec le code reçu.
class Connexion extends StatefulWidget {
  const Connexion(this.t, {super.key, this.retour = false});
  final Telephone t;

  /// Ouverte depuis l'accueil parce que la session est à rouvrir : on y revient ensuite.
  final bool retour;

  @override
  State<Connexion> createState() => _ConnexionState();
}

class _ConnexionState extends State<Connexion> {
  late final _identifiant = TextEditingController(text: widget.t.ecole?.identifiant);
  final _motDePasse = TextEditingController();
  final _code = TextEditingController();
  bool _premiere = false;
  bool _attente = false;
  String? _refus;

  @override
  void initState() {
    super.initState();
    for (final c in [_identifiant, _motDePasse, _code]) {
      c.addListener(() => setState(() {}));
    }
  }

  @override
  void dispose() {
    for (final c in [_identifiant, _motDePasse, _code]) {
      c.dispose();
    }
    super.dispose();
  }

  bool get _pret =>
      _identifiant.text.trim().isNotEmpty &&
      _motDePasse.text.isNotEmpty &&
      (!_premiere || _code.text.trim().isNotEmpty);

  Future<void> _entrer() async {
    if (!_pret || _attente) return;
    setState(() {
      _attente = true;
      _refus = null;
    });
    try {
      if (_premiere) {
        await widget.t.activer(_identifiant.text, _code.text, _motDePasse.text);
      } else {
        await widget.t.entrer(_identifiant.text, _motDePasse.text);
      }
      if (widget.retour && mounted) Navigator.of(context).pop();
    } on Object catch (e) {
      if (mounted) setState(() => _refus = phrase(e));
    } finally {
      if (mounted) setState(() => _attente = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final e = widget.t.ecole;
    if (e == null) return const Scaffold();
    final autres = {
      for (final x in e.envois)
        if (x.etat == Envoi.attente && x.auteurNom.isNotEmpty) x.auteurNom,
    };
    return PageFormulaire(
      barre: widget.retour ? AppBar(title: const Text('Entrer de nouveau')) : null,
      enfants: [
        Titre(
          e.nom,
          aide: _premiere
              ? "Première visite : le code donné par l'école, puis le mot de passe de votre choix."
              : "Entrer avec votre compte de l'école.",
        ),
        if (e.message != null) Bandeau(Ton.attention, e.message!),
        if (autres.isNotEmpty && !widget.retour)
          Bandeau(
            Ton.info,
            'Des envois de ${autres.join(', ')} attendent sur ce téléphone. Ils partiront à son '
            'prochain passage.',
          ),
        Champ(
          etiquette: 'Téléphone ou nom de connexion',
          icone: LucideIcons.user,
          valeur: _identifiant,
          remplissage: const [AutofillHints.username],
          clavier: TextInputType.visiblePassword,
        ),
        if (_premiere)
          Champ(
            etiquette: "Code donné par l'école",
            icone: LucideIcons.keyRound,
            valeur: _code,
            majuscules: TextCapitalization.characters,
            clavier: TextInputType.visiblePassword,
          ),
        Champ(
          etiquette: _premiere ? 'Nouveau mot de passe' : 'Mot de passe',
          icone: LucideIcons.lock,
          valeur: _motDePasse,
          secret: true,
          remplissage: [_premiere ? AutofillHints.newPassword : AutofillHints.password],
          action: TextInputAction.done,
          fini: _entrer,
        ),
        if (_refus != null) Bandeau(Ton.alerte, _refus!),
        Principal('Entrer', attente: _attente, geste: _pret ? _entrer : null),
        Center(
          child: TextButton(
            onPressed: () => setState(() {
              _premiere = !_premiere;
              _refus = null;
            }),
            child: Text(_premiere ? "J'ai déjà un mot de passe" : "J'ai un code de l'école"),
          ),
        ),
        if (!widget.retour)
          Ligne(
            icone: LucideIcons.school,
            titre: "L'école et son adresse",
            detail: e.adresse.replaceFirst('http://', ''),
            bout: const Icon(LucideIcons.chevronRight, size: 20),
            geste: () =>
                Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => Ecoles(widget.t))),
          ),
      ],
    );
  }
}
