//! Lire une classe telle que l'école l'écrit : « 7ème année A », « 7E A », « CP 1 », « Tle SM »,
//! « 1ère année » (l'école primaire guinéenne compte aussi de la 1ère à la 6ème année
//! CP1 à CM2). **La 13ème année est toujours la Terminale** (D-108, porteur du projet). Rend le
//! code du niveau du référentiel, la série si elle est dite, et ce qui reste (la lettre de la
//! classe).

use crate::texte::cle_de_comparaison;

/// Une classe écrite à la main, comprise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClasseEcrite {
    /// Code du référentiel, ex. « 7E ».
    pub niveau: &'static str,
    /// Code de la série, ex. « SM ».
    pub serie: Option<&'static str>,
    /// La suite, sans espaces : « a » dans « 7ème année A » ; vide : le niveau seul.
    pub suite: String,
}

/// De la 1ère à la 13ème année.
const ANNEES: [&str; 13] = [
    "CP1",
    "CP2",
    "CE1",
    "CE2",
    "CM1",
    "CM2",
    "7E",
    "8E",
    "9E",
    "10E",
    "11E",
    "12E",
    "TERMINALE",
];
const LYCEE: [&str; 3] = ["11E", "12E", "TERMINALE"];

/// Le plus long d'abord : « terminale » avant « term ».
const NOMS: &[(&str, &str)] = &[
    ("petitesection", "PS"),
    ("moyennesection", "MS"),
    ("grandesection", "GS"),
    ("terminale", "TERMINALE"),
    ("terminal", "TERMINALE"),
    ("treiziemeannee", "TERMINALE"),
    ("treizieme", "TERMINALE"),
    ("term", "TERMINALE"),
    ("tle", "TERMINALE"),
    ("ter", "TERMINALE"),
    ("cp1", "CP1"),
    ("cp2", "CP2"),
    ("ce1", "CE1"),
    ("ce2", "CE2"),
    ("cm1", "CM1"),
    ("cm2", "CM2"),
    ("ps", "PS"),
    ("ms", "MS"),
    ("gs", "GS"),
];

const SERIES: &[(&str, &str)] = &[
    ("sciencesmathematiques", "SM"),
    ("sciencesexperimentales", "SE"),
    ("sciencessociales", "SS"),
    ("sciencesmaths", "SM"),
    ("sciencesmath", "SM"),
    ("sciencesexp", "SE"),
    ("sm", "SM"),
    ("se", "SE"),
    ("ss", "SS"),
];

/// « 7ème Année A » → « 7emeanneea » : sans accents, majuscules, espaces ni ponctuation.
pub fn serre(texte: &str) -> String {
    cle_de_comparaison(texte)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// La série en tête du texte serré, et la suite.
fn serie_en_tete(t: &str) -> Option<(&'static str, &str)> {
    SERIES
        .iter()
        .find_map(|(ecrit, code)| t.strip_prefix(ecrit).map(|suite| (*code, suite)))
}

/// La série écrite seule : « SM », « Sciences mathématiques ».
pub fn lire_serie(texte: &str) -> Option<&'static str> {
    let t = serre(texte);
    serie_en_tete(&t).filter(|(_, r)| r.is_empty()).map(|s| s.0)
}

/// Comment un niveau est dit : « 13 », « 13ème », « Terminale ».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dit {
    Chiffre,
    Rang,
    Nom,
}

/// « 7eme », « 7e », « 1ere », « 11 » : l'année, comment elle est dite, et la suite.
fn annee_en_tete(t: &str) -> Option<(&'static str, Dit, &str)> {
    let chiffres = t.bytes().take_while(u8::is_ascii_digit).count().min(2);
    // « 71 » : la 7ème, classe 1. « 11 » : la 11ème.
    (1..=chiffres).rev().find_map(|n| {
        let annee: usize = t[..n].parse().ok()?;
        let niveau = *ANNEES.get(annee.checked_sub(1)?)?;
        let suite = &t[n..];
        let apres = ["ieme", "eme", "ere", "re", "er", "e"]
            .iter()
            .find_map(|o| suite.strip_prefix(o));
        // Un chiffre nu de 1 à 6 ne dit pas une année du primaire.
        let sans_annee = suite.strip_prefix("annee");
        let suite = match apres {
            Some(s) => s,
            None if annee >= 7 || sans_annee.is_some() => suite,
            None => return None,
        };
        let dit = if apres.is_some() || sans_annee.is_some() {
            Dit::Rang
        } else {
            Dit::Chiffre
        };
        Some((niveau, dit, suite.strip_prefix("annee").unwrap_or(suite)))
    })
}

fn niveau_en_tete(t: &str) -> Option<(&'static str, Dit, &str)> {
    annee_en_tete(t).or_else(|| {
        NOMS.iter()
            .find_map(|(ecrit, code)| t.strip_prefix(ecrit).map(|s| (*code, Dit::Nom, s)))
    })
}

