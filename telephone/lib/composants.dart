/// Ce qui se répète d'un écran à l'autre.
library;

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'serveur.dart';
import 'theme.dart';

/// La phrase à montrer pour ce qui n'a pas marché.
String phrase(Object e) => switch (e) {
  Refus(:final message) => message,
  HorsDePortee() => HorsDePortee.message,
  _ => "Quelque chose n'a pas marché sur ce téléphone. Réessayer.",
};

enum Ton { info, succes, attention, alerte }

/// Jamais « : » ni « » » seuls au début d'une ligne : l'écran est étroit.
String insecable(String s) =>
    s.replaceAllMapped(RegExp(' ([:;!?»])'), (m) => '\u00a0${m[1]}').replaceAll('« ', '«\u00a0');

extension Mots on String {
  String? get nonVide => isEmpty ? null : this;

  /// Au début d'une phrase.
  String get enTete => isEmpty ? this : this[0].toUpperCase() + substring(1);
}

/// Une phrase qui compte, avec sa couleur, son icône, et au plus un geste.
class Bandeau extends StatelessWidget {
  const Bandeau(this.ton, this.texte, {super.key, this.icone, this.action, this.geste});
  final Ton ton;
  final String texte;
  final IconData? icone;
  final String? action;
  final VoidCallback? geste;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    final (fond, trait, encre, parDefaut) = switch (ton) {
      Ton.info => (c.infoClair, c.infoTrait, c.info, LucideIcons.info),
      Ton.succes => (c.succesClair, c.succesTrait, c.succes, LucideIcons.circleCheck),
      Ton.attention => (c.attentionClair, c.attentionTrait, c.attention, LucideIcons.triangleAlert),
      Ton.alerte => (c.alerteClair, c.alerteTrait, c.alerte, LucideIcons.circleAlert),
    };
    return Semantics(
      liveRegion: true,
      child: Container(
        decoration: BoxDecoration(
          color: fond,
          borderRadius: rayon,
          border: Border.all(color: trait),
        ),
        padding: const EdgeInsets.fromLTRB(14, 12, 14, 12),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Icon(icone ?? parDefaut, size: 20, color: encre),
            const SizedBox(width: 10),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    insecable(texte),
                    style: TextStyle(fontSize: 15, height: 1.4, color: ton == Ton.alerte ? encre : c.texte),
                  ),
                  if (action != null)
                    TextButton(
                      onPressed: geste,
                      style: TextButton.styleFrom(padding: EdgeInsets.zero, alignment: Alignment.centerLeft),
                      child: Text(action!),
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// Un champ : son étiquette au-dessus, son icône dedans, et l'œil pour un mot de passe.
class Champ extends StatefulWidget {
  const Champ({
    super.key,
    required this.etiquette,
    required this.icone,
    required this.valeur,
    this.secret = false,
    this.exemple,
    this.clavier,
    this.remplissage,
    this.majuscules = TextCapitalization.none,
    this.action = TextInputAction.next,
    this.fini,
  });
  final String etiquette;
  final IconData icone;
  final TextEditingController valeur;
  final bool secret;
  final String? exemple;
  final TextInputType? clavier;
  final Iterable<String>? remplissage;
  final TextCapitalization majuscules;
  final TextInputAction action;
  final VoidCallback? fini;

  @override
  State<Champ> createState() => _ChampState();
}

class _ChampState extends State<Champ> {
  bool _vu = false;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        ExcludeSemantics(
          child: Text(widget.etiquette, style: const TextStyle(fontSize: 15, fontWeight: FontWeight.w600)),
        ),
        const SizedBox(height: 6),
        Semantics(
          label: widget.etiquette,
          child: TextField(
            controller: widget.valeur,
            obscureText: widget.secret && !_vu,
            autocorrect: false,
            enableSuggestions: false,
            keyboardType: widget.clavier,
            textCapitalization: widget.majuscules,
            textInputAction: widget.action,
            autofillHints: widget.remplissage,
            onSubmitted: widget.fini == null ? null : (_) => widget.fini!(),
            style: TextStyle(fontSize: 17, color: c.texte),
            decoration: InputDecoration(
              hintText: widget.exemple,
              hintStyle: TextStyle(color: c.doux),
              prefixIcon: Icon(widget.icone, size: 20),
              suffixIcon: widget.secret
                  ? IconButton(
                      tooltip: _vu ? 'Cacher le mot de passe' : 'Voir le mot de passe',
                      onPressed: () => setState(() => _vu = !_vu),
                      icon: Icon(_vu ? LucideIcons.eyeOff : LucideIcons.eye, size: 20),
                    )
                  : null,
            ),
          ),
        ),
      ],
    );
  }
}

