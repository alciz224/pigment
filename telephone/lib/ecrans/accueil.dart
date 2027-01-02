import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import '../composants.dart';
import '../modele.dart';
import '../notes.dart';
import '../telephone.dart';
import '../theme.dart';
import 'connexion.dart';
import 'ecoles.dart';
import 'envois.dart';
import 'feuille.dart';
import 'notes.dart';
import 'saisie.dart';

/// Aujourd'hui : les classes à appeler, les cours à noter, et où en est l'école (à portée ou non).
class Accueil extends StatefulWidget {
  const Accueil(this.t, {super.key});
  final Telephone t;

  @override
  State<Accueil> createState() => _AccueilState();
}

class _AccueilState extends State<Accueil> {
  Telephone get t => widget.t;
  bool _notes = false;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    final carnet = t.ecole?.carnet;
    // Une seule chose à faire : pas d'onglet à choisir.
    final lesDeux = carnet?.notes != null && carnet!.rien == null;
    final notes = lesDeux ? _notes : carnet?.notes != null;
    return Scaffold(
      appBar: AppBar(
        titleSpacing: 18,
        toolbarHeight: 64,
        title: TitreDeBarre(t.ecole?.nom ?? '', carnet?.personne),
        actions: [_Menu(t), const SizedBox(width: 6)],
      ),
      bottomNavigationBar: !lesDeux
          ? null
          : Container(
              decoration: BoxDecoration(
                border: Border(top: BorderSide(color: c.trait)),
              ),
              child: NavigationBar(
                selectedIndex: _notes ? 1 : 0,
                onDestinationSelected: (i) => setState(() => _notes = i == 1),
                destinations: const [
                  NavigationDestination(icon: Icon(LucideIcons.clipboardCheck), label: 'Appel'),
                  NavigationDestination(icon: Icon(LucideIcons.notebookPen), label: 'Notes'),
                ],
              ),
            ),
      body: SafeArea(
        child: RefreshIndicator(
          onRefresh: t.synchroniser,
          child: Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 640),
              child: ListView(
                key: ValueKey(notes),
                physics: const AlwaysScrollableScrollPhysics(),
                padding: const EdgeInsets.fromLTRB(16, 16, 16, 28),
                children: [
                  for (final b in _bandeaux(context)) ...[b, const SizedBox(height: 12)],
                  if (notes) ...lesCours(context, t, carnet!) else ..._jour(context, carnet),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// Seulement ce qui demande quelque chose à la personne.
  List<Widget> _bandeaux(BuildContext context) {
    final e = t.ecole;
    final n = t.enAttente;
    void envois() => Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => Envois(t)));
    return [
      if (t.conseil != null) Bandeau(Ton.attention, t.conseil!, icone: LucideIcons.clockAlert),
      if (e != null && e.jeton == null)
        Bandeau(
          Ton.attention,
          n == 0
              ? "L'école demande de vous reconnaître. Vos classes restent là."
              : "L'école demande de vous reconnaître. Rien n'est perdu : vos envois partiront ensuite.",
          icone: LucideIcons.userCheck,
          action: 'Entrer de nouveau',
          geste: () =>
              Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => Connexion(t, retour: true))),
        )
      else if (t.reseau case Reseau.autreEcole || Reseau.refus when t.refus != null)
        Bandeau(Ton.attention, t.refus!)
      else if (n > 0 && t.reseau == Reseau.horsDePortee)
        Bandeau(
          Ton.info,
          n == 1
              ? "Un envoi attend le réseau de l'école. Il partira tout seul, l'application ouverte."
              : "$n envois attendent le réseau de l'école. Ils partiront tout seuls, l'application ouverte.",
          icone: LucideIcons.cloudOff,
        ),
      if (t.aVoir > 0)
        Bandeau(
          Ton.alerte,
          switch (t.envois.where((x) => x.aVoir).toList()) {
            [Envoi(etat: Envoi.refuse)] => "L'école n'a pas pris un de vos envois.",
            [_] => "L'école n'a pas pris toutes les notes d'un de vos envois.",
            _ => "L'école n'a pas pris ${t.aVoir} de vos envois en entier.",
          },
          action: 'Voir pourquoi',
          geste: envois,
        ),
      for (final b in t.brouillons)
        Bandeau(
          Ton.attention,
          'Notes commencées et pas enregistrées : ${b.fiche.titre}, ${b.fiche.type.toLowerCase()} du '
          '${dateCourte(b.fiche.date)}, ${b.fiche.periode}.',
          icone: LucideIcons.pencil,
          action: 'Reprendre',
          geste: () =>
              Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => PageNotes(t, b.fiche))),
        ),
      if (t.refusInstaller != null) Bandeau(Ton.attention, t.refusInstaller!),
      if (t.avancement case final a?)
        Bandeau(
          Ton.info,
          'Nouvelle version : ${(a * 100).round()} % reçus. Garder cette page ouverte.',
          icone: LucideIcons.download,
        )
      else if (t.neuve case final m?)
        Bandeau(
          Ton.info,
          t.aConfirmer
              ? "Android demande de confirmer. L'application se ferme ensuite : la rouvrir."
              : m.phrase,
          icone: LucideIcons.download,
          action: t.aConfirmer ? 'Recommencer' : 'Mettre à jour',
          geste: t.mettreAJour,
        ),
    ];
  }

  List<Widget> _jour(BuildContext context, Carnet? carnet) {
    final c = Couleurs.de(context);
    if (carnet == null) {
      return [
        if (t.reseau == Reseau.enCours || t.reseau == Reseau.jamais)
          const Padding(
            padding: EdgeInsets.symmetric(vertical: 60),
            child: Center(child: CircularProgressIndicator()),
          )
        else
          Vide(
            LucideIcons.cloudOff,
            "Vos classes ne sont pas encore sur ce téléphone. Se mettre sur le Wi-Fi de l'école, puis "
            'réessayer.',
            action: 'Réessayer',
            geste: t.synchroniser,
          ),
      ];
    }
    if (carnet.rien != null) return [Vide(LucideIcons.clipboardX, carnet.rien!)];
    final maintenant = t.maintenant().toUtc();
    final jour = carnet.jour(maintenant);
    if (jour == null) {
      return [
        Vide(
          LucideIcons.calendarX,
          "Ce téléphone n'a pas les classes d'aujourd'hui. Vérifier sa date, ou se mettre sur le Wi-Fi "
          "de l'école pour les recevoir.",
          action: 'Réessayer',
          geste: t.synchroniser,
        ),
      ];
    }
    return [
      Semantics(
        header: true,
        child: Text(
          jour.titre[0].toUpperCase() + jour.titre.substring(1),
          style: const TextStyle(fontSize: 22, height: 1.3, fontWeight: FontWeight.w700),
        ),
      ),
      const SizedBox(height: 2),
      Fraicheur(t, carnet),
      const SizedBox(height: 14),
      if (jour.rien != null) Vide(LucideIcons.calendarOff, jour.rien!),
      for (final g in jour.groupes) ...[
        if (g.titre != null)
          Padding(
            padding: const EdgeInsets.only(top: 8, bottom: 10),
            child: Semantics(
              header: true,
              child: Text(
                g.titre!,
                style: TextStyle(fontSize: 15, fontWeight: FontWeight.w600, color: c.doux),
              ),
            ),
          ),
        for (final f in g.feuilles) ...[
          _Classe(t, carnet, jour.date, f, maintenant),
          const SizedBox(height: 10),
        ],
      ],
    ];
  }
}

