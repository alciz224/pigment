//! Lire une liste d'élèves telle que l'école l'a, et dire ce qu'elle vaut, sans rien écrire
//! (Q5, D-009 ; référence P7, `core/import_eleves.py`).
//!
//! Colonnes nommées à la façon de l'école, dates à la guinéenne, sexes notés « M », « Fille »
//! ou « Garçon » : tout est compris ici, ligne par ligne, et chaque ligne dit ce qui cloche.
//! Une ligne fautive n'arrête pas la lecture : l'école voit **toutes** ses erreurs d'un coup.
//! Les contrôles qui demandent la base (élève déjà inscrit, téléphone d'un tuteur connu) sont
//! faits par le cœur, qui ajoute ses problèmes aux lignes.

use std::collections::{BTreeMap, BTreeSet};

use time::{Date, Month};

use crate::enums::{LienTutelle, Sexe};
use crate::texte::cle_de_comparaison;

/// Ce qu'une colonne du fichier désigne.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Champ {
    Nom,
    Prenom,
    Sexe,
    DateNaissance,
    LieuNaissance,
    Niveau,
    Classe,
    Option,
    Tuteur,
    Telephone,
    Matricule,
    Redoublant,
}

/// Les noms de colonnes acceptés (sous leur forme de comparaison : sans accents ni
/// majuscules, apostrophes et tirets en espaces). Une école écrit « Prénom », une autre
/// « PRENOMS », une troisième « Prénom de l'élève ».
const COLONNES: &[(Champ, &[&str])] = &[
    (
        Champ::Nom,
        &[
            "nom",
            "noms",
            "nom de famille",
            "nom eleve",
            "nom de l eleve",
        ],
    ),
    (
        Champ::Prenom,
        &["prenom", "prenoms", "prenom eleve", "prenom de l eleve"],
    ),
    (Champ::Sexe, &["sexe", "genre", "s"]),
    (
        Champ::DateNaissance,
        &[
            "date de naissance",
            "date naissance",
            "ne le",
            "nee le",
            "ne e le",
            "naissance",
            "dn",
        ],
    ),
    (
        Champ::LieuNaissance,
        &["lieu de naissance", "lieu naissance", "lieu", "ln"],
    ),
    (Champ::Niveau, &["niveau", "classe niveau"]),
    (
        Champ::Classe,
        &["classe", "classe actuelle", "salle de classe"],
    ),
    (Champ::Option, &["option", "serie", "filiere"]),
    (
        Champ::Tuteur,
        &[
            "tuteur",
            "parent",
            "pere",
            "mere",
            "responsable",
            "nom du tuteur",
            "nom du pere",
            "nom de la mere",
        ],
    ),
    (
        Champ::Telephone,
        &[
            "telephone",
            "tel",
            "contact",
            "numero",
            "telephone tuteur",
            "tel tuteur",
            "telephone du tuteur",
        ],
    ),
    (
        Champ::Matricule,
        &["matricule", "matricule eleve", "numero matricule"],
    ),
    (Champ::Redoublant, &["redoublant", "redouble", "red"]),
];

const FEMININ: &[&str] = &["f", "fille", "feminin", "femme", "fem"];
const MASCULIN: &[&str] = &["m", "g", "garcon", "masculin", "homme", "mas"];
const VRAI: &[&str] = &["oui", "o", "1", "vrai", "x", "true", "redoublant"];

/// La forme de comparaison d'un en-tête ou d'une valeur courte.
fn cle(texte: &str) -> String {
    cle_de_comparaison(
        &texte
            .replace(['(', ')'], "")
            .replace(['\'', '’', '-', '_', '.'], " "),
    )
}

/// Les colonnes comprises.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Colonnes {
    /// Position dans la ligne et champ.
    pub positions: Vec<(usize, Champ)>,
    /// En-tête du fichier et champ, pour le rapport.
    pub reconnues: Vec<(String, Champ)>,
    pub ignorees: Vec<String>,
    /// « Père » ou « mère » si la colonne du tuteur s'appelle ainsi **[HYPOTHÈSE]**.
    pub lien_tuteur: Option<LienTutelle>,
}

