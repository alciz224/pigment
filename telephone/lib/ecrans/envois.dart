import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import '../composants.dart';
import '../modele.dart';
import '../telephone.dart';
import '../theme.dart';
import 'accueil.dart';

/// Les appels faits sur ce téléphone : partis, en attente, ou refusés avec leur raison.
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
                        Vide(LucideIcons.send, 'Les appels faits sur ce téléphone paraîtront ici.'),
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
    final (icone, encre, etat) = switch (x.etat) {
      Envoi.envoye => (LucideIcons.circleCheck, c.succes, "Reçu par l'école"),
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
            'Appel fait ${quand(x.faitLe, t.maintenant())}',
            style: TextStyle(fontSize: 14, color: c.doux),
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
          if (x.etat == Envoi.refuse)
            Align(
              alignment: Alignment.centerRight,
              child: TextButton(onPressed: () => t.retirer(x), child: const Text("J'ai vu, retirer")),
            ),
        ],
      ),
    );
  }
}
