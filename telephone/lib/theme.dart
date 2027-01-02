/// Les couleurs du projet (D-104) : celles de `bureau/src/theme.css`, clair et sombre. Un essai
/// compare les deux fichiers, pour qu'ils ne s'écartent jamais. Une couleur = un sens.
library;

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

class Couleurs extends ThemeExtension<Couleurs> {
  const Couleurs({
    required this.primaire,
    required this.lien,
    required this.primairePale,
    required this.primaireTrait,
    required this.fond,
    required this.surface,
    required this.creux,
    required this.champ,
    required this.texte,
    required this.doux,
    required this.trait,
    required this.info,
    required this.infoClair,
    required this.infoTrait,
    required this.succes,
    required this.succesClair,
    required this.succesTrait,
    required this.attention,
    required this.attentionClair,
    required this.attentionTrait,
    required this.alerte,
    required this.alerteClair,
    required this.alerteTrait,
  });

  final Color primaire, lien, primairePale, primaireTrait;
  final Color fond, surface, creux, champ, texte, doux, trait;
  final Color info, infoClair, infoTrait;
  final Color succes, succesClair, succesTrait;
  final Color attention, attentionClair, attentionTrait;
  final Color alerte, alerteClair, alerteTrait;

  static const clair = Couleurs(
    primaire: Color(0xff1d44a3),
    lien: Color(0xff1d44a3),
    primairePale: Color(0xfff0f5ff),
    primaireTrait: Color(0xffb4c5ea),
    fond: Color(0xfff5f9ff),
    surface: Color(0xffffffff),
    creux: Color(0xffeef2f9),
    champ: Color(0xfff5f9ff),
    texte: Color(0xff0b0f18),
    doux: Color(0xff505561),
    trait: Color(0xffe1e5eb),
    info: Color(0xff006b77),
    infoClair: Color(0xffe0f0f2),
    infoTrait: Color(0xffa6d4d9),
    succes: Color(0xff006b47),
    succesClair: Color(0xffe0f7f0),
    succesTrait: Color(0xffa6e8d4),
    attention: Color(0xff8a4b00),
    attentionClair: Color(0xfffcf3e5),
    attentionTrait: Color(0xfff7dcb4),
    alerte: Color(0xffb91522),
    alerteClair: Color(0xfffee7ea),
    alerteTrait: Color(0xfffdb8c2),
  );

  static const sombre = Couleurs(
    primaire: Color(0xff3667dd),
    lien: Color(0xff82aafc),
    primairePale: Color(0xff1c2333),
    primaireTrait: Color(0xff35508f),
    fond: Color(0xff0b0f18),
    surface: Color(0xff1a1f29),
    creux: Color(0xff2e333d),
    champ: Color(0xff10141d),
    texte: Color(0xfff5f9ff),
    doux: Color(0xffa9b0bd),
    trait: Color(0xff343a45),
    info: Color(0xff4fd0dd),
    infoClair: Color(0xff163641),
    infoTrait: Color(0xff115460),
    succes: Color(0xff4fdcab),
    succesClair: Color(0xff1e3a3b),
    succesTrait: Color(0xff245f52),
    attention: Color(0xffecbd66),
    attentionClair: Color(0xff39352f),
    attentionTrait: Color(0xff625337),
    alerte: Color(0xffff8a85),
    alerteClair: Color(0xff3c2930),
    alerteTrait: Color(0xff6a353a),
  );

  static Couleurs de(BuildContext context) => Theme.of(context).extension<Couleurs>()!;

  /// Le nom des variables de `theme.css`, pour l'essai de ressemblance.
  Map<String, Color> get parNom => {
    'primaire': primaire,
    'lien': lien,
    'primaire-pale': primairePale,
    'primaire-trait': primaireTrait,
    'fond': fond,
    'surface': surface,
    'creux': creux,
    'champ': champ,
    'texte': texte,
    'doux': doux,
    'trait': trait,
    'info': info,
    'info-clair': infoClair,
    'info-trait': infoTrait,
    'succes': succes,
    'succes-clair': succesClair,
    'succes-trait': succesTrait,
    'attention': attention,
    'attention-clair': attentionClair,
    'attention-trait': attentionTrait,
    'alerte': alerte,
    'alerte-clair': alerteClair,
    'alerte-trait': alerteTrait,
  };

