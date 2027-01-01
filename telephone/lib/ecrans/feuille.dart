import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import '../composants.dart';
import '../modele.dart';
import '../telephone.dart';
import '../theme.dart';
import 'accueil.dart';

/// Ce qui est dit d'un élève sur la feuille.
typedef _Dit = ({String etat, int minutes});

const _present = (etat: 'present', minutes: 5);

/// La feuille d'appel : tout le monde est présent, on ne touche que les autres (D-060).
class PageFeuille extends StatefulWidget {
  const PageFeuille(this.t, this.jour, this.feuille, this.classe, this.moment, {super.key});
  final Telephone t;

  /// Le jour de cette feuille : une feuille restée ouverte la nuit ne sert plus.
  final String jour;
  final Feuille feuille;
  final Classe classe;
  final String moment;

  @override
  State<PageFeuille> createState() => _PageFeuilleState();
}

class _PageFeuilleState extends State<PageFeuille> {
  late Feuille _feuille = widget.feuille;
  late Classe _classe = widget.classe;
  late Moment _moment = widget.feuille.moments.firstWhere((m) => m.cle == widget.moment);
  Map<String, _Dit> _dits = {};
  bool _touche = false;
  bool _attente = false;

  @override
  void initState() {
    super.initState();
    _relire();
    widget.t.addListener(_change);
  }

  @override
  void dispose() {
    widget.t.removeListener(_change);
    super.dispose();
  }

  /// Le carnet a pu être relu pendant que la feuille est ouverte. Ce que la personne a commencé
  /// à dire n'est jamais défait ; sans saisie, la feuille suit l'école.
  void _change() {
    final carnet = widget.t.ecole?.carnet;
    if (carnet == null || !mounted || _jourPasse()) return;
    for (final j in carnet.jours) {
      for (final g in j.groupes) {
        for (final f in g.feuilles) {
          final m = f.moments.where((m) => m.cle == _moment.cle).firstOrNull;
          if (m == null) continue;
          setState(() {
            _feuille = f;
            _moment = m;
            _classe = carnet.classes[f.classe] ?? _classe;
            if (!_touche) _relire();
          });
          return;
        }
      }
    }
  }