impl Colonnes {
    pub fn a(&self, champ: Champ) -> bool {
        self.positions.iter().any(|(_, c)| *c == champ)
    }
}

/// Fait correspondre les colonnes du fichier à celles qu'on attend ; la première colonne
/// reconnue pour un champ l'emporte, les suivantes sont ignorées.
pub fn reconnaitre_colonnes(entetes: &[String]) -> Colonnes {
    let mut c = Colonnes::default();
    for (position, entete) in entetes.iter().enumerate() {
        let k = cle(entete);
        let trouve = COLONNES
            .iter()
            .find(|(champ, variantes)| variantes.contains(&k.as_str()) && !c.a(*champ))
            .map(|(champ, _)| *champ);
        match trouve {
            Some(champ) => {
                if champ == Champ::Tuteur {
                    c.lien_tuteur = match k.as_str() {
                        "pere" | "nom du pere" => Some(LienTutelle::Pere),
                        "mere" | "nom de la mere" => Some(LienTutelle::Mere),
                        _ => None,
                    };
                }
                c.positions.push((position, champ));
                c.reconnues.push((entete.trim().to_owned(), champ));
            }
            None if !k.is_empty() => c.ignorees.push(entete.trim().to_owned()),
            None => {}
        }
    }
    c
}

/// Une valeur que l'on n'a pas comprise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Illisible;

/// Une année à deux chiffres : celle du siècle qui ne la met pas dans le futur.
fn annee_complete(aa: i32, aujourdhui: Date) -> i32 {
    let siecle = aujourdhui.year() / 100 * 100;
    if siecle + aa > aujourdhui.year() {
        siecle - 100 + aa
    } else {
        siecle + aa
    }
}

/// Une date telle qu'on l'écrit vraiment : `jj/mm/aaaa`, `jj-mm-aaaa`, `jj.mm.aaaa`,
/// `jj/mm/aa`, `aaaa-mm-jj` (et la forme ISO que rend une cellule de date d'Excel, heure
/// comprise). Vide : `Ok(None)` ; illisible : `Err`.
pub fn lire_date(texte: &str, aujourdhui: Date) -> Result<Option<Date>, Illisible> {
    let t = texte.trim();
    if t.is_empty() {
        return Ok(None);
    }
    // Une cellule de date d'Excel arrive en « 2015-03-02T00:00:00 » ou « 2015-03-02 00:00:00 ».
    let t = t.split(['T', ' ']).next().unwrap_or(t);
    let parties: Vec<&str> = t.split(['/', '-', '.']).collect();
    let [a, b, c] = parties[..] else {
        return Err(Illisible);
    };
    let nombre = |s: &str| -> Result<i32, Illisible> {
        if s.is_empty() || s.len() > 4 || !s.bytes().all(|o| o.is_ascii_digit()) {
            return Err(Illisible);
        }
        s.parse().map_err(|_| Illisible)
    };
    let (jour, mois, annee) = if a.len() == 4 {
        (nombre(c)?, nombre(b)?, nombre(a)?)
    } else if c.len() == 4 {
        (nombre(a)?, nombre(b)?, nombre(c)?)
    } else if c.len() == 2 {
        (
            nombre(a)?,
            nombre(b)?,
            annee_complete(nombre(c)?, aujourdhui),
        )
    } else {
        return Err(Illisible);
    };
    let mois =
        Month::try_from(u8::try_from(mois).map_err(|_| Illisible)?).map_err(|_| Illisible)?;
    Date::from_calendar_date(annee, mois, u8::try_from(jour).map_err(|_| Illisible)?)
        .map(Some)
        .map_err(|_| Illisible)
}

/// Le sexe tel que l'école le note. Vide : `Ok(None)` ; incompris : `Err`.
pub fn lire_sexe(texte: &str) -> Result<Option<Sexe>, Illisible> {
    let k = cle(texte);
    if k.is_empty() {
        Ok(None)
    } else if FEMININ.contains(&k.as_str()) {
        Ok(Some(Sexe::Feminin))
    } else if MASCULIN.contains(&k.as_str()) {
        Ok(Some(Sexe::Masculin))
    } else {
        Err(Illisible)
    }
}

pub fn lire_oui(texte: &str) -> bool {
    VRAI.contains(&cle(texte).as_str())
}