/// Une page avant d'entrer, ou un formulaire : une colonne étroite, qui défile sous le clavier.
class PageFormulaire extends StatelessWidget {
  const PageFormulaire({super.key, this.barre, required this.enfants});
  final PreferredSizeWidget? barre;
  final List<Widget> enfants;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    return Scaffold(
      backgroundColor: c.surface,
      appBar: barre,
      body: SafeArea(
        child: Align(
          alignment: Alignment.topCenter,
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 480),
            child: ListView(
              padding: EdgeInsets.fromLTRB(20, barre == null ? 28 : 20, 20, 28),
              children: [
                if (barre == null) ...const [_Marque(), SizedBox(height: 26)],
                for (final (i, e) in enfants.indexed) ...[if (i > 0) const SizedBox(height: 16), e],
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Avant d'entrer, l'application dit qui elle est, comme le bureau et le portail.
class _Marque extends StatelessWidget {
  const _Marque();

  @override
  Widget build(BuildContext context) => Row(
    children: [
      Image.asset('images/pigment.png', width: 44, height: 44, excludeFromSemantics: true),
      const SizedBox(width: 12),
      const Text('Pigment', style: TextStyle(fontSize: 18, fontWeight: FontWeight.w700)),
    ],
  );
}

/// Le titre d'une page et la phrase qui l'explique.
class Titre extends StatelessWidget {
  const Titre(this.texte, {super.key, this.aide});
  final String texte;
  final String? aide;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Semantics(
          header: true,
          child: Text(texte, style: const TextStyle(fontSize: 25, height: 1.25, fontWeight: FontWeight.w700)),
        ),
        if (aide != null) ...[
          const SizedBox(height: 6),
          Text(insecable(aide!), style: TextStyle(fontSize: 16, height: 1.45, color: c.doux)),
        ],
      ],
    );
  }
}

/// Le bouton principal : il dit « Un instant… » pendant l'attente et ne part qu'une fois.
class Principal extends StatelessWidget {
  const Principal(this.texte, {super.key, required this.attente, this.icone, this.geste});
  final String texte;
  final bool attente;
  final IconData? icone;
  final VoidCallback? geste;

  @override
  Widget build(BuildContext context) => FilledButton(
    onPressed: attente ? null : geste,
    child: Row(
      mainAxisAlignment: MainAxisAlignment.center,
      children: [
        if (icone != null) ...[Icon(icone, size: 20), const SizedBox(width: 10)],
        Flexible(child: Text(attente ? 'Un instant…' : texte, textAlign: TextAlign.center)),
      ],
    ),
  );
}

/// Une ligne sur laquelle on appuie : icône, titre, précision.
class Ligne extends StatelessWidget {
  const Ligne({
    super.key,
    required this.icone,
    required this.titre,
    this.detail,
    this.bout,
    this.geste,
    this.couleur,
  });
  final IconData icone;
  final String titre;
  final String? detail;
  final Widget? bout;
  final VoidCallback? geste;
  final Color? couleur;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    return Material(
      color: c.surface,
      shape: RoundedRectangleBorder(
        borderRadius: rayonGrand,
        side: BorderSide(color: c.trait),
      ),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: geste,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 60),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
            child: Row(
              children: [
                Icon(icone, size: 21, color: couleur ?? c.lien),
                const SizedBox(width: 14),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        titre,
                        style: TextStyle(fontSize: 16, fontWeight: FontWeight.w600, color: couleur),
                      ),
                      if (detail != null)
                        Padding(
                          padding: const EdgeInsets.only(top: 2),
                          child: Text(detail!, style: TextStyle(fontSize: 14, height: 1.35, color: c.doux)),
                        ),
                    ],
                  ),
                ),
                if (bout != null) ...[const SizedBox(width: 10), bout!],
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Où en est une chose, en une ligne : sa couleur et son icône disent la même chose.
class Etat extends StatelessWidget {
  const Etat(this.icone, this.encre, this.texte, {super.key});
  final IconData icone;
  final Color encre;
  final String texte;