  /// L'appel se date de l'heure où on l'enregistre (D174) : celui d'hier noterait aujourd'hui.
  bool _jourPasse() {
    if (widget.t.ecole?.carnet?.jour(widget.t.maintenant().toUtc())?.date == widget.jour) return false;
    // Pendant un dessin, on ne ferme pas une page : juste après.
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        if (!mounted) return;
        ScaffoldMessenger.of(context)
          ..clearSnackBars()
          ..showSnackBar(
            const SnackBar(content: Text("Cette feuille était d'un autre jour : elle est fermée.")),
          );
        Navigator.of(context).popUntil((r) => r.isFirst);
      })
      ..ensureVisualUpdate();
    return true;
  }

  List<Eleve> get _eleves =>
      _classe.eleves.where((e) => !_feuille.pasInscrits.contains(e.inscription)).toList();

  Signale? _signale(Eleve e) => _moment.signales[e.inscription];

  /// Une ligne qui ne se touche pas : exclu ce jour-là, ou déjà parti.
  String? _fige(Eleve e) => _feuille.exclus.contains(e.inscription)
      ? 'Exclu ce jour'
      : _signale(e)?.etat == 'depart'
      ? _signale(e)!.detail
      : null;

  /// Ce que l'école a noté, ou ce que cette personne a dit et que l'école n'a pas encore rangé.
  void _relire() {
    final x = widget.t.envoiDe(_moment) ?? _dAvant();
    if (x == null) {
      _dits = {
        for (final s in _moment.signales.values)
          s.inscription: (etat: s.etat, minutes: s.minutes ?? _present.minutes),
      };
    } else {
      _dits = {
        for (final l in (x.appel['manquants'] as List).cast<Json>())
          if (l['type'] != 'depart_anticipe')
            l['inscription'] as String: (
              etat: l['type'] == 'retard' ? 'retard' : 'absent',
              minutes: l['minutes_retard'] as int? ?? _present.minutes,
            ),
      };
    }
  }

  /// Le second appel d'une même journée part de ce qui a été dit au premier, comme à l'école une
  /// fois le premier reçu : ici il attend encore de partir.
  Envoi? _dAvant() {
    if (_moment.fait != null) return null;
    final avant = _feuille.moments
        .takeWhile((m) => m.cle != _moment.cle)
        .where((m) => m.envoi?['demi_journee'] == _moment.envoi?['demi_journee'])
        .lastOrNull;
    return avant == null ? null : widget.t.envoiDe(avant);
  }

  _Dit _dit(Eleve e) => _dits[e.inscription] ?? _present;

  void _dire(Eleve e, _Dit d) => setState(() {
    _touche = true;
    _dits = {..._dits, e.inscription: d};
  });

  List<Json> _manquants() => [
    for (final e in _eleves)
      if (_fige(e) != null)
        ?_signale(e)?.aRenvoyer
      else if (_dit(e).etat != 'present')
        {
          'inscription': e.inscription,
          'type': _dit(e).etat == 'retard' ? 'retard' : 'absence',
          if (_dit(e).etat == 'retard') 'minutes_retard': _dit(e).minutes,
          'commentaire': _signale(e)?.commentaire,
        },
  ];

  Future<bool> _quitter() async {
    if (!_touche) return true;
    final oui = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text("Cet appel n'est pas enregistré"),
        content: const Text('Ce que vous avez touché sera oublié.'),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, true), child: const Text('Oublier')),
          TextButton(onPressed: () => Navigator.pop(context, false), child: const Text("Continuer l'appel")),
        ],
      ),
    );
    return oui ?? false;
  }

  Future<void> _changerDeMoment(Moment m) async {
    if (m.cle == _moment.cle || !await _quitter() || !mounted) return;
    setState(() {
      _moment = m;
      _touche = false;
      _relire();
    });
  }

  Future<void> _enregistrer() async {
    if (_jourPasse()) return;
    setState(() => _attente = true);
    final navigateur = Navigator.of(context);
    final messager = ScaffoldMessenger.of(context);
    final titre = [_classe.nom, ?_feuille.matiere].join(' · ');
    try {
      await widget.t.enregistrer(_moment, '$titre, ${_moment.nom.toLowerCase()}', _manquants());
      if (!mounted) return;
      setState(() => _touche = false);
      messager
        ..clearSnackBars()
        ..showSnackBar(SnackBar(content: Text('Appel de ${_classe.nom} enregistré.')));
      navigateur.pop();
    } on Object catch (e) {
      if (!mounted) return;
      setState(() => _attente = false);
      messager.showSnackBar(SnackBar(content: Text(phrase(e))));
    }
  }

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    final eleves = _eleves;
    final libres = eleves.where((e) => _fige(e) == null).toList();
    final x = widget.t.envoiDe(_moment);
    final ferme = _moment.ferme;
    final dejaFait = widget.t.fait(_moment);
    return PopScope(
      canPop: !_touche,
      onPopInvokedWithResult: (parti, _) async {
        if (parti) return;
        final navigateur = Navigator.of(context);
        if (await _quitter() && mounted) {
          setState(() => _touche = false);
          navigateur.pop();
        }
      },
      child: Scaffold(
        appBar: AppBar(
          titleSpacing: 0,
          toolbarHeight: 64,
          title: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                _classe.nom,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(fontSize: 18, fontWeight: FontWeight.w700),
              ),
              if (_feuille.matiere != null || _feuille.heures != null)
                Text(
                  [?_feuille.matiere, ?_feuille.heures].join(' · '),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: 14, fontWeight: FontWeight.w400, color: c.doux),
                ),
            ],
          ),
        ),
        body: SafeArea(
          child: Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 640),
              child: Column(
                children: [
                  _Moments(_feuille.moments, _moment, _changerDeMoment),
                  Expanded(
                    child: ferme != null
                        ? ListView(children: [Vide(LucideIcons.lock, "Pas d'appel : $ferme.")])
                        : ListView(
                            padding: const EdgeInsets.fromLTRB(16, 12, 16, 20),
                            children: [
                              if (x?.etat == Envoi.refuse) ...[
                                Bandeau(Ton.alerte, x!.message ?? "L'école n'a pas pris cet appel."),
                                const SizedBox(height: 12),
                              ] else if (dejaFait) ...[
                                EtatDuMoment(widget.t, _moment),
                                const SizedBox(height: 12),
                              ],
                              if (eleves.isEmpty)
                                const Vide(LucideIcons.users, 'Aucun élève dans cette classe à cette date.')
                              else
                                _liste(c, eleves),
                            ],
                          ),
                  ),
                  if (ferme == null && eleves.isNotEmpty) _barre(c, libres, dejaFait),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _liste(Couleurs c, List<Eleve> eleves) => Material(
    color: c.surface,
    shape: RoundedRectangleBorder(
      borderRadius: rayonGrand,
      side: BorderSide(color: c.trait),
    ),
    clipBehavior: Clip.antiAlias,
    child: Column(
      children: [
        for (final (i, e) in eleves.indexed) ...[
          if (i > 0) const Divider(),
          _LigneEleve(
            eleve: e,
            dit: _dit(e),
            fige: _fige(e),
            exclu: _feuille.exclus.contains(e.inscription),
            detail: _signale(e)?.detail,
            justifiee: _signale(e)?.justifiee ?? false,
            choix: _feuille.choix,
            minutes: widget.t.ecole?.carnet?.minutes ?? const [],
            dire: (d) => _dire(e, d),
          ),
        ],
      ],
    ),
  );

  /// « 2 absents, 1 retard sur 41 élèves. » : de quoi comparer avec les têtes dans la salle.
  String _resume(List<Eleve> libres) {
    String n(String etat, String un, String des) {
      final k = libres.where((e) => _dit(e).etat == etat).length;
      return k == 0 ? '' : '$k ${k == 1 ? un : des}';
    }

    final dits = [
      n('absent', 'absent', 'absents'),
      n('retard', 'retard', 'retards'),
    ].where((d) => d.isNotEmpty);
    final sur = libres.length == 1 ? '1 élève' : '${libres.length} élèves';
    return dits.isEmpty ? 'Personne à signaler sur $sur.' : '${dits.join(', ')} sur $sur.';
  }

  Widget _barre(Couleurs c, List<Eleve> libres, bool dejaFait) {
    final resume = Text(
      _resume(libres),
      textAlign: TextAlign.center,
      style: TextStyle(fontSize: 15, color: c.doux),
    );
    final bouton = Principal(
      dejaFait
          ? "Corriger l'appel"
          : libres.every((e) => _dit(e).etat == _present.etat)
          ? 'Tout le monde est là'
          : "Enregistrer l'appel",
      attente: _attente,
      icone: LucideIcons.checkCheck,
      geste: _enregistrer,
    );
    return Container(
      decoration: BoxDecoration(
        color: c.surface,
        border: Border(top: BorderSide(color: c.trait)),
      ),
      padding: const EdgeInsets.fromLTRB(16, 10, 16, 12),
      // Téléphone couché : une seule ligne, pour laisser la place aux noms.
      child: MediaQuery.sizeOf(context).height < 480
          ? Row(
              children: [
                Expanded(child: resume),
                const SizedBox(width: 16),
                Expanded(child: bouton),
              ],
            )
          : Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [resume, const SizedBox(height: 8), bouton],
            ),
    );
  }
}

