//! L'appel, les absences et les retards (section 12 de la référence ; `core/assiduite.py`).
//!
//! Trois idées commandent tout (D49, D58) :
//! - **on n'enregistre que ce qui manque** : aucune ligne « présent » ;
//! - l'appel est **l'état complet** du moment appelé : un élève qui n'y figure plus était là ;
//! - les compteurs sont **toujours en demi-journées**, quel que soit le mode.

use std::collections::BTreeSet;
use std::hash::Hash;

use time::Time;

use crate::enums::{DemiJournee, ModeAppel, MomentAppel, TypeAbsence};
use crate::scolarite::RefusScolarite;

fn refus(code: &'static str, message: &str) -> RefusScolarite {
    RefusScolarite {
        code,
        message: message.to_owned(),
        saisie: true,
    }
}

fn regle(code: &'static str, message: &str) -> RefusScolarite {
    RefusScolarite {
        code,
        message: message.to_owned(),
        saisie: false,
    }
}

/// Le moment appelé est-il celui du mode de l'année (D49, D59) ?
pub fn verifier_moment(
    mode: ModeAppel,
    demi: DemiJournee,
    cours_donne: bool,
    moment: Option<MomentAppel>,
) -> Result<(), RefusScolarite> {
    match mode {
        ModeAppel::Journee => {
            if demi != DemiJournee::Journee || cours_donne || moment.is_none() {
                return Err(regle(
                    "MODE_APPEL_AUTRE",
                    "En ce moment, l'appel se fait pour la journée entière (un appel, et si l'école le veut un second en fin de journée).",
                ));
            }
        }
        ModeAppel::Cours => {
            if demi == DemiJournee::Journee || !cours_donne || moment.is_some() {
                return Err(regle(
                    "MODE_APPEL_AUTRE",
                    "Cette année, l'appel se fait à chaque cours : indiquer le cours, le matin ou l'après-midi.",
                ));
            }
        }
        ModeAppel::DemiJournee => {
            if demi == DemiJournee::Journee || cours_donne || moment.is_some() {
                return Err(regle(
                    "MODE_APPEL_AUTRE",
                    "Cette année, l'appel se fait le matin et l'après-midi, pour la demi-journée entière.",
                ));
            }
        }
    }
    Ok(())
}

/// Une ligne de l'appel : un élève qui manque, tel qu'il est signalé.
pub fn verifier_ligne(
    mode: ModeAppel,
    genre: TypeAbsence,
    minutes_retard: Option<i16>,
    heure_depart: Option<Time>,
) -> Result<(), RefusScolarite> {
    if mode == ModeAppel::Journee {
        // Retard et départ se déduisent des deux appels quand les deux sont faits (D59) :
        // on ne signale que les absents, sans durée.
        if genre != TypeAbsence::Absence || minutes_retard.is_some() || heure_depart.is_some() {
            return Err(refus(
                "TYPE_DEDUIT",
                "Dans l'appel de la journée, on coche seulement les absents : retards et départs se déduisent du second appel, s'il est fait.",
            ));
        }
        return Ok(());
    }
    match (genre, minutes_retard) {
        (TypeAbsence::Retard, None) => {
            return Err(refus(
                "MINUTES_RETARD_REQUISES",
                "Un retard se compte en minutes.",
            ));
        }
        (TypeAbsence::Retard, Some(m)) if m <= 0 => {
            return Err(refus(
                "MINUTES_RETARD_REQUISES",
                "Un retard est un nombre de minutes positif.",
            ));
        }
        (TypeAbsence::Retard, Some(_)) => {}
        (_, Some(_)) => {
            return Err(refus(
                "MINUTES_RETARD_INTERDITES",
                "Seul un retard se compte en minutes.",
            ));
        }
        (_, None) => {}
    }
    if heure_depart.is_some() && genre != TypeAbsence::DepartAnticipe {
        return Err(refus(
            "HEURE_DEPART_INTERDITE",
            "Seul un départ anticipé porte une heure de départ.",
        ));
    }
    Ok(())
}

/// Ce que les deux appels de la journée disent d'un élève, quand les deux sont faits (D59).
/// Un appel seul est définitif : ses absents le sont pour la journée (D-030).
///
/// | Début | Fin | Situation |
/// |---|---|---|
/// | absent | présent | arrivé en retard |
/// | présent | absent | parti avant la fin |
/// | absent | absent | absent toute la journée (2 demi-journées) |
///
/// Présent aux deux : rien n'est inscrit.
pub fn deduire_la_journee<T: Ord + Copy + Hash>(
    absents_au_debut: &BTreeSet<T>,
    absents_a_la_fin: &BTreeSet<T>,
) -> Vec<(T, TypeAbsence)> {
    absents_au_debut
        .union(absents_a_la_fin)
        .map(|id| {
            let genre = match (absents_au_debut.contains(id), absents_a_la_fin.contains(id)) {
                (true, true) => TypeAbsence::Absence,
                (true, false) => TypeAbsence::Retard,
                _ => TypeAbsence::DepartAnticipe,
            };
            (*id, genre)
        })
        .collect()
}