/// « Reçu de l'école aujourd'hui à 08:12 » : de quand datent les noms affichés.
class Fraicheur extends StatelessWidget {
  const Fraicheur(this.t, this.carnet, {super.key});
  final Telephone t;
  final Carnet carnet;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    final (icone, texte) = switch (t.reseau) {
      Reseau.enCours => (LucideIcons.refreshCw, "Échange avec l'école…"),
      // Un envoi qui attend a déjà son bandeau : ne pas le dire deux fois.
      Reseau.horsDePortee when t.enAttente == 0 => (
        LucideIcons.cloudOff,
        "École hors de portée. Classes reçues ${quand(carnet.prepareLe, t.maintenant())}.",
      ),
      _ => (LucideIcons.cloudDownload, 'Classes reçues ${quand(carnet.prepareLe, t.maintenant())}.'),
    };
    return Row(
      children: [
        Icon(icone, size: 16, color: c.doux),
        const SizedBox(width: 7),
        Expanded(
          child: Text(texte, style: TextStyle(fontSize: 14, height: 1.4, color: c.doux)),
        ),
      ],
    );
  }
}

/// « aujourd'hui à 08:12 », « hier à 17:40 », « le 28/12 à 07:55 ».
String quand(DateTime t, DateTime maintenant) {
  final (u, m) = (t.toUtc(), maintenant.toUtc());
  String deux(int n) => '$n'.padLeft(2, '0');
  final ecart = DateTime.utc(m.year, m.month, m.day).difference(DateTime.utc(u.year, u.month, u.day));
  final jour = switch (ecart.inDays) {
    0 => "aujourd'hui",
    1 => 'hier',
    _ => 'le ${deux(u.day)}/${deux(u.month)}',
  };
  return '$jour à ${deux(u.hour)}:${deux(u.minute)}';
}

