import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import '../composants.dart';
import '../modele.dart';
import '../notes.dart';
import '../telephone.dart';
import '../theme.dart';

/// Une nouvelle évaluation : la période d'abord, puis le type et la date (D-061). Rien ne part
/// d'ici : elle s'enregistre avec ses notes. Rend l'évaluation à noter, et ce qu'il faut envoyer
/// pour la créer.
class PageCreation extends StatefulWidget {
  const PageCreation(this.t, this.cours, this.classe, {super.key, this.fiche, this.demande});
  final Telephone t;
  final Cours cours;
  final String classe;

  /// Celle qu'on corrige, pas encore à l'école.
  final Evaluation? fiche;
  final Json? demande;

  @override
  State<PageCreation> createState() => _PageCreationState();
}

class _PageCreationState extends State<PageCreation> {
  Cours get _cours => widget.cours;
  late final _id = widget.fiche?.id ?? uuid();
  late String _date;
  late Periode _periode;
  late String _type = widget.demande?['type_evaluation'] as String? ?? _cours.types.first.code;
  late final _sur = TextEditingController(text: widget.fiche?.noteSur ?? _cours.noteSur);
  late final _libelle = TextEditingController(text: widget.fiche?.libelle ?? '');
  String? _refus;

  @override
  void initState() {
    super.initState();
    final jour = widget.fiche?.date ?? _iso(widget.t.maintenant().toUtc());
    // La période du jour ; entre deux périodes, la dernière commencée, sinon la prochaine.
    _periode =
        _cours.periodes.where((p) => p.ramener(jour) == jour).firstOrNull ??
        _cours.periodes.where((p) => p.du.compareTo(jour) <= 0).lastOrNull ??
        _cours.periodes.first;
    _date = _periode.ramener(jour);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) ScaffoldMessenger.of(context).clearSnackBars();
    });
  }

  @override
  void dispose() {
    _sur.dispose();
    _libelle.dispose();
    super.dispose();
  }

  static String _iso(DateTime d) => d.toIso8601String().substring(0, 10);

  Future<void> _choisirLaDate() async {
    final d = await showDatePicker(
      context: context,
      initialDate: DateTime.parse(_date),
      firstDate: DateTime.parse(_periode.du),
      lastDate: DateTime.parse(_periode.au),
    );
    if (d != null && mounted) setState(() => _date = _iso(d));
  }

  void _continuer() {
    final sur = centiemes(_sur.text);
    if (sur == null || sur == 0) {
      setState(() => _refus = 'Écrire sur combien cette évaluation est notée : 20, par exemple.');
      return;
    }
    final type = _cours.types.firstWhere((t) => t.code == _type);
    final titre = _libelle.text.trim();
    final demande = {
      'attribution': _cours.attribution,
      'type_evaluation': type.code,
      'libelle': titre.isEmpty ? type.libelle : titre,
      'date': _date,
      'note_sur': nombre(sur),
      'compte_dans_moyenne': true,
    };
    final fiche = Evaluation({
      'evaluation': _id,
      'classe': _cours.classe,
      'matiere': _cours.matiere,
      'titre': '${widget.classe} · ${_cours.nom}',
      'type_evaluation': type.libelle,
      'periode': _periode.libelle,
      'date': _date,
      'libelle': titre.isEmpty ? null : titre,
      'note_sur': nombre(sur),
      'compte_dans_moyenne': true,
    });
    Navigator.pop(context, (fiche, demande));
  }

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    final choisi = (c.primairePale, c.primaire, c.lien);
    final jour = MaterialLocalizations.of(context).formatFullDate(DateTime.parse(_date));
    return PageFormulaire(
      barre: AppBar(titleSpacing: 0, toolbarHeight: 64, title: TitreDeBarre(widget.classe, _cours.nom)),
      enfants: [
        Titre(widget.fiche == null ? 'Nouvelle évaluation' : "Modifier l'évaluation"),
        if (_refus != null) Bandeau(Ton.alerte, _refus!),
        _Groupe(
          'Période',
          aide: _periode.dates,
          choix: [
            for (final p in _cours.periodes)
              Choix(
                p.libelle,
                choisi: p == _periode,
                couleurs: choisi,
                marge: 14,
                geste: () => setState(() {
                  _periode = p;
                  _date = p.ramener(_date);
                }),
              ),
          ],
        ),
        _Groupe(
          'Type',
          choix: [
            for (final t in _cours.types)
              Choix(
                t.libelle,
                choisi: t.code == _type,
                couleurs: choisi,
                marge: 14,
                geste: () => setState(() => _type = t.code),
              ),
          ],
        ),
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Text('Date', style: TextStyle(fontSize: 15, fontWeight: FontWeight.w600)),
            const SizedBox(height: 6),
            Semantics(
              button: true,
              label: 'Date : $jour',
              excludeSemantics: true,
              onTap: _choisirLaDate,
              child: Material(
                color: c.champ,
                shape: RoundedRectangleBorder(
                  borderRadius: rayon,
                  side: BorderSide(color: c.trait),
                ),
                clipBehavior: Clip.antiAlias,
                child: InkWell(
                  onTap: _choisirLaDate,
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 14),
                    child: Row(
                      children: [
                        Icon(LucideIcons.calendarDays, size: 20, color: c.doux),
                        const SizedBox(width: 14),
                        Expanded(child: Text(jour, style: const TextStyle(fontSize: 17))),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ],
        ),
        Champ(
          etiquette: 'Note sur',
          icone: LucideIcons.target,
          valeur: _sur,
          clavier: const TextInputType.numberWithOptions(decimal: true),
        ),
        Champ(
          etiquette: 'Titre (facultatif)',
          icone: LucideIcons.tag,
          valeur: _libelle,
          exemple: 'Fractions, dictée…',
          majuscules: TextCapitalization.sentences,
          action: TextInputAction.done,
        ),
        Principal('Saisir les notes', attente: false, icone: LucideIcons.arrowRight, geste: _continuer),
      ],
    );
  }
}

/// Une étiquette et ses choix, côte à côte ou l'un sous l'autre selon la place.
class _Groupe extends StatelessWidget {
  const _Groupe(this.nom, {required this.choix, this.aide});
  final String nom;
  final List<Widget> choix;
  final String? aide;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(nom, style: const TextStyle(fontSize: 15, fontWeight: FontWeight.w600)),
      const SizedBox(height: 6),
      Wrap(
        spacing: 8,
        runSpacing: 8,
        children: [
          for (final x in choix)
            ConstrainedBox(
              constraints: const BoxConstraints(minWidth: 88),
              child: IntrinsicWidth(child: x),
            ),
        ],
      ),
      if (aide != null)
        Padding(
          padding: const EdgeInsets.only(top: 6),
          child: Text(aide!.enTete, style: TextStyle(fontSize: 14, color: Couleurs.de(context).doux)),
        ),
    ],
  );
}