  @override
  Couleurs copyWith() => this;
  @override
  Couleurs lerp(Couleurs? autre, double t) => t < 0.5 ? this : autre ?? this;
}

/// Les lettres du téléphone : celles d'Android.
const _lettres = 'Roboto';

const rayon = BorderRadius.all(Radius.circular(10));
const rayonGrand = BorderRadius.all(Radius.circular(14));

ThemeData theme(Brightness clarte) {
  final c = clarte == Brightness.light ? Couleurs.clair : Couleurs.sombre;
  final schema = ColorScheme(
    brightness: clarte,
    primary: c.primaire,
    onPrimary: Colors.white,
    secondary: c.primaire,
    onSecondary: Colors.white,
    error: c.alerte,
    onError: Colors.white,
    surface: c.surface,
    onSurface: c.texte,
    onSurfaceVariant: c.doux,
    outline: c.trait,
    outlineVariant: c.trait,
  );
  OutlineInputBorder bord(Color couleur, [double largeur = 1]) => OutlineInputBorder(
    borderRadius: rayon,
    borderSide: BorderSide(color: couleur, width: largeur),
  );
  return ThemeData(
    colorScheme: schema,
    extensions: [c],
    scaffoldBackgroundColor: c.fond,
    splashFactory: InkRipple.splashFactory,
    appBarTheme: AppBarTheme(
      backgroundColor: c.surface,
      foregroundColor: c.texte,
      titleTextStyle: TextStyle(
        fontFamily: _lettres,
        fontSize: 18,
        fontWeight: FontWeight.w700,
        color: c.texte,
      ),
      elevation: 0,
      scrolledUnderElevation: 0,
      shape: Border(bottom: BorderSide(color: c.trait)),
    ),
    actionIconTheme: ActionIconThemeData(backButtonIconBuilder: (_) => const Icon(LucideIcons.arrowLeft)),
    dividerTheme: DividerThemeData(color: c.trait, thickness: 1, space: 1),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        minimumSize: const Size.fromHeight(50),
        padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 12),
        shape: const RoundedRectangleBorder(borderRadius: rayon),
        textStyle: const TextStyle(fontFamily: _lettres, fontSize: 17, fontWeight: FontWeight.w600),
        disabledBackgroundColor: c.primaire.withValues(alpha: 0.5),
        disabledForegroundColor: Colors.white,
      ),
    ),
    textButtonTheme: TextButtonThemeData(
      style: TextButton.styleFrom(
        foregroundColor: c.lien,
        minimumSize: const Size(44, 44),
        shape: const RoundedRectangleBorder(borderRadius: rayon),
        textStyle: const TextStyle(fontFamily: _lettres, fontSize: 16, fontWeight: FontWeight.w600),
      ),
    ),
    inputDecorationTheme: InputDecorationThemeData(
      filled: true,
      fillColor: c.champ,
      prefixIconColor: c.doux,
      suffixIconColor: c.doux,
      contentPadding: const EdgeInsets.symmetric(horizontal: 14, vertical: 15),
      enabledBorder: bord(c.trait),
      focusedBorder: bord(c.primaire, 2),
      border: bord(c.trait),
    ),
    navigationBarTheme: NavigationBarThemeData(
      height: 66,
      elevation: 0,
      backgroundColor: c.surface,
      surfaceTintColor: Colors.transparent,
      indicatorColor: c.primairePale,
      iconTheme: WidgetStateProperty.resolveWith(
        (e) => IconThemeData(size: 22, color: e.contains(WidgetState.selected) ? c.lien : c.doux),
      ),
      labelTextStyle: WidgetStateProperty.resolveWith(
        (e) => TextStyle(
          fontFamily: _lettres,
          fontSize: 14,
          fontWeight: e.contains(WidgetState.selected) ? FontWeight.w700 : FontWeight.w500,
          color: e.contains(WidgetState.selected) ? c.lien : c.doux,
        ),
      ),
    ),
    datePickerTheme: DatePickerThemeData(
      backgroundColor: c.surface,
      headerBackgroundColor: c.surface,
      headerForegroundColor: c.texte,
      dividerColor: c.trait,
      shape: const RoundedRectangleBorder(borderRadius: rayonGrand),
    ),
    dialogTheme: DialogThemeData(
      backgroundColor: c.surface,
      shape: const RoundedRectangleBorder(borderRadius: rayonGrand),
    ),
  );
}
