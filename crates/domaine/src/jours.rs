//! Les jours sans cours (D171, D172, D175) : ce qui se dit de leurs dates et de leurs motifs, et
//! les fêtes que l'on propose à l'école, jamais imposées (D-092).

use time::{Date, Duration, Month};

use crate::enums::MotifJourSansCours;
use crate::texte::cle_de_comparaison;

const JOURS: [&str; 7] = [
    "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
];
const MOIS: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

/// « vendredi 2 octobre 2026 », « jeudi 1er janvier 2026 ».
pub fn jour_en_lettres(d: Date) -> String {
    format!("{} {}", sans_annee(d), d.year())
}

fn sans_annee(d: Date) -> String {
    let n = match d.day() {
        1 => "1er".to_owned(),
        n => n.to_string(),
    };
    format!(
        "{} {n} {}",
        JOURS[usize::from(d.weekday().number_days_from_monday())],
        MOIS[usize::from(u8::from(d.month())) - 1]
    )
}

/// « le vendredi 2 octobre 2026 », « du samedi 19 décembre 2026 au dimanche 3 janvier 2027 ».
pub fn dates_en_lettres(du: Date, au: Date) -> String {
    if du == au {
        format!("le {}", jour_en_lettres(du))
    } else if du.year() == au.year() {
        format!("du {} au {}", sans_annee(du), jour_en_lettres(au))
    } else {
        format!("du {} au {}", jour_en_lettres(du), jour_en_lettres(au))
    }
}

/// Les jours de l'intervalle qui ne sont pas des jours de repos (1 = lundi, 7 = dimanche).
pub fn jours_ouvrables(du: Date, au: Date, repos: &[i16]) -> impl Iterator<Item = Date> {
    let repos = repos.to_vec();
    std::iter::successors(Some(du), |d| d.next_day())
        .take_while(move |d| *d <= au)
        .filter(move |d| !repos.contains(&i16::from(d.weekday().number_from_monday())))
}

/// Les fériés et les vacances reviennent d'une année à l'autre ; le reste, non (référence § 14).
pub fn revient(motif: MotifJourSansCours) -> bool {
    matches!(
        motif,
        MotifJourSansCours::Ferie | MotifJourSansCours::Vacances
    )
}

/// Le dimanche de Pâques (calendrier grégorien, calcul de Meeus).
pub fn paques(annee: i32) -> Option<Date> {
    let a = annee % 19;
    let (b, c) = (annee / 100, annee % 100);
    let (d, e) = (b / 4, b % 4);
    let g = (8 * b + 13) / 25;
    let h = (19 * a + b - d - g + 15) % 30;
    let (i, k) = (c / 4, c % 4);
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let n = h + l - 7 * m + 114;
    let mois = Month::try_from(u8::try_from(n / 31).ok()?).ok()?;
    Date::from_calendar_date(annee, mois, u8::try_from(n % 31 + 1).ok()?).ok()
}

#[derive(Debug, Clone, Copy)]
enum Quand {
    Fixe(Month, u8),
    LundiDePaques,
    /// Suit la lune : l'école met la date quand elle est annoncée.
    Annoncee,
}

/// Une fête proposée ; les mots qui la reconnaissent quand l'école l'écrit autrement.
struct Fete {
    libelle: &'static str,
    quand: Quand,
    mots: &'static [&'static str],
}

/// **[HYPOTHÈSE]** la liste usuelle des fêtes chômées en Guinée.
const FETES: [Fete; 11] = [
    Fete {
        libelle: "Fête de l'indépendance",
        quand: Quand::Fixe(Month::October, 2),
        mots: &["independance", "2 octobre"],
    },
    Fete {
        libelle: "Noël",
        quand: Quand::Fixe(Month::December, 25),
        mots: &["noel"],
    },
    Fete {
        libelle: "Jour de l'an",
        quand: Quand::Fixe(Month::January, 1),
        mots: &["jour de l'an", "nouvel an", "1er janvier"],
    },
    Fete {
        libelle: "Lundi de Pâques",
        quand: Quand::LundiDePaques,
        mots: &["paques"],
    },
    Fete {
        libelle: "Fête du travail",
        quand: Quand::Fixe(Month::May, 1),
        mots: &["travail", "1er mai"],
    },
    Fete {
        libelle: "Journée de l'Afrique",
        quand: Quand::Fixe(Month::May, 25),
        mots: &["afrique", "africaine", "25 mai"],
    },
    Fete {
        libelle: "Assomption",
        quand: Quand::Fixe(Month::August, 15),
        mots: &["assomption"],
    },
    Fete {
        libelle: "Maouloud",
        quand: Quand::Annoncee,
        mots: &["maouloud", "mawlid"],
    },
    Fete {
        libelle: "Nuit du destin",
        quand: Quand::Annoncee,
        mots: &["destin", "laylat"],
    },
    Fete {
        libelle: "Fête du Ramadan",
        quand: Quand::Annoncee,
        mots: &["ramadan", "korite", "fitr"],
    },
    Fete {
        libelle: "Tabaski",
        quand: Quand::Annoncee,
        mots: &["tabaski", "adha", "kebir"],
    },
];