/// La suite, sans le niveau redit de l'autre façon : « 13ème année (Terminale) SM », « Tle
/// 13ème », « CM2 (6ème année) A ». « 7ème 7 » est la classe 7, « 7ème ter » la classe ter.
/// `None` : elle dit une autre année (« 12ème et 13ème »), à la personne de choisir.
fn sans_repetition<'a>(niveau: &str, dit: Dit, suite: &'a str) -> Option<&'a str> {
    let lien = ["et", "ou"].iter().find_map(|m| suite.strip_prefix(m));
    Some(match niveau_en_tete(lien.unwrap_or(suite)) {
        Some((n, d, reste)) if n == niveau => {
            if (d == Dit::Nom) != (dit == Dit::Nom) && suite != "ter" {
                reste
            } else {
                suite
            }
        }
        Some((n, Dit::Rang, _)) if ANNEES[6..].contains(&n) => return None,
        _ => suite,
    })
}

/// Le nom d'une classe de Terminale s'écrit « Tle » : « 13ème année SM A » devient « Tle SM A »
/// (D-108, porteur du projet). Un autre nom reste tel que l'école l'a écrit.
pub fn nom_de_terminale(nom: &str) -> String {
    let nom = nom.trim();
    // Le début du nom, au plus long, qui ne dit que « 13ème », « 13ème année (Terminale) »…
    nom.char_indices()
        .map(|(i, c)| i + c.len_utf8())
        .rev()
        .filter(|fin| {
            nom[*fin..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric())
        })
        .find(|fin| {
            let debut = serre(&nom[..*fin]);
            treizieme_ailleurs(&debut, "")
                && lire_classe(&debut).is_some_and(|c| c.serie.is_none() && c.suite.is_empty())
        })
        .map_or_else(
            || nom.to_owned(),
            |fin| {
                let reste = nom[fin..].trim_start_matches([')', ']', ' ', '-', '–', '/', ',', '.']);
                format!("Tle {reste}").trim_end().to_owned()
            },
        )
}

/// Un nom de classe qui dit « 13ème » ne va qu'à la Terminale.
pub fn treizieme_ailleurs(nom: &str, niveau: &str) -> bool {
    let nom = serre(nom);
    niveau != "TERMINALE"
        && (nom.starts_with("treizieme")
            || annee_en_tete(&nom).is_some_and(|(n, dit, _)| n == "TERMINALE" && dit == Dit::Rang))
}

/// Comprend une classe ou un niveau ; `None` si le texte n'en commence pas par un.
pub fn lire_classe(texte: &str) -> Option<ClasseEcrite> {
    // « Terminales SM » : le mot entier, avant de retirer les espaces.
    let mots: Vec<String> = cle_de_comparaison(texte)
        .split(|c: char| !c.is_alphanumeric())
        .map(|m| if m == "terminales" { "terminale" } else { m }.to_owned())
        .collect();
    let t = serre(&mots.concat());
    let t = t
        .strip_prefix("classede")
        .or_else(|| t.strip_prefix("classe"))
        .unwrap_or(&t);
    let (niveau, dit, suite) = niveau_en_tete(t)
        // « TSM », « TSE 2 » : la Terminale de cette série.
        .or_else(|| {
            t.strip_prefix('t')
                .filter(|s| serie_en_tete(s).is_some())
                .map(|s| ("TERMINALE", Dit::Nom, s))
        })?;
    let suite = sans_repetition(niveau, dit, suite)?;
    let (serie, suite) = match serie_en_tete(suite) {
        Some((s, suite)) if LYCEE.contains(&niveau) => {
            (Some(s), sans_repetition(niveau, dit, suite)?)
        }
        _ => (None, suite),
    };
    Some(ClasseEcrite {
        niveau,
        serie,
        suite: suite.to_owned(),
    })
}

