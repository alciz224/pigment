import 'dart:async';

import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import '../composants.dart';
import '../modele.dart';
import '../notes.dart';
import '../telephone.dart';
import '../theme.dart';
import 'creation.dart';

/// La feuille de notes : on tape, « suivant » passe à l'élève d'après, « Absent » en un geste. Ce
/// qui est tapé se garde à mesure : un téléphone qui s'éteint ne perd pas une classe de copies.
class PageNotes extends StatefulWidget {
  const PageNotes(this.t, this.fiche, {super.key, this.demande});
  final Telephone t;
  final Evaluation fiche;

  /// De quoi créer l'évaluation, quand elle sort du formulaire.
  final Json? demande;

  @override
  State<PageNotes> createState() => _PageNotesState();
}

class _PageNotesState extends State<PageNotes> with WidgetsBindingObserver {
  Telephone get t => widget.t;

  /// Telle que l'école la donne, ou telle que la personne vient de la décrire.
  late Evaluation _fiche;

  /// L'évaluation n'est pas encore partie : elle se corrige, et part avec les notes.
  Json? _demande;
  bool _aCreer = false;
  Map<String, Touche> _touches = {};
  Map<String, Note> _sues = {};

  /// Les notes que la direction doit choisir, lues au même instant que [_sues] : la phrase et la note
  /// d'une ligne changent ensemble, même si l'écran se dessine plus tard (E-315).
  Map<String, Conflit> _conflits = {};
  final _champs = <String, TextEditingController>{};
  final _foyers = <String, FocusNode>{};

  /// Un envoi refusé, repris ici : sa raison reste en haut.
  String? _refus;
  List<String> _pasPrises = const [];
  Timer? _bientot;
  bool _attente = false;

  /// Elle a voulu enregistrer avec une note mal écrite : la barre dit laquelle.
  bool _fautif = false;