/// Un problème d'une ligne : code stable et message pour l'école.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Probleme {
    pub code: &'static str,
    pub message: String,
}

fn probleme(code: &'static str, message: impl Into<String>) -> Probleme {
    Probleme {
        code,
        message: message.into(),
    }
}

/// Une ligne du fichier, telle qu'on l'a comprise.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct LigneLue {
    /// Numéro de la ligne dans le fichier (la ligne 1 porte les en-têtes).
    pub numero: usize,
    pub nom: String,
    pub prenom: String,
    pub sexe: Option<Sexe>,
    pub date_naissance: Option<Date>,
    pub lieu_naissance: Option<String>,
    /// Code du niveau du référentiel, une fois reconnu.
    pub niveau: Option<String>,
    /// Nom de la classe de l'année, une fois reconnu ; vide si inconnue.
    pub classe: Option<String>,
    /// Code de la série, une fois reconnue.
    pub serie: Option<String>,
    pub tuteur: Option<String>,
    pub telephone: Option<String>,
    pub redoublant: bool,
    pub erreurs: Vec<Probleme>,
    pub avertissements: Vec<Probleme>,
}

impl LigneLue {
    pub fn importable(&self) -> bool {
        self.erreurs.is_empty()
    }

    pub fn erreur(&mut self, code: &'static str, message: impl Into<String>) {
        self.erreurs.push(probleme(code, message));
    }

    pub fn avertir(&mut self, code: &'static str, message: impl Into<String>) {
        self.avertissements.push(probleme(code, message));
    }
}

/// Un niveau du référentiel, vu de l'école.
#[derive(Debug, Clone, Default)]
pub struct NiveauConnu {
    pub code: String,
    /// Son cycle est proposé par l'école.
    pub propose: bool,
    /// Codes des séries du niveau (vide : pas de série).
    pub series: BTreeSet<String>,
}

/// Ce que l'école connaît, pour reconnaître les valeurs du fichier.
#[derive(Debug, Clone, Default)]
pub struct Connus {
    pub niveaux: Vec<NiveauConnu>,
    /// Noms des classes de l'année.
    pub classes: Vec<String>,
}

/// Ce que l'école lit avant de décider d'importer.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Rapport {
    pub colonnes: Colonnes,
    pub lignes: Vec<LigneLue>,
}

impl Rapport {
    pub fn importables(&self) -> usize {
        self.lignes.iter().filter(|l| l.importable()).count()
    }

    pub fn en_erreur(&self) -> usize {
        self.lignes.len() - self.importables()
    }
}

fn texte(valeur: Option<&String>) -> Option<String> {
    valeur
        .map(|v| v.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|v| !v.is_empty())
}