/// « Matin », « Après-midi » : celui qui est ouvert est souligné.
class _Moments extends StatelessWidget {
  const _Moments(this.moments, this.choisi, this.changer);
  final List<Moment> moments;
  final Moment choisi;
  final void Function(Moment) changer;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    return Container(
      decoration: BoxDecoration(
        color: c.surface,
        border: Border(bottom: BorderSide(color: c.trait)),
      ),
      child: Row(
        children: [
          for (final m in moments)
            Expanded(
              child: Semantics(
                button: true,
                selected: m.cle == choisi.cle,
                child: InkWell(
                  onTap: () => changer(m),
                  child: Container(
                    constraints: const BoxConstraints(minHeight: 48),
                    alignment: Alignment.center,
                    padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 8),
                    decoration: BoxDecoration(
                      border: Border(
                        bottom: BorderSide(
                          width: 3,
                          color: m.cle == choisi.cle ? c.primaire : Colors.transparent,
                        ),
                      ),
                    ),
                    child: Text(
                      m.nom,
                      textAlign: TextAlign.center,
                      style: TextStyle(
                        fontSize: 16,
                        fontWeight: m.cle == choisi.cle ? FontWeight.w700 : FontWeight.w500,
                        color: m.cle == choisi.cle ? c.lien : c.doux,
                      ),
                    ),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class _LigneEleve extends StatelessWidget {
  const _LigneEleve({
    required this.eleve,
    required this.dit,
    required this.fige,
    required this.exclu,
    required this.detail,
    required this.justifiee,
    required this.choix,
    required this.minutes,
    required this.dire,
  });
  final Eleve eleve;
  final _Dit dit;
  final String? fige;
  final bool exclu;
  final String? detail;
  final bool justifiee;
  final List<String> choix;
  final List<int> minutes;
  final void Function(_Dit) dire;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    final lettres = MediaQuery.textScalerOf(context).scale(1);
    final nom = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          eleve.nom,
          style: TextStyle(
            fontSize: 16,
            height: 1.3,
            fontWeight: FontWeight.w600,
            color: fige == null ? c.texte : c.doux,
          ),
        ),
        if (fige != null)
          Padding(
            padding: const EdgeInsets.only(top: 3),
            child: Row(
              children: [
                Icon(exclu ? LucideIcons.ban : LucideIcons.doorOpen, size: 16, color: c.doux),
                const SizedBox(width: 7),
                Expanded(
                  child: Text(fige!, style: TextStyle(fontSize: 15, color: c.doux)),
                ),
              ],
            ),
          )
        else if (detail != null || justifiee)
          Padding(
            padding: const EdgeInsets.only(top: 2),
            child: Text(
              [?detail, if (justifiee) 'Justifiée'].join(' · '),
              style: TextStyle(fontSize: 14, color: c.doux),
            ),
          ),
      ],
    );
    return Padding(
      padding: const EdgeInsets.fromLTRB(14, 10, 12, 10),
      child: LayoutBuilder(
        builder: (context, place) {
          // Petit téléphone ou grandes lettres : les boutons passent sous le nom.
          final serre = place.maxWidth < 290 * lettres;
          final etats = [
            for (final e in choix)
              if (e != _present.etat) _etat(c, e, 69 * lettres),
          ];
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (fige != null)
                Padding(padding: const EdgeInsets.symmetric(vertical: 4), child: nom)
              else if (serre) ...[
                nom,
                const SizedBox(height: 8),
                Wrap(spacing: 8, runSpacing: 8, children: etats),
              ] else
                Row(
                  children: [
                    Expanded(child: nom),
                    for (final b in etats) ...[const SizedBox(width: 6), b],
                  ],
                ),
              if (fige == null && dit.etat == 'retard') ...[
                const SizedBox(height: 8),
                Row(
                  children: [
                    for (final (i, n) in minutes.indexed) ...[
                      if (i > 0) const SizedBox(width: 8),
                      Expanded(
                        child: _Bouton(
                          '$n min',
                          eleve: eleve.nom,
                          choisi: n == dit.minutes,
                          couleurs: (c.attentionClair, c.attentionTrait, c.attention),
                          geste: () => dire((etat: 'retard', minutes: n)),
                        ),
                      ),
                    ],
                  ],
                ),
              ],
            ],
          );
        },
      ),
    );
  }

  /// Appuyer signale ; appuyer de nouveau remet « présent ».
  Widget _etat(Couleurs c, String e, double largeur) => SizedBox(
    width: largeur,
    child: _Bouton(
      _noms[e] ?? e,
      eleve: eleve.nom,
      choisi: dit.etat == e,
      couleurs: e == 'retard'
          ? (c.attentionClair, c.attentionTrait, c.attention)
          : (c.alerteClair, c.alerteTrait, c.alerte),
      geste: () => dire((etat: dit.etat == e ? _present.etat : e, minutes: dit.minutes)),
    ),
  );

  static const _noms = {'absent': 'Absent', 'retard': 'Retard'};
}

/// Un choix : plein de sa couleur quand il est pris.
class _Bouton extends StatelessWidget {
  const _Bouton(
    this.nom, {
    required this.eleve,
    required this.choisi,
    required this.couleurs,
    required this.geste,
  });
  final String nom;
  final String eleve;
  final bool choisi;
  final (Color, Color, Color) couleurs;
  final VoidCallback geste;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    final (fond, trait, encre) = choisi ? couleurs : (c.surface, c.trait, c.doux);
    return Semantics(
      button: true,
      selected: choisi,
      label: '$nom, $eleve',
      excludeSemantics: true,
      onTap: geste,
      child: Material(
        color: fond,
        shape: RoundedRectangleBorder(
          borderRadius: rayon,
          side: BorderSide(color: trait),
        ),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: geste,
          child: Container(
            constraints: const BoxConstraints(minHeight: 44),
            alignment: Alignment.center,
            padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 6),
            child: Text(
              nom,
              textAlign: TextAlign.center,
              style: TextStyle(
                fontSize: 15,
                fontWeight: choisi ? FontWeight.w700 : FontWeight.w500,
                color: encre,
              ),
            ),
          ),
        ),
      ),
    );
  }
}