/// Ce qu'un appel du début de journée a laissé : les lignes `absence` et `retard` de la
/// journée sont les élèves absents au début (un retard est un absent du début revenu ensuite).
pub fn absent_au_debut(genre: TypeAbsence) -> bool {
    matches!(genre, TypeAbsence::Absence | TypeAbsence::Retard)
}

/// Ce qu'un appel de fin de journée a laissé : les lignes `absence` et `depart_anticipe`
/// sont les élèves absents à la fin.
pub fn absent_a_la_fin(genre: TypeAbsence) -> bool {
    matches!(genre, TypeAbsence::Absence | TypeAbsence::DepartAnticipe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moment_selon_le_mode() {
        use DemiJournee::*;
        use ModeAppel as M;
        assert!(verifier_moment(M::DemiJournee, Matin, false, None).is_ok());
        assert!(verifier_moment(M::DemiJournee, Journee, false, None).is_err());
        assert!(verifier_moment(M::DemiJournee, Matin, true, None).is_err());
        assert!(verifier_moment(M::Cours, ApresMidi, true, None).is_ok());
        assert!(verifier_moment(M::Cours, ApresMidi, false, None).is_err());
        assert!(verifier_moment(M::Journee, Journee, false, Some(MomentAppel::Fin)).is_ok());
        assert!(verifier_moment(M::Journee, Journee, false, None).is_err());
        assert!(verifier_moment(M::Journee, Matin, false, Some(MomentAppel::Debut)).is_err());
        let e = verifier_moment(M::Cours, Journee, true, None).expect_err("refus attendu");
        assert_eq!(e.code, "MODE_APPEL_AUTRE");
    }

    #[test]
    fn lignes() {
        use TypeAbsence::*;
        let m = ModeAppel::DemiJournee;
        let midi = Time::from_hms(12, 0, 0).expect("midi");
        assert!(verifier_ligne(m, Absence, None, None).is_ok());
        assert!(verifier_ligne(m, Retard, Some(10), None).is_ok());
        assert_eq!(
            verifier_ligne(m, Retard, None, None)
                .expect_err("refus attendu")
                .code,
            "MINUTES_RETARD_REQUISES"
        );
        assert_eq!(
            verifier_ligne(m, Retard, Some(0), None)
                .expect_err("refus attendu")
                .code,
            "MINUTES_RETARD_REQUISES"
        );
        assert_eq!(
            verifier_ligne(m, Absence, Some(5), None)
                .expect_err("refus attendu")
                .code,
            "MINUTES_RETARD_INTERDITES"
        );
        assert!(verifier_ligne(m, DepartAnticipe, None, Some(midi)).is_ok());
        assert_eq!(
            verifier_ligne(m, Absence, None, Some(midi))
                .expect_err("refus attendu")
                .code,
            "HEURE_DEPART_INTERDITE"
        );
        let j = ModeAppel::Journee;
        assert!(verifier_ligne(j, Absence, None, None).is_ok());
        assert_eq!(
            verifier_ligne(j, Retard, Some(5), None)
                .expect_err("refus attendu")
                .code,
            "TYPE_DEDUIT"
        );
    }

    #[test]
    fn deduction_des_deux_appels() {
        // 1 absent aux deux, 2 absent au début seulement, 3 absent à la fin seulement.
        let debut: BTreeSet<u8> = [1, 2].into();
        let fin: BTreeSet<u8> = [1, 3].into();
        assert_eq!(
            deduire_la_journee(&debut, &fin),
            vec![
                (1, TypeAbsence::Absence),
                (2, TypeAbsence::Retard),
                (3, TypeAbsence::DepartAnticipe)
            ]
        );
        assert!(deduire_la_journee::<u8>(&BTreeSet::new(), &BTreeSet::new()).is_empty());
        assert!(absent_au_debut(TypeAbsence::Retard));
        assert!(!absent_au_debut(TypeAbsence::DepartAnticipe));
        assert!(absent_a_la_fin(TypeAbsence::DepartAnticipe));
        assert!(!absent_a_la_fin(TypeAbsence::Retard));
    }
}