/// Lit toutes les lignes et rend le rapport, sans rien écrire. `niveau_par_defaut` vaut pour
/// les lignes sans niveau (un fichier par classe, sans colonne « niveau »).
pub fn analyser(
    entetes: &[String],
    lignes: &[Vec<String>],
    connus: &Connus,
    niveau_par_defaut: Option<&str>,
    aujourdhui: Date,
) -> Rapport {
    let colonnes = reconnaitre_colonnes(entetes);
    let niveaux: BTreeMap<String, &NiveauConnu> =
        connus.niveaux.iter().map(|n| (cle(&n.code), n)).collect();
    let classes: BTreeMap<String, &String> = connus.classes.iter().map(|c| (cle(c), c)).collect();
    let mut vus: BTreeMap<(String, String, Option<Date>), usize> = BTreeMap::new();
    let mut rapport = Rapport {
        colonnes: colonnes.clone(),
        lignes: Vec::with_capacity(lignes.len()),
    };

    for (i, brute) in lignes.iter().enumerate() {
        let mut l = LigneLue {
            numero: i + 2,
            ..LigneLue::default()
        };
        let mut niveau_lu = None;
        let mut classe_lue = None;
        let mut option_lue = None;
        for (position, champ) in &colonnes.positions {
            let v = texte(brute.get(*position));
            match champ {
                Champ::Nom => l.nom = v.unwrap_or_default(),
                Champ::Prenom => l.prenom = v.unwrap_or_default(),
                Champ::Sexe => match lire_sexe(v.as_deref().unwrap_or_default()) {
                    Ok(s) => l.sexe = s,
                    Err(Illisible) => l.erreur(
                        "SEXE_ILLISIBLE",
                        format!("sexe non compris : « {} »", v.unwrap_or_default()),
                    ),
                },
                Champ::DateNaissance => {
                    match lire_date(v.as_deref().unwrap_or_default(), aujourdhui) {
                        Ok(d) => l.date_naissance = d,
                        Err(Illisible) => l.avertir(
                            "DATE_ILLISIBLE",
                            format!(
                                "date de naissance illisible : « {} »",
                                v.unwrap_or_default()
                            ),
                        ),
                    }
                }
                Champ::LieuNaissance => l.lieu_naissance = v,
                Champ::Niveau => niveau_lu = v,
                Champ::Classe => classe_lue = v,
                Champ::Option => option_lue = v,
                Champ::Tuteur => l.tuteur = v,
                Champ::Telephone => l.telephone = v,
                Champ::Matricule => {
                    if v.is_some() {
                        l.avertir(
                            "MATRICULE_NON_REPRIS",
                            "l'ancien matricule n'est pas repris : l'école en donne un nouveau",
                        );
                    }
                }
                Champ::Redoublant => l.redoublant = lire_oui(v.as_deref().unwrap_or_default()),
            }
        }

        if l.nom.is_empty() {
            l.erreur("NOM_MANQUANT", "nom manquant");
        }
        if l.prenom.is_empty() {
            l.erreur("PRENOM_MANQUANT", "prénom manquant");
        }
        if l.sexe.is_none() && !l.erreurs.iter().any(|p| p.code == "SEXE_ILLISIBLE") {
            l.erreur("SEXE_MANQUANT", "sexe manquant");
        }

        let niveau_lu = niveau_lu.or_else(|| niveau_par_defaut.map(str::to_owned));
        let niveau = match &niveau_lu {
            None => {
                l.erreur("NIVEAU_MANQUANT", "niveau manquant");
                None
            }
            Some(n) => match niveaux.get(&cle(n)) {
                None => {
                    l.erreur("NIVEAU_INCONNU", format!("niveau inconnu : « {n} »"));
                    None
                }
                Some(connu) if !connu.propose => {
                    l.erreur(
                        "NIVEAU_NON_PROPOSE",
                        format!("le niveau {} n'est pas d'un cycle de l'école", connu.code),
                    );
                    None
                }
                Some(connu) => {
                    l.niveau = Some(connu.code.clone());
                    Some(*connu)
                }
            },
        };
        if let Some(n) = niveau {
            match (&option_lue, n.series.is_empty()) {
                (None, false) => l.erreur(
                    "SERIE_MANQUANTE",
                    format!("le niveau {} a des options : en donner une", n.code),
                ),
                (None, true) => {}
                (Some(o), true) => l.avertir(
                    "OPTION_IGNOREE",
                    format!(
                        "le niveau {} n'a pas d'option : « {o} » est ignorée",
                        n.code
                    ),
                ),
                (Some(o), false) => match n.series.iter().find(|s| cle(s) == cle(o)) {
                    Some(s) => l.serie = Some(s.clone()),
                    None => l.erreur(
                        "SERIE_INCONNUE",
                        format!("option « {o} » inconnue pour le niveau {}", n.code),
                    ),
                },
            }
        }
        if let Some(c) = classe_lue {
            match classes.get(&cle(&c)) {
                Some(nom) => l.classe = Some((*nom).clone()),
                None => l.avertir(
                    "CLASSE_INCONNUE",
                    format!("la classe « {c} » n'existe pas cette année : inscrit sans classe"),
                ),
            }
        }

        if l.date_naissance.is_none()
            && !l.avertissements.iter().any(|p| p.code == "DATE_ILLISIBLE")
        {
            l.avertir("SANS_DATE_DE_NAISSANCE", "sans date de naissance");
        }
        if l.tuteur.is_some() && l.telephone.is_none() {
            l.avertir("TUTEUR_SANS_TELEPHONE", "tuteur sans téléphone");
        }
        if !l.nom.is_empty() && !l.prenom.is_empty() {
            let k = (cle(&l.nom), cle(&l.prenom), l.date_naissance);
            match vus.get(&k) {
                Some(n) => l.avertir(
                    "DOUBLON_DANS_LE_FICHIER",
                    format!("déjà présent ligne {n} : vérifier qu'il ne s'agit pas d'un doublon"),
                ),
                None => {
                    vus.insert(k, l.numero);
                }
            }
        }
        rapport.lignes.push(l);
    }
    rapport
}

