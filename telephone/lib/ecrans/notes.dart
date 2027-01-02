import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import '../composants.dart';
import '../modele.dart';
import '../notes.dart';
import '../telephone.dart';
import '../theme.dart';
import 'accueil.dart';
import 'creation.dart';
import 'saisie.dart';

/// « Devoir du 12/11/2026 ».
String ditEvaluation(Evaluation v) => '${v.type} du ${dateCourte(v.date)}';

/// Les cours de la personne, par classe ; ses examens blancs à corriger d'abord.
List<Widget> lesCours(BuildContext context, Telephone t, Carnet carnet) {
  final c = Couleurs.de(context);
  final n = carnet.notes!;
  final classes = {for (final x in n.cours) x.classe};
  return [
    Semantics(
      header: true,
      child: const Text(
        'Vos notes',
        style: TextStyle(fontSize: 22, height: 1.3, fontWeight: FontWeight.w700),
      ),
    ),
    const SizedBox(height: 2),
    Text(insecable(n.resume), style: TextStyle(fontSize: 16, height: 1.4, color: c.texte)),
    const SizedBox(height: 4),
    Fraicheur(t, carnet),
    const SizedBox(height: 14),
    if (n.examens.isNotEmpty) ...[
      _Groupe('Examens blancs à corriger', [
        for (final v in n.examens)
          _Rang(
            titre: v.titre,
            detail: '${v.libelle ?? v.type} · ${dateCourte(v.date)}',
            etat: etatDeLEvaluation(t, v, c),
            geste: () => Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => PageNotes(t, v))),
          ),
      ]),
      const SizedBox(height: 12),
    ],
    for (final k in classes) ...[
      _Groupe(n.classes[k]?.nom ?? '', [
        for (final x in n.cours.where((x) => x.classe == k))
          _Rang(
            titre: x.nom,
            etat: _etatDuCours(t, x, c),
            geste: () =>
                Navigator.of(context)
                    .push(MaterialPageRoute<void>(builder: (_) => PageCours(t, x.attribution))),
          ),
      ]),
      const SizedBox(height: 12),
    ],
  ];
}

Etat _etatDuCours(Telephone t, Cours x, Couleurs c) {
  final envois = [for (final v in t.evaluationsDe(x)) ...t.envoisNotes(v.id)];
  if (envois.any((e) => e.etat == Envoi.refuse)) {
    return Etat(LucideIcons.circleAlert, c.alerte, "Un envoi refusé par l'école");
  }
  if (envois.any((e) => e.etat == Envoi.attente)) {
    return Etat(LucideIcons.cloudUpload, c.info, 'Notes à envoyer');
  }
  return x.aJour
      ? Etat(LucideIcons.circleCheck, c.succes, x.phrase)
      : Etat(LucideIcons.clock, c.attention, x.phrase);
}

/// Où en est une évaluation : ce qui attend sur ce téléphone passe avant ce que l'école a.
Etat etatDeLEvaluation(Telephone t, Evaluation v, Couleurs c) {
  final x = t.envoisNotes(v.id).where((x) => !x.dansLeCarnet || x.etat == Envoi.conflit).lastOrNull;
  String notes(int n, String suite) =>
      n == 0 ? 'Évaluation $suite' : '$n ${n == 1 ? 'note' : 'notes'} $suite';
  return switch (x?.etat) {
    Envoi.refuse => Etat(LucideIcons.circleAlert, c.alerte, "Refusé par l'école"),
    Envoi.conflit => Etat(LucideIcons.scale, c.attention, 'Une note attend le choix de la direction'),
    Envoi.attente => Etat(LucideIcons.cloudUpload, c.info, notes(x!.nombre, 'à envoyer')),
    Envoi.envoye => Etat(
      LucideIcons.circleCheck,
      c.succes,
      notes(x!.nombre, x.nombre > 1 ? 'envoyées' : 'envoyée'),
    ),
    _ when v.complete => Etat(LucideIcons.circleCheck, c.succes, v.compte),
    _ when v.fermee != null => Etat(LucideIcons.lock, c.doux, v.compte),
    _ => Etat(LucideIcons.clock, c.attention, v.compte),
  };
}

/// Une classe et ses matières, d'un seul bloc.
class _Groupe extends StatelessWidget {
  const _Groupe(this.titre, this.rangs);
  final String titre;
  final List<Widget> rangs;

