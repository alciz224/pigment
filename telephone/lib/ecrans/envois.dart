import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import '../composants.dart';
import '../modele.dart';
import '../notes.dart';
import '../telephone.dart';
import '../theme.dart';
import 'accueil.dart';
import 'notes.dart';
import 'saisie.dart';

/// Ce qui a été enregistré sur ce téléphone : parti, en attente, ou refusé avec sa raison.
class Envois extends StatelessWidget {
  const Envois(this.t, {super.key});
  final Telephone t;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: t,
    builder: (context, _) {
      final liste = t.envois;
      return Scaffold(
        appBar: AppBar(title: const Text('Mes envois')),
        body: SafeArea(
          child: Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 640),
              child: liste.isEmpty
                  ? ListView(
                      children: const [
                        Vide(
                          LucideIcons.send,
                          'Les appels et les notes enregistrés sur ce téléphone paraîtront ici.',
                        ),
                      ],
                    )
                  : ListView.separated(
                      padding: const EdgeInsets.fromLTRB(16, 16, 16, 28),
                      itemCount: liste.length,
                      separatorBuilder: (_, _) => const SizedBox(height: 10),
                      itemBuilder: (_, i) => _UnEnvoi(t, liste[i]),
                    ),
            ),
          ),
        ),
      );
    },
  );
}

class _UnEnvoi extends StatelessWidget {
  const _UnEnvoi(this.t, this.x);
  final Telephone t;
  final Envoi x;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    final v = x is EnvoiNotes ? (x as EnvoiNotes).evaluation : null;
    final conflits = x is EnvoiNotes && x.etat == Envoi.conflit
        ? (x as EnvoiNotes).conflits
        : const <Conflit>[];
    final (icone, encre, etat) = switch (x.etat) {
      Envoi.envoye => (LucideIcons.circleCheck, c.succes, x.message ?? "Reçu par l'école"),
      Envoi.conflit => (
        LucideIcons.scale,
        c.attention,
        conflits.length == 1
            ? "Une note avait changé à l'école entre-temps : la direction choisit."
            : "${conflits.length} notes avaient changé à l'école entre-temps : la direction choisit.",
      ),
      Envoi.refuse => (LucideIcons.circleAlert, c.alerte, x.message ?? "L'école ne l'a pas pris."),
      _ => (LucideIcons.cloudUpload, c.info, "En attente du réseau de l'école"),
    };
    return Container(
      decoration: BoxDecoration(
        color: c.surface,
        borderRadius: rayonGrand,
        border: Border.all(color: c.trait),
      ),
      padding: const EdgeInsets.fromLTRB(16, 14, 16, 14),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(x.titre, style: const TextStyle(fontSize: 16, fontWeight: FontWeight.w600)),
          const SizedBox(height: 2),
          Text(
            v == null
                ? 'Appel fait ${quand(x.faitLe, t.maintenant())}'
                : '${ditEvaluation(v)} · ${v.periode}\n'
                      '${_combien((x as EnvoiNotes).nombre)} ${quand(x.faitLe, t.maintenant())}',
            style: TextStyle(fontSize: 14, height: 1.35, color: c.doux),
          ),
          const SizedBox(height: 8),
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Padding(
                padding: const EdgeInsets.only(top: 2),
                child: Icon(icone, size: 17, color: encre),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: Text(etat, style: TextStyle(fontSize: 15, height: 1.35, color: encre)),
              ),
            ],
          ),
          for (final l in x.lignes)
            Padding(
              padding: const EdgeInsets.only(top: 6, left: 25),
              child: Text(l, style: TextStyle(fontSize: 14, height: 1.35, color: c.attention)),
            ),
          for (final k in conflits)
            Padding(
              padding: const EdgeInsets.only(top: 6, left: 25),
              child: Text(
                insecable('${t.notes?.nomDe(k.inscription) ?? 'Un élève'} : ${ditConflit(k)}.'),
                style: TextStyle(fontSize: 14, height: 1.35, color: c.texte),
              ),
            ),
          if (x.aVoir)
            Align(
              alignment: Alignment.centerRight,
              child: Wrap(
                alignment: WrapAlignment.end,
                spacing: 6,
                children: [
                  TextButton(
                    onPressed: () async {
                      if (await _oublier(context)) await t.retirer(x);
                    },
                    child: const Text("J'ai vu, retirer"),
                  ),
                  if (v != null)
                    TextButton(
                      onPressed: () =>
                          Navigator.of(context)
                              .push(MaterialPageRoute<void>(builder: (_) => PageNotes(t, v))),
                      child: const Text('Reprendre'),
                    ),
                ],
              ),
            ),
        ],
      ),
    );
  }

  /// Des notes tapées que l'école n'a pas ne se jettent pas d'un seul doigt.
  Future<bool> _oublier(BuildContext context) async {
    final n = switch (x) {
      EnvoiNotes(etat: Envoi.refuse, :final saisies) => saisies.length,
      _ => 0,
    };
    if (n == 0) return true;
    final oui = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(n == 1 ? 'Oublier cette note ?' : 'Oublier ces $n notes ?'),
        content: Text(
          n == 1
              ? "L'école ne l'a pas. « Reprendre » permet de la renvoyer."
              : "L'école ne les a pas. « Reprendre » permet de les renvoyer.",
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, true), child: const Text('Oublier')),
          TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('Garder')),
        ],
      ),
    );
    return oui ?? false;
  }

  /// « 12 notes enregistrées », ou l'évaluation seule.
  static String _combien(int n) => switch (n) {
    0 => 'Évaluation enregistrée',
    1 => '1 note enregistrée',
    _ => '$n notes enregistrées',
  };
}