  @override
  Widget build(BuildContext context) => Row(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Padding(
        padding: const EdgeInsets.only(top: 2),
        child: Icon(icone, size: 16, color: encre),
      ),
      const SizedBox(width: 7),
      Expanded(
        child: Text(
          insecable(texte),
          style: TextStyle(fontSize: 15, height: 1.35, fontWeight: FontWeight.w600, color: encre),
        ),
      ),
    ],
  );
}

/// Un fond blanc bordé : ce qui va ensemble.
class Carte extends StatelessWidget {
  const Carte({super.key, required this.child, this.geste});
  final Widget child;
  final VoidCallback? geste;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    return Material(
      color: c.surface,
      shape: RoundedRectangleBorder(
        borderRadius: rayonGrand,
        side: BorderSide(color: c.trait),
      ),
      clipBehavior: Clip.antiAlias,
      child: geste == null ? child : InkWell(onTap: geste, child: child),
    );
  }
}

/// Le titre d'une barre : où l'on est, et la précision en dessous.
class TitreDeBarre extends StatelessWidget {
  const TitreDeBarre(this.titre, this.detail, {super.key});
  final String titre;
  final String? detail;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(
        titre,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: const TextStyle(fontSize: 18, fontWeight: FontWeight.w700),
      ),
      if (detail != null)
        Text(
          detail!,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(fontSize: 14, fontWeight: FontWeight.w400, color: Couleurs.de(context).doux),
        ),
    ],
  );
}

/// Un choix : plein de sa couleur quand il est pris.
class Choix extends StatelessWidget {
  const Choix(
    this.nom, {
    super.key,
    this.qui,
    required this.choisi,
    required this.couleurs,
    required this.geste,
    this.marge = 4,
  });
  final String nom;

  /// De chaque côté du nom : étroite dans une liste d'élèves, large ailleurs.
  final double marge;

  /// L'élève dont on parle, pour qui écoute l'écran.
  final String? qui;
  final bool choisi;
  final (Color fond, Color trait, Color encre) couleurs;
  final VoidCallback geste;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    final (fond, trait, encre) = choisi ? couleurs : (c.surface, c.trait, c.doux);
    return Semantics(
      button: true,
      selected: choisi,
      label: [nom, ?qui].join(', '),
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
            padding: EdgeInsets.symmetric(horizontal: marge, vertical: 6),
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

/// Une page vide : ce qu'il faut savoir, et le geste qui aide.
class Vide extends StatelessWidget {
  const Vide(this.icone, this.texte, {super.key, this.action, this.geste});
  final IconData icone;
  final String texte;
  final String? action;
  final VoidCallback? geste;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 36, horizontal: 12),
      child: Column(
        children: [
          Icon(icone, size: 38, color: c.doux),
          const SizedBox(height: 14),
          Text(
            insecable(texte),
            textAlign: TextAlign.center,
            style: TextStyle(fontSize: 16, height: 1.45, color: c.texte),
          ),
          if (action != null) ...[
            const SizedBox(height: 8),
            TextButton(onPressed: geste, child: Text(action!)),
          ],
        ],
      ),
    );
  }
}