  @override
  Widget build(BuildContext context) => Carte(
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 14, 16, 10),
          child: Semantics(
            header: true,
            child: Text(titre, style: const TextStyle(fontSize: 18, fontWeight: FontWeight.w700)),
          ),
        ),
        for (final r in rangs) ...[const Divider(), r],
      ],
    ),
  );
}

class _Rang extends StatelessWidget {
  const _Rang({required this.titre, this.detail, required this.etat, required this.geste});
  final String titre;
  final String? detail;
  final Etat etat;
  final VoidCallback geste;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    return Semantics(
      button: true,
      child: InkWell(
        onTap: geste,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(16, 12, 12, 12),
          child: Row(
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      titre,
                      style: const TextStyle(fontSize: 16, height: 1.3, fontWeight: FontWeight.w600),
                    ),
                    if (detail != null)
                      Padding(
                        padding: const EdgeInsets.only(top: 2),
                        child: Text(detail!, style: TextStyle(fontSize: 15, height: 1.35, color: c.doux)),
                      ),
                    const SizedBox(height: 5),
                    etat,
                  ],
                ),
              ),
              Icon(LucideIcons.chevronRight, size: 20, color: c.doux),
            ],
          ),
        ),
      ),
    );
  }
}

/// Un cours : ses évaluations par période, et de quoi en créer une.
class PageCours extends StatelessWidget {
  const PageCours(this.t, this.attribution, {super.key});
  final Telephone t;
  final String attribution;

  Future<void> _creer(BuildContext context, Cours x, String classe) async {
    final navigateur = Navigator.of(context);
    final neuve = await navigateur.push(
      MaterialPageRoute<(Evaluation, Json)>(builder: (_) => PageCreation(t, x, classe)),
    );
    if (neuve == null) return;
    await navigateur.push(MaterialPageRoute<void>(builder: (_) => PageNotes(t, neuve.$1, demande: neuve.$2)));
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: t,
    builder: (context, _) {
      final c = Couleurs.de(context);
      final n = t.notes;
      final x = n?.cours.where((x) => x.attribution == attribution).firstOrNull;
      final classe = n?.classes[x?.classe]?.nom ?? '';
      final evaluations = x == null ? const <Evaluation>[] : t.evaluationsDe(x);
      // Dans l'ordre où elles paraissent : la plus récente en haut.
      final periodes = {for (final v in evaluations) v.periode};
      return Scaffold(
        appBar: AppBar(titleSpacing: 0, toolbarHeight: 64, title: TitreDeBarre(classe, x?.nom)),
        body: SafeArea(
          child: Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 640),
              child: ListView(
                padding: const EdgeInsets.fromLTRB(16, 16, 16, 28),
                children: [
                  if (x == null)
                    const Vide(LucideIcons.notebookPen, "L'école ne vous confie plus ce cours.")
                  else ...[
                    if (x.creationImpossible case final pourquoi?)
                      Bandeau(Ton.info, pourquoi, icone: LucideIcons.lock)
                    else
                      Principal(
                        'Nouvelle évaluation',
                        attente: false,
                        icone: LucideIcons.plus,
                        geste: () => _creer(context, x, classe),
                      ),
                    if (evaluations.isEmpty && x.closes == null)
                      const Vide(LucideIcons.notebookPen, 'Aucune évaluation dans ce cours pour le moment.'),
                    for (final p in periodes) ...[
                      const SizedBox(height: 16),
                      _Groupe(p, [
                        for (final v in evaluations.where((v) => v.periode == p))
                          _Rang(
                            titre: ditEvaluation(v),
                            detail: [?v.libelle, 'sur ${v.noteSur}'].join(' · '),
                            etat: etatDeLEvaluation(t, v, c),
                            geste: () =>
                                Navigator.of(context)
                                    .push(MaterialPageRoute<void>(builder: (_) => PageNotes(t, v))),
                          ),
                      ]),
                    ],
                    if (x.closes != null) ...[
                      const SizedBox(height: 16),
                      Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Padding(
                            padding: const EdgeInsets.only(top: 2),
                            child: Icon(LucideIcons.lock, size: 16, color: c.doux),
                          ),
                          const SizedBox(width: 7),
                          Expanded(
                            child: Text(
                              insecable(x.closes!),
                              style: TextStyle(fontSize: 15, height: 1.4, color: c.doux),
                            ),
                          ),
                        ],
                      ),
                    ],
                  ],
                ],
              ),
            ),
          ),
        ),
      );
    },
  );
}