/// Un nom de tuteur en une colonne : le dernier mot est le nom, le reste le prénom (comme la
/// référence) ; un seul mot sert aux deux.
pub fn couper_nom(complet: &str) -> (String, String) {
    let mots: Vec<&str> = complet.split_whitespace().collect();
    match mots.split_last() {
        None => (String::new(), String::new()),
        Some((nom, [])) => ((*nom).to_owned(), (*nom).to_owned()),
        Some((nom, prenoms)) => ((*nom).to_owned(), prenoms.join(" ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    const AUJOURDHUI: Date = date!(2026 - 12 - 21);

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| (*x).to_owned()).collect()
    }

    fn connus() -> Connus {
        Connus {
            niveaux: vec![
                NiveauConnu {
                    code: "CM2".into(),
                    propose: true,
                    series: BTreeSet::new(),
                },
                NiveauConnu {
                    code: "11E".into(),
                    propose: true,
                    series: BTreeSet::from(["SM".to_owned(), "SE".to_owned()]),
                },
                NiveauConnu {
                    code: "7A".into(),
                    propose: false,
                    series: BTreeSet::new(),
                },
            ],
            classes: vec!["CM2 A".into()],
        }
    }

    fn codes(p: &[Probleme]) -> Vec<&'static str> {
        p.iter().map(|x| x.code).collect()
    }

    #[test]
    fn les_colonnes_sont_reconnues_quelle_que_soit_leur_orthographe() {
        let c = reconnaitre_colonnes(&s(&[
            "NOMS",
            "Prénom de l'élève",
            "Né(e) le",
            "Sexe",
            "Classe",
            "Nom du père",
            "Tél",
            "Remarques",
            "Nom",
        ]));
        let champs: Vec<Champ> = c.positions.iter().map(|(_, ch)| *ch).collect();
        assert_eq!(
            champs,
            [
                Champ::Nom,
                Champ::Prenom,
                Champ::DateNaissance,
                Champ::Sexe,
                Champ::Classe,
                Champ::Tuteur,
                Champ::Telephone
            ]
        );
        assert_eq!(c.lien_tuteur, Some(LienTutelle::Pere));
        // La seconde colonne « Nom » est ignorée : la première l'emporte.
        assert_eq!(c.ignorees, ["Remarques", "Nom"]);
        let c = reconnaitre_colonnes(&s(&["Nom", "Prénoms", "Née le", "Date-Naissance"]));
        assert!(c.a(Champ::DateNaissance));
        assert_eq!(c.ignorees, ["Date-Naissance"]);
    }

    #[test]
    fn les_dates_s_ecrivent_de_plusieurs_facons() {
        let d = date!(2015 - 03 - 02);
        for t in [
            "02/03/2015",
            "2/3/2015",
            "02-03-2015",
            "02.03.2015",
            "2015-03-02",
            "02/03/15",
            "2015-03-02T00:00:00",
            "2015-03-02 00:00:00",
        ] {
            assert_eq!(lire_date(t, AUJOURDHUI), Ok(Some(d)), "{t}");
        }
        assert_eq!(
            lire_date("02/03/98", AUJOURDHUI),
            Ok(Some(date!(1998 - 03 - 02)))
        );
        assert_eq!(lire_date("  ", AUJOURDHUI), Ok(None));
        for t in ["31/02/2015", "mars 2015", "2015", "02/13/2015", "1/2/3/4"] {
            assert_eq!(lire_date(t, AUJOURDHUI), Err(Illisible), "{t}");
        }
    }

    #[test]
    fn le_sexe_se_note_comme_l_ecole_a_l_habitude() {
        for t in ["F", "fille", "Féminin", "FEMME"] {
            assert_eq!(lire_sexe(t), Ok(Some(Sexe::Feminin)), "{t}");
        }
        for t in ["M", "g", "Garçon", "masculin"] {
            assert_eq!(lire_sexe(t), Ok(Some(Sexe::Masculin)), "{t}");
        }
        assert_eq!(lire_sexe(""), Ok(None));
        assert_eq!(lire_sexe("?"), Err(Illisible));
        assert!(lire_oui("Oui") && lire_oui("x") && !lire_oui("non") && !lire_oui(""));
    }

    #[test]
    fn une_ligne_fautive_n_arrete_pas_la_lecture() {
        let r = analyser(
            &s(&[
                "Nom",
                "Prénom",
                "Sexe",
                "Date de naissance",
                "Niveau",
                "Option",
                "Classe",
            ]),
            &[
                s(&["Bah", "Aïssatou", "F", "02/03/2015", "cm2", "", "cm2 a"]),
                s(&["", "Mamadou", "M", "", "CM2", "", ""]),
                s(&["Diallo", "Ibrahima", "?", "hier", "CP1", "", ""]),
                s(&["Sow", "Fanta", "F", "", "11e", "", ""]),
                s(&["Camara", "Sékou", "M", "", "11E", "se", ""]),
                s(&["Keita", "Awa", "F", "", "7A", "", ""]),
                s(&["Touré", "Ali", "M", "", "CM2", "SM", "CM2 Z"]),
            ],
            &connus(),
            None,
            AUJOURDHUI,
        );
        assert_eq!(r.lignes.len(), 7);
        let l = &r.lignes;
        assert!(l[0].importable(), "{:?}", l[0]);
        assert_eq!(l[0].numero, 2);
        assert_eq!(l[0].niveau.as_deref(), Some("CM2"));
        assert_eq!(l[0].classe.as_deref(), Some("CM2 A"));
        assert!(l[0].avertissements.is_empty(), "{:?}", l[0].avertissements);
        assert_eq!(codes(&l[1].erreurs), ["NOM_MANQUANT"]);
        assert_eq!(codes(&l[2].erreurs), ["SEXE_ILLISIBLE", "NIVEAU_INCONNU"]);
        assert_eq!(codes(&l[2].avertissements), ["DATE_ILLISIBLE"]);
        assert_eq!(codes(&l[3].erreurs), ["SERIE_MANQUANTE"]);
        assert!(l[4].importable());
        assert_eq!(l[4].serie.as_deref(), Some("SE"));
        assert_eq!(codes(&l[5].erreurs), ["NIVEAU_NON_PROPOSE"]);
        assert!(l[6].importable());
        assert_eq!(
            codes(&l[6].avertissements),
            [
                "OPTION_IGNOREE",
                "CLASSE_INCONNUE",
                "SANS_DATE_DE_NAISSANCE"
            ]
        );
        assert_eq!(r.importables(), 3);
        assert_eq!(r.en_erreur(), 4);
    }

    #[test]
    fn le_meme_enfant_deux_fois_dans_le_fichier_est_signale() {
        let r = analyser(
            &s(&["Nom", "Prénom", "Sexe", "Né le"]),
            &[
                s(&["Bah", "Aïssatou", "F", "02/03/2015"]),
                s(&["BAH", "Aissatou", "F", "2015-03-02"]),
                s(&["Bah", "Aïssatou", "F", "03/03/2015"]),
            ],
            &connus(),
            Some("CM2"),
            AUJOURDHUI,
        );
        assert_eq!(
            codes(&r.lignes[1].avertissements),
            ["DOUBLON_DANS_LE_FICHIER"]
        );
        assert!(r.lignes[1].avertissements[0].message.contains("ligne 2"));
        assert!(
            r.lignes[2].avertissements.is_empty(),
            "autre date : un autre enfant"
        );
        assert!(
            r.lignes.iter().all(LigneLue::importable),
            "niveau par défaut"
        );
    }

    #[test]
    fn un_nom_de_tuteur_se_coupe_au_dernier_mot() {
        assert_eq!(
            couper_nom("Mariama  Kadiatou Bah"),
            ("Bah".into(), "Mariama Kadiatou".into())
        );
        assert_eq!(couper_nom("Bah"), ("Bah".into(), "Bah".into()));
    }
}