  /// La personne a dit quelque chose depuis qu'elle est entrée ici.
  late bool _tape = widget.demande != null;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _fiche = widget.fiche;
    final b = t.brouillon(_fiche.id);
    final envois = t.envoisNotes(_fiche.id).toList();
    final refuse = envois.where((x) => x.etat == Envoi.refuse).lastOrNull;
    final aCorriger = envois
        .where((x) => x.aCreer && (x.etat == Envoi.refuse || (x.etat == Envoi.attente && !x.tente)))
        .lastOrNull;
    _refus = refuse?.message;
    _pasPrises = [for (final x in envois) ...x.lignes];
    if (t.notes?.evaluation(_fiche.id) == null) {
      _demande = widget.demande ?? b?.demande ?? aCorriger?.demande;
      _aCreer = widget.demande != null || b?.demande != null || refuse?.aCreer == true;
      _fiche = widget.demande != null ? widget.fiche : b?.fiche ?? aCorriger?.evaluation ?? _fiche;
    }
    _touches = {
      for (final MapEntry(key: i, value: n) in (refuse?.saisies ?? const <String, Note>{}).entries)
        i: Touche(n.statut, n.valeur == null ? '' : nombre(n.valeur!), Note('', null, n.version)),
      ...?b?.touches,
    };
    _relire();
    t.addListener(_change);
    // « Notes enregistrées » d'avant ne reste pas sur le bouton de cette feuille.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) ScaffoldMessenger.of(context).clearSnackBars();
    });
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    t.removeListener(_change);
    _bientot?.cancel();
    for (final x in _champs.values) {
      x.dispose();
    }
    for (final x in _foyers.values) {
      x.dispose();
    }
    super.dispose();
  }

  /// Le téléphone passe derrière, ou s'éteint : ce qui est tapé se garde tout de suite.
  @override
  void didChangeAppLifecycleState(AppLifecycleState etat) {
    if (etat == AppLifecycleState.paused && _bientot?.isActive == true) _garder();
  }

  void _change() {
    if (mounted) setState(_relire);
  }

  /// Le carnet a pu être relu pendant la saisie : ce qui n'est pas touché suit l'école, ce qui est
  /// tapé reste.
  void _relire() {
    final a = t.notes?.evaluation(_fiche.id);
    _fiche = a ?? _fiche;
    // Partie pendant que la feuille est ouverte : elle ne se crée pas deux fois.
    if (a != null || t.dejaPartie(_fiche.id)) {
      _demande = null;
      _aCreer = false;
    }
    _sues = t.notesSues(_fiche);
    _conflits = {for (final e in _eleves) e.inscription: ?t.conflitDe(_fiche.id, e.inscription)};
    for (final e in _eleves) {
      if (_touches.containsKey(e.inscription)) continue;
      final texte = _note(e).valeur == null ? '' : nombre(_note(e).valeur!);
      final champ = _champ(e);
      if (champ.text != texte) champ.text = texte;
    }
  }

  // --- Les élèves --------------------------------------------------------------------------------

  /// Ceux qui étaient dans la classe ce jour-là, et ceux qui ont déjà une note.
  List<EleveNote> get _eleves => [
    for (final e in t.notes?.classes[_fiche.classe]?.eleves ?? const <EleveNote>[])
      if (e.dansLaClasse(_fiche.date) || _sues.containsKey(e.inscription)) e,
  ];

  Note _note(EleveNote e) => _sues[e.inscription] ?? Note.rien;
  String _statut(EleveNote e) => _touches[e.inscription]?.statut ?? _note(e).statut;

  TextEditingController _champ(EleveNote e) => _champs.putIfAbsent(
    e.inscription,
    () => TextEditingController(text: _touches[e.inscription]?.texte ?? ''),
  );

  FocusNode _foyer(EleveNote e) => _foyers.putIfAbsent(e.inscription, () {
    final f = FocusNode();
    // Arriver sur une note la prend en entier : taper la remplace.
    f.addListener(() {
      if (!mounted) return;
      final champ = _champ(e);
      if (f.hasFocus) champ.selection = TextSelection(baseOffset: 0, extentOffset: champ.text.length);
      setState(() {});
    });
    return f;
  });

  /// Une note qu'on ne peut pas lire, ou trop grande : elle se voit avant d'enregistrer.
  String? _faute(EleveNote e) {
    final x = _touches[e.inscription];
    if (x == null || x.statut != Note.notee) return null;
    final v = centiemes(x.texte);
    if (v != null && v <= (centiemes(_fiche.noteSur) ?? 0)) return null;
    return 'Une note entre 0 et ${_fiche.noteSur}';
  }

  void _dire(EleveNote e, String statut, String texte) {
    setState(() {
      _tape = true;
      _touches = {..._touches, e.inscription: Touche(statut, texte, _touches[e.inscription]?.vu ?? _note(e))};
    });
    _bientot?.cancel();
    _bientot = Timer(const Duration(milliseconds: 700), _garder);
  }

  void _taper(EleveNote e, String texte) =>
      _dire(e, texte.trim().isEmpty ? Note.non : Note.notee, texte.trim());

  /// Appuyer dit « absent » ; appuyer de nouveau l'enlève.
  void _basculer(EleveNote e, String statut) {
    _champ(e).clear();
    _dire(e, _statut(e) == statut ? Note.non : statut, '');
  }

  // --- Garder, enregistrer, quitter ----------------------------------------------------------------

  Future<void> _garder() {
    _bientot?.cancel();
    return t.garderBrouillon(_fiche, _aCreer ? _demande : null, _touches);
  }

  bool get _aEnregistrer => _aCreer || _touches.isNotEmpty;

  /// Ce qui change vraiment, avec la version que la personne avait sous les yeux.
  Map<String, Note> _saisies(List<EleveNote> eleves) => {
    for (final e in eleves)
      if (_touches[e.inscription] case final x?)
        if (Note(
              x.statut,
              x.statut == Note.notee ? centiemes(x.texte) : null,
              x.vu.pareille(_note(e)) ? _note(e).version : x.vu.version,
            )
            case final n when !n.pareille(_note(e)))
          e.inscription: n,
  };

  Future<void> _enregistrer() async {
    final messager = ScaffoldMessenger.of(context)..clearSnackBars();
    final eleves = _eleves.where((e) => !_conflits.containsKey(e.inscription)).toList();
    final fautes = eleves.where((e) => _faute(e) != null).toList();
    if (fautes.isNotEmpty) {
      _foyer(fautes.first).requestFocus();
      setState(() => _fautif = true);
      return;
    }
    setState(() => _attente = true);
    _bientot?.cancel();
    final navigateur = Navigator.of(context);
    final saisies = _saisies(eleves);
    try {
      if (saisies.isEmpty && !_aCreer) {
        await t.garderBrouillon(_fiche, null, null); // revenu à ce que l'école a déjà.
      } else {
        await t.enregistrerNotes(_fiche, _demande, saisies);
      }
      if (!mounted) return;
      setState(_fini);
      messager.showSnackBar(
        SnackBar(
          content: Text(
            saisies.isNotEmpty
                ? 'Notes enregistrées : ${_fiche.titre}.'
                : _demande != null
                ? 'Évaluation enregistrée : ${_fiche.titre}.'
                : "Rien n'a changé.",
          ),
        ),
      );
      navigateur.pop();
    } on Object catch (e) {
      if (!mounted) return;
      setState(() => _attente = false);
      messager.showSnackBar(SnackBar(content: Text(phrase(e))));
    }
  }

  void _fini() {
    _touches = {};
    _aCreer = false;
    _tape = false;
  }

  /// Partir maintenant perdrait quelque chose : ce qu'on vient de dire, ou des notes commencées que
  /// l'école n'accepterait plus.
  bool get _perdrait => _tape || (_fermee != null && _touches.isNotEmpty && t.brouillon(_fiche.id) != null);

  Future<bool> _quitter() async {
    final oui = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(
          _touches.isEmpty ? "Cette évaluation n'est pas enregistrée" : 'Ces notes ne sont pas enregistrées',
        ),
        content: Text(_touches.isEmpty ? 'Elle sera oubliée.' : 'Ce que vous avez tapé sera oublié.'),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, true), child: const Text('Oublier')),
          TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('Continuer')),
        ],
      ),
    );
    return oui ?? false;
  }

  Future<void> _modifier(Cours cours) async {
    final neuve = await Navigator.of(context).push(
      MaterialPageRoute<(Evaluation, Json)>(
        builder: (_) => PageCreation(
          t,
          cours,
          t.notes?.classes[cours.classe]?.nom ?? '',
          fiche: _fiche,
          demande: _demande,
        ),
      ),
    );
    if (neuve == null || !mounted) return;
    if (_demande == null) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(
          content: Text("Cette évaluation est déjà partie à l'école : elle se corrige au bureau."),
        ),
      );
      return;
    }
    // Déjà enregistrée, pas encore partie : la correction la remplace aussitôt, avant qu'elle parte.
    final attend = t.envoisNotes(_fiche.id).any((x) => x.etat == Envoi.attente);
    if (attend) await t.enregistrerNotes(neuve.$1, neuve.$2, const {});
    if (!mounted) return;
    setState(() {
      _fiche = neuve.$1;
      _demande = neuve.$2;
      _aCreer = !attend;
      _tape = _tape || !attend;
      _relire();
      // « Dispensé » ou « absent justifié » ne valent que pour le jour où le moteur les permet.
      _touches = {
        for (final e in _eleves)
          if (_touches[e.inscription] case final x?)
            if (!const {Note.justifie, Note.dispense}.contains(x.statut) ||
                e.permis(_fiche.matiere, _fiche.date).contains(x.statut))
              e.inscription: x,
      };
    });
    if (_touches.isNotEmpty) await _garder();
  }

  // --- La page -------------------------------------------------------------------------------------

  /// Pourquoi la feuille se lit seulement.
  String? get _fermee =>
      _fiche.fermee ??
      (_demande != null || t.evaluation(_fiche.id) != null
          ? null
          : "L'école ne vous donne plus cette évaluation : elle a été retirée, ou sa période est clôturée.");

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    final eleves = _eleves;
    final fermee = _fermee;
    final cours = _demande == null
        ? null
        : t.notes?.cours.where((x) => x.attribution == _demande!['attribution']).firstOrNull;
    // Avec le clavier, la barre se fait petite : la place est pour les noms.
    final clavier = MediaQuery.viewInsetsOf(context).bottom > 0 || MediaQuery.sizeOf(context).height < 480;
    return PopScope(
      canPop: !_perdrait,
      onPopInvokedWithResult: (parti, _) async {
        if (parti) return;
        final navigateur = Navigator.of(context);
        if (await _quitter() && mounted) {
          _bientot?.cancel();
          await t.garderBrouillon(_fiche, null, null);
          if (!mounted) return;
          setState(_fini);
          navigateur.pop();
        }
      },
      child: Scaffold(
        appBar: AppBar(
          titleSpacing: 0,
          toolbarHeight: 64,
          title: TitreDeBarre(_fiche.titre, '${_fiche.type} · ${_fiche.periode}'),
          actions: [
            if (cours != null && cours.types.isNotEmpty && cours.periodes.isNotEmpty)
              IconButton(
                tooltip: "Modifier l'évaluation",
                onPressed: () => _modifier(cours),
                icon: const Icon(LucideIcons.pencil, size: 20),
              ),
            const SizedBox(width: 6),
          ],
        ),
        body: SafeArea(
          child: Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 640),
              child: Column(
                children: [
                  Expanded(
                    child: ListView(
                      padding: const EdgeInsets.fromLTRB(16, 12, 16, 20),
                      children: [
                        if (_refus != null) ...[Bandeau(Ton.alerte, _refus!), const SizedBox(height: 12)],
                        for (final l in _pasPrises) ...[
                          Bandeau(Ton.attention, l),
                          const SizedBox(height: 12),
                        ],
                        // La raison du refus la dit déjà, quand l'évaluation n'est plus là.
                        if (fermee != null && (_refus == null || _fiche.fermee != null)) ...[
                          Bandeau(Ton.info, fermee, icone: LucideIcons.lock),
                          const SizedBox(height: 12),
                        ],
                        Text(
                          [
                            dateCourte(_fiche.date),
                            'sur ${_fiche.noteSur}',
                            ?_fiche.libelle,
                            if (!_fiche.compteDansMoyenne) 'hors moyenne',
                          ].join(' · '),
                          style: TextStyle(fontSize: 15, height: 1.4, color: c.doux),
                        ),
                        const SizedBox(height: 10),
                        if (eleves.isEmpty)
                          const Vide(LucideIcons.users, 'Aucun élève dans cette classe à cette date.')
                        else
                          Carte(
                            child: Column(
                              children: [
                                for (final (i, e) in eleves.indexed) ...[
                                  if (i > 0) const Divider(),
                                  _ligne(e, eleves.elementAtOrNull(i + 1), fermee != null),
                                ],
                              ],
                            ),
                          ),
                      ],
                    ),
                  ),
                  if (fermee == null) _barre(c, eleves, clavier),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// Les lignes déjà dessinées. Une ligne qui n'a pas changé se reprend telle quelle : sinon chaque
  /// chiffre tapé redessine une classe entière, et un petit téléphone ne suit plus les doigts.
  final _lignes = <String, (Object, Widget)>{};

  Widget _ligne(EleveNote e, EleveNote? suivant, bool lecture) {
    final conflit = _conflits[e.inscription];
    final faute = conflit == null ? _faute(e) : null;
    final foyer = _foyer(e);
    final statut = _statut(e);
    // Lue seulement : ce que l'école a.
    final lue = lecture || conflit != null ? _lue(e, lecture) : null;
    // Pendant qu'on tape « 1, », rien n'est encore faux.
    final dite = faute != null && (!foyer.hasFocus || centiemes(_touches[e.inscription]!.texte) != null)
        ? faute
        : null;
    final choix = conflit == null ? null : '${ditConflit(conflit).enTete} : la direction choisit.';
    final permis = {
      ...e.permis(_fiche.matiere, _fiche.date),
      if (statut case Note.justifie || Note.dispense) statut,
    };
    final montre = (e.nom, statut, lue, choix, dite, permis.join(), suivant?.inscription);
    if (_lignes[e.inscription] case (final avant, final ligne) when avant == montre) return ligne;
    final ligne = _LigneNote(
      eleve: e,
      statut: statut,
      lue: lue,
      conflit: choix,
      faute: dite,
      permis: permis,
      champ: _champ(e),
      foyer: foyer,
      dernier: suivant == null,
      taper: (x) => _taper(e, x),
      basculer: (s) => _basculer(e, s),
      fini: () => suivant == null ? foyer.unfocus() : _foyer(suivant).requestFocus(),
    );
    _lignes[e.inscription] = (montre, ligne);
    return ligne;
  }

  /// Ce que l'école a ; ou ce qui a été tapé, quand elle ne le prend plus : il se relit encore.
  String _lue(EleveNote e, bool lecture) {
    final x = lecture ? _touches[e.inscription] : null;
    if (x == null) return _note(e).valeur == null ? Note.noms[_note(e).statut] ?? '—' : _note(e).texte;
    return x.texte.nonVide ?? Note.noms[x.statut] ?? '—';
  }

  /// « 21 notes, 2 absents sur 24 élèves. » : de quoi comparer avec le paquet de copies.
  String _resume(List<EleveNote> eleves) {
    int combien(Set<String> statuts) => eleves.where((e) => statuts.contains(_statut(e))).length;
    String n(int k, String un, String des) => k == 0 ? '' : '$k ${k == 1 ? un : des}';
    final dits = [
      n(combien({Note.notee}), 'note', 'notes'),
      n(combien({Note.absent, Note.justifie}), 'absent', 'absents'),
      n(combien({Note.dispense}), 'dispensé', 'dispensés'),
    ].where((d) => d.isNotEmpty);
    final sur = n(eleves.length, 'élève', 'élèves');
    return dits.isEmpty ? 'Aucune note sur $sur.' : '${dits.join(', ')} sur $sur.';
  }

  Widget _barre(Couleurs c, List<EleveNote> eleves, bool petite) {
    final fautes = _fautif ? eleves.where((e) => _faute(e) != null).toList() : const <EleveNote>[];
    final resume = Semantics(
      liveRegion: fautes.isNotEmpty,
      child: Text(
        insecable(switch (fautes.length) {
          0 when eleves.isEmpty => 'Aucun élève à noter.',
          0 => _resume(eleves),
          1 => 'Une note est à corriger : ${fautes.first.nom}.',
          final n => '$n notes sont à corriger, la première : ${fautes.first.nom}.',
        }),
        textAlign: TextAlign.center,
        style: TextStyle(
          fontSize: petite ? 14 : 15,
          fontWeight: fautes.isEmpty ? FontWeight.w400 : FontWeight.w600,
          color: fautes.isEmpty ? c.doux : c.alerte,
        ),
      ),
    );
    final bouton = Principal(
      _touches.isEmpty && _aCreer ? "Enregistrer l'évaluation" : 'Enregistrer',
      attente: _attente,
      icone: petite ? null : LucideIcons.checkCheck,
      geste: _aEnregistrer ? _enregistrer : null,
    );
    return Container(
      decoration: BoxDecoration(
        color: c.surface,
        border: Border(top: BorderSide(color: c.trait)),
      ),
      padding: EdgeInsets.fromLTRB(16, petite ? 6 : 10, 16, petite ? 6 : 12),
      child: petite
          ? Row(
              children: [
                Expanded(child: resume),
                const SizedBox(width: 12),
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

class _LigneNote extends StatelessWidget {
  const _LigneNote({
    required this.eleve,
    required this.statut,
    required this.lue,
    required this.conflit,
    required this.faute,
    required this.permis,
    required this.champ,
    required this.foyer,
    required this.dernier,
    required this.taper,
    required this.basculer,
    required this.fini,
  });
  final EleveNote eleve;
  final String statut;
  final String? lue;
  final String? conflit;
  final String? faute;
  final Set<String> permis;
  final TextEditingController champ;
  final FocusNode foyer;
  final bool dernier;
  final void Function(String) taper;
  final void Function(String) basculer;
  final VoidCallback fini;

  @override
  Widget build(BuildContext context) {
    final c = Couleurs.de(context);
    final lettres = MediaQuery.textScalerOf(context).scale(1);
    final sous = conflit ?? faute;
    final nom = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(eleve.nom, style: const TextStyle(fontSize: 16, height: 1.3, fontWeight: FontWeight.w600)),
        if (sous != null)
          Padding(
            padding: const EdgeInsets.only(top: 2),
            child: Text(
              insecable(sous),
              style: TextStyle(
                fontSize: 14,
                height: 1.35,
                fontWeight: FontWeight.w600,
                color: conflit != null ? c.attention : c.alerte,
              ),
            ),
          ),
      ],
    );
    return Padding(
      padding: const EdgeInsets.fromLTRB(14, 8, 12, 8),
      child: LayoutBuilder(
        builder: (context, place) {
          if (lue != null) {
            return Padding(
              padding: const EdgeInsets.symmetric(vertical: 5),
              child: Row(
                children: [
                  Expanded(child: nom),
                  const SizedBox(width: 12),
                  Text(
                    lue!,
                    style: TextStyle(
                      fontSize: 17,
                      fontWeight: FontWeight.w700,
                      color: statut == Note.notee ? c.texte : c.doux,
                    ),
                  ),
                ],
              ),
            );
          }
          final gestes = [
            SizedBox(width: 64 * lettres, child: _case(c)),
            SizedBox(width: 66 * lettres, child: _choix(c, Note.absent)),
          ];
          // Petit téléphone ou grandes lettres : les gestes passent sous le nom.
          final serre = place.maxWidth < 290 * lettres;
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (serre) ...[
                nom,
                const SizedBox(height: 8),
                Wrap(spacing: 8, runSpacing: 8, children: gestes),
              ] else
                Row(
                  children: [
                    Expanded(child: nom),
                    for (final g in gestes) ...[const SizedBox(width: 6), g],
                  ],
                ),
              if (permis.isNotEmpty) ...[
                const SizedBox(height: 8),
                Wrap(
                  alignment: serre ? WrapAlignment.start : WrapAlignment.end,
                  spacing: 6,
                  runSpacing: 6,
                  children: [
                    for (final s in permis)
                      IntrinsicWidth(
                        child: ConstrainedBox(
                          constraints: const BoxConstraints(minWidth: 96),
                          child: _choix(c, s),
                        ),
                      ),
                  ],
                ),
              ],
            ],
          );
        },
      ),
    );
  }

  Widget _case(Couleurs c) {
    OutlineInputBorder bord(Color x, [double l = 1]) => OutlineInputBorder(
      borderRadius: rayon,
      borderSide: BorderSide(color: x, width: l),
    );
    return Semantics(
      label: 'Note, ${eleve.nom}',
      child: TextField(
        controller: champ,
        focusNode: foyer,
        onChanged: taper,
        onEditingComplete: fini,
        textAlign: TextAlign.center,
        keyboardType: const TextInputType.numberWithOptions(decimal: true),
        textInputAction: dernier ? TextInputAction.done : TextInputAction.next,
        inputFormatters: [
          FilteringTextInputFormatter.allow(RegExp('[0-9.,]')),
          LengthLimitingTextInputFormatter(6),
        ],
        autocorrect: false,
        enableSuggestions: false,
        // La ligne entière au-dessus du clavier, et la suivante.
        scrollPadding: const EdgeInsets.only(top: 40, bottom: 90),
        style: TextStyle(
          fontSize: 18,
          fontWeight: FontWeight.w700,
          color: faute == null ? c.texte : c.alerte,
        ),
        decoration: InputDecoration(
          isDense: true,
          contentPadding: const EdgeInsets.symmetric(horizontal: 4, vertical: 12),
          enabledBorder: bord(faute == null ? c.trait : c.alerte),
          focusedBorder: bord(faute == null ? c.primaire : c.alerte, 2),
        ),
      ),
    );
  }

  Widget _choix(Couleurs c, String s) => Choix(
    Note.noms[s] ?? s,
    qui: eleve.nom,
    marge: s == Note.absent ? 4 : 12,
    choisi: statut == s,
    couleurs: s == Note.absent
        ? (c.alerteClair, c.alerteTrait, c.alerte)
        : (c.infoClair, c.infoTrait, c.info),
    geste: () => basculer(s),
  );
}