fn fete_de(libelle: &str) -> Option<&'static Fete> {
    let cle = cle_de_comparaison(&libelle.replace('’', "'"));
    FETES
        .iter()
        .find(|f| f.mots.iter().any(|m| cle.contains(&cle_de_comparaison(m))))
}

/// Deux fériés parlent-ils de la même fête (« Korité », « Fête du Ramadan ») ?
pub fn meme_fete(a: &str, b: &str) -> bool {
    match (fete_de(a), fete_de(b)) {
        (Some(x), Some(y)) => x.libelle == y.libelle,
        _ => cle_de_comparaison(a) == cle_de_comparaison(b),
    }
}

/// Cette fête change-t-elle de date d'une année à l'autre ? On ne recopie pas sa date.
pub fn date_mobile(libelle: &str) -> bool {
    fete_de(libelle).is_some_and(|f| !matches!(f.quand, Quand::Fixe(..)))
}

/// Les fêtes d'une année scolaire, avec leur date quand on la connaît.
pub fn fetes(du: Date, au: Date) -> Vec<(&'static str, Option<Date>)> {
    let mut liste = Vec::new();
    for f in &FETES {
        if matches!(f.quand, Quand::Annoncee) {
            liste.push((f.libelle, None));
            continue;
        }
        for an in du.year()..=au.year() {
            let jour = match f.quand {
                Quand::Fixe(mois, jour) => Date::from_calendar_date(an, mois, jour).ok(),
                Quand::LundiDePaques => paques(an).map(|d| d + Duration::days(1)),
                Quand::Annoncee => None,
            };
            if let Some(j) = jour.filter(|j| (du..=au).contains(j)) {
                liste.push((f.libelle, Some(j)));
            }
        }
    }
    // Les fêtes à dater viennent à la fin.
    liste.sort_by_key(|(_, j)| (j.is_none(), *j));
    liste
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn paques_des_annees_connues() {
        for (an, jour) in [
            (2024, date!(2024 - 03 - 31)),
            (2025, date!(2025 - 04 - 20)),
            (2026, date!(2026 - 04 - 05)),
            (2027, date!(2027 - 03 - 28)),
            (2038, date!(2038 - 04 - 25)),
        ] {
            assert_eq!(paques(an), Some(jour));
        }
    }

    #[test]
    fn dates_en_toutes_lettres() {
        assert_eq!(
            dates_en_lettres(date!(2026 - 10 - 02), date!(2026 - 10 - 02)),
            "le vendredi 2 octobre 2026"
        );
        assert_eq!(
            dates_en_lettres(date!(2026 - 12 - 19), date!(2027 - 01 - 01)),
            "du samedi 19 décembre 2026 au vendredi 1er janvier 2027"
        );
        assert_eq!(
            dates_en_lettres(date!(2027 - 03 - 29), date!(2027 - 04 - 02)),
            "du lundi 29 mars au vendredi 2 avril 2027"
        );
    }

    #[test]
    fn les_jours_de_repos_ne_comptent_pas() {
        let n = |repos: &[i16]| {
            jours_ouvrables(date!(2026 - 12 - 19), date!(2027 - 01 - 03), repos).count()
        };
        assert_eq!(n(&[]), 16);
        assert_eq!(n(&[7]), 13);
        assert_eq!(n(&[6, 7]), 10);
    }

    #[test]
    fn les_fetes_d_une_annee_scolaire() {
        let f = fetes(date!(2026 - 10 - 01), date!(2027 - 06 - 30));
        assert_eq!(
            f.iter().filter_map(|(_, j)| *j).collect::<Vec<_>>(),
            vec![
                date!(2026 - 10 - 02),
                date!(2026 - 12 - 25),
                date!(2027 - 01 - 01),
                date!(2027 - 03 - 29),
                date!(2027 - 05 - 01),
                date!(2027 - 05 - 25),
            ]
        );
        assert!(f.iter().any(|(l, j)| *l == "Tabaski" && j.is_none()));
        assert!(!f.iter().any(|(l, _)| *l == "Assomption"));
    }

    #[test]
    fn une_fete_ecrite_autrement() {
        assert!(meme_fete("Korité", "Fête du Ramadan"));
        assert!(meme_fete("Aïd el-Kébir", "TABASKI"));
        assert!(meme_fete("Nouvel an", "Jour de l’an"));
        assert!(!meme_fete("Tabaski", "Maouloud"));
        assert!(meme_fete("Fête du village", "fête du village"));
        assert!(date_mobile("Korité") && date_mobile("Lundi de Pâques"));
        assert!(!date_mobile("Noël") && !date_mobile("Fête du village"));
    }
}