class _Classe extends StatelessWidget {
  const _Classe(this.t, this.carnet, this.jour, this.feuille, this.maintenant);
  final Telephone t;
  final Carnet carnet;
  final String jour;
  final Feuille feuille;
  final DateTime maintenant;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    final m = feuille.maintenant(maintenant, t.fait);
    final classe = carnet.classes[feuille.classe];
    if (classe == null) return const SizedBox.shrink();
    return Semantics(
      button: true,
      child: Carte(
        geste: () =>
            Navigator.of(context)
                .push(MaterialPageRoute<void>(builder: (_) => PageFeuille(t, jour, feuille, classe, m.cle))),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(16, 14, 12, 14),
          child: Row(
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(classe.nom, style: const TextStyle(fontSize: 18, fontWeight: FontWeight.w700)),
                    if (feuille.matiere != null || feuille.heures != null)
                      Padding(
                        padding: const EdgeInsets.only(top: 2),
                        child: Text(
                          [?feuille.matiere, ?feuille.heures].join(' · '),
                          style: TextStyle(fontSize: 15, color: c.doux),
                        ),
                      ),
                    for (final x in feuille.commences(maintenant)) ...[
                      const SizedBox(height: 8),
                      EtatDuMoment(t, x),
                    ],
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

/// Où en est l'appel d'un moment.
class EtatDuMoment extends StatelessWidget {
  const EtatDuMoment(this.t, this.m, {super.key});
  final Telephone t;
  final Moment m;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    final x = t.envoiDe(m);
    final (icone, encre, texte) = switch (x?.etat) {
      Envoi.refuse => (LucideIcons.circleAlert, c.alerte, "${m.nom} : refusé par l'école"),
      Envoi.attente => (LucideIcons.cloudUpload, c.info, '${m.nom} : fait à ${heure(x!.faitLe)}, à envoyer'),
      Envoi.envoye => (LucideIcons.circleCheck, c.succes, '${m.nom} : fait à ${heure(x!.faitLe)}'),
      _ when m.ferme != null => (LucideIcons.lock, c.doux, '${m.nom} : pas de cours'),
      _ when m.fait != null => (LucideIcons.circleCheck, c.succes, '${m.nom} : ${_enPhrase(m.fait!)}'),
      _ when m.facultatif => (LucideIcons.clock, c.doux, '${m.nom} : facultatif'),
      _ => (LucideIcons.clock, c.attention, '${m.nom} : appel à faire'),
    };
    return Etat(icone, encre, texte);
  }

  /// « Fait par… » devient « fait par… » au milieu d'une phrase.
  static String _enPhrase(String s) => s[0].toLowerCase() + s.substring(1);
}

String heure(DateTime t) {
  final u = t.toUtc();
  return '${'${u.hour}'.padLeft(2, '0')}:${'${u.minute}'.padLeft(2, '0')}';
}

class _Menu extends StatelessWidget {
  const _Menu(this.t);
  final Telephone t;

  @override
  Widget build(BuildContext context) => PopupMenuButton<void Function()>(
    tooltip: 'Menu',
    icon: const Icon(LucideIcons.ellipsisVertical, size: 22),
    onSelected: (f) => f(),
    itemBuilder: (_) => [
      _choix(
        LucideIcons.send,
        'Mes envois',
        () => Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => Envois(t))),
      ),
      _choix(
        LucideIcons.school,
        'Écoles',
        () => Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => Ecoles(t))),
      ),
      _choix(LucideIcons.logOut, 'Sortir', () => _sortir(context)),
    ],
  );

  PopupMenuItem<void Function()> _choix(IconData icone, String texte, void Function() geste) => PopupMenuItem(
    value: geste,
    height: 50,
    child: Row(
      children: [
        Icon(icone, size: 20),
        const SizedBox(width: 14),
        Text(texte, style: const TextStyle(fontSize: 16)),
      ],
    ),
  );

  Future<void> _sortir(BuildContext context) async {
    final n = t.enAttente;
    final commencees = t.brouillons.isNotEmpty;
    if (n > 0 || commencees) {
      final oui = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(switch (n) {
            0 => 'Des notes ne sont pas enregistrées',
            1 => "Un envoi n'est pas parti",
            _ => '$n envois ne sont pas partis',
          }),
          content: Text(
            n == 0
                ? 'Elles restent sur ce téléphone : vous les reprendrez en entrant de nouveau.'
                : n == 1
                ? 'Il reste sur ce téléphone et partira quand vous entrerez de nouveau.'
                : 'Ils restent sur ce téléphone et partiront quand vous entrerez de nouveau.',
          ),
          actions: [
            TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('Rester')),
            TextButton(onPressed: () => Navigator.pop(context, true), child: const Text('Sortir quand même')),
          ],
        ),
      );
      if (oui != true) return;
    }
    await t.sortir();
  }
}