/// [`lire_classe`] dans un texte qui n'est pas fait pour ça (nom d'une feuille, d'un fichier) :
/// il doit ne dire que la classe, à trois signes près (« CM2 A », « 7ème bis »).
pub fn lire_classe_seule(texte: &str) -> Option<ClasseEcrite> {
    lire_classe(texte).filter(|c| c.suite.chars().count() <= 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lu(t: &str) -> Option<(&'static str, Option<&'static str>, String)> {
        lire_classe(t).map(|c| (c.niveau, c.serie, c.suite))
    }

    #[test]
    fn une_classe_se_comprend_comme_l_ecole_l_ecrit() {
        for (t, niveau, serie, suite) in [
            ("7ème Année A", "7E", None, "a"),
            ("7E A", "7E", None, "a"),
            ("7eA", "7E", None, "a"),
            ("7 a", "7E", None, "a"),
            ("7ème 1", "7E", None, "1"),
            ("10ème", "10E", None, ""),
            ("10 E", "10E", None, ""),
            ("1ère année", "CP1", None, ""),
            ("1 année B", "CP1", None, "b"),
            ("6ème année B", "CM2", None, "b"),
            ("CP 1", "CP1", None, ""),
            ("cm2 a", "CM2", None, "a"),
            ("Classe de CM1-B", "CM1", None, "b"),
            ("11ème SM", "11E", Some("SM"), ""),
            ("11e Sciences Expérimentales 2", "11E", Some("SE"), "2"),
            ("12ème année SS B", "12E", Some("SS"), "b"),
            ("Tle SM", "TERMINALE", Some("SM"), ""),
            ("TSE", "TERMINALE", Some("SE"), ""),
            ("Terminale", "TERMINALE", None, ""),
            ("13ème année SM", "TERMINALE", Some("SM"), ""),
            ("Petite section", "PS", None, ""),
            // La série n'existe qu'au lycée.
            ("9ème SM", "9E", None, "sm"),
        ] {
            assert_eq!(lu(t), Some((niveau, serie, suite.to_owned())), "{t}");
        }
        for t in ["", "A", "1", "3 B", "14ème", "0", "Remarques", "Tableau"] {
            assert_eq!(lu(t).map(|x| x.0), None, "{t}");
        }
    }

    /// D-108 : la 13ème année est toujours la Terminale, de quelque façon qu'on l'écrive.
    #[test]
    fn la_13eme_est_toujours_la_terminale() {
        for t in [
            "13",
            "13e",
            "13è",
            "13ème",
            "13 ème",
            "13EME",
            "13ième",
            "13°",
            "13ème année",
            "13ÈME ANNÉE",
            "13 année",
            "Classe de 13ème",
            "Treizième année",
            "Terminale (13ème année)",
            "13ème année (Terminale)",
            "13ème / Tle",
            "Tle 13",
            "Terminales",
        ] {
            assert_eq!(lu(t), Some(("TERMINALE", None, String::new())), "{t}");
            for (serie, code) in [("SM", "SM"), ("Sciences Sociales", "SS"), ("SE", "SE")] {
                for suite in ["", "A", "2"] {
                    let t = format!("{t} {serie} {suite}");
                    assert_eq!(
                        lu(&t),
                        Some(("TERMINALE", Some(code), suite.to_lowercase())),
                        "{t}"
                    );
                }
            }
        }
        assert_eq!(
            lu("Tle SM 13ème"),
            Some(("TERMINALE", Some("SM"), String::new()))
        );
        // Redire le niveau n'est pas nommer la classe ; un numéro ou « ter » la nomment.
        for (t, niveau, suite) in [
            ("CM2 (6ème année) A", "CM2", "a"),
            ("6ème année CM2 B", "CM2", "b"),
            ("7ème 7", "7E", "7"),
            ("7ème ter", "7E", "ter"),
            ("13ème ter", "TERMINALE", "ter"),
            ("7ème 2ème groupe", "7E", "2emegroupe"),
        ] {
            assert_eq!(lu(t), Some((niveau, None, suite.to_owned())), "{t}");
        }
        // Deux années à la fois : la personne choisit.
        assert_eq!(lu("12ème et 13ème"), None);
        assert_eq!(lu("12ème-13ème"), None);

        for (nom, niveau, ailleurs) in [
            ("13ème SM", "12E", true),
            ("13e année A", "7E", true),
            ("13ème SM", "TERMINALE", false),
            ("Terminale SM", "TERMINALE", false),
            ("12ème SM", "12E", false),
            ("7ème 13", "7E", false),
        ] {
            assert_eq!(treizieme_ailleurs(nom, niveau), ailleurs, "{nom} {niveau}");
        }
    }

    #[test]
    fn une_13eme_s_ecrit_tle() {
        for (ecrit, nom) in [
            ("13ème SM A", "Tle SM A"),
            ("13ème année SM A", "Tle SM A"),
            ("13ÈME ANNÉE SM", "Tle SM"),
            ("13e", "Tle"),
            ("13è année (Terminale) SE 2", "Tle SE 2"),
            ("13ème-SM-A", "Tle SM-A"),
            ("Treizième année Sciences Sociales", "Tle Sciences Sociales"),
            ("13ème Mandela", "Tle Mandela"),
            // Le nom que l'école a choisi, sans 13ème, reste le sien.
            ("Terminale SM A", "Terminale SM A"),
            ("Tle SM 13", "Tle SM 13"),
            ("Les Étoiles", "Les Étoiles"),
        ] {
            assert_eq!(nom_de_terminale(ecrit), nom, "{ecrit}");
        }
    }

    #[test]
    fn le_nom_d_une_feuille_ne_dit_que_la_classe() {
        assert!(lire_classe_seule("CM2 A").is_some());
        assert!(lire_classe_seule("7ème année").is_some());
        for t in [
            "Feuil1",
            "Terrain",
            "Termes de référence",
            "2026-2027",
            "12 mars 2026",
        ] {
            assert_eq!(lire_classe_seule(t), None, "{t}");
        }
        assert_eq!(lire_serie("Sciences sociales"), Some("SS"));
        assert_eq!(lire_serie("se"), Some("SE"));
        assert_eq!(lire_serie("seconde"), None);
    }
}
