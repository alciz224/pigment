//! L'appel, les absences et les retards (section 12 de la référence ; `core/assiduite.py`).
//!
//! Trois idées commandent tout (D49, D58) :
//! - **on n'enregistre que ce qui manque** : aucune ligne « présent » ;
//! - l'appel est **l'état complet** du moment appelé : un élève qui n'y figure plus était là ;
//! - les compteurs sont **toujours en demi-journées**, quel que soit le mode.

use std::collections::BTreeSet;
use std::hash::Hash;

use time::Time;

use crate::enums::{
    DemiJournee, ModeAppel, MomentAppel, StatutAbsence, TypeAbsence, TypeAbsenceEnseignant,
};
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

// --- Justifier (D50, D51) ---------------------------------------------------------------

/// Ce qui permet de trancher un justificatif.
#[derive(Debug, Clone, Copy)]
pub struct Justification {
    pub actuel: StatutAbsence,
    pub nouveau: StatutAbsence,
    pub motif_donne: bool,
    pub justificatif_donne: bool,
    /// Jours écoulés depuis l'absence.
    pub jours_ecoules: i64,
    pub delai_jours: i16,
    pub droit_hors_delai: bool,
}

/// Accepter, mettre en attente ou refuser un justificatif (référence `peut_justifier`).
/// La clôture de la période est vérifiée par la base (`PERIODE_CLOTUREE`).
pub fn verifier_justification(j: Justification) -> Result<(), RefusScolarite> {
    if j.nouveau == StatutAbsence::NonJustifiee {
        return Err(regle(
            "ABSENCE_DEJA_DECIDEE",
            "Une absence ne redevient pas « non justifiée » : refuser le justificatif, ce qui reste tracé.",
        ));
    }
    if matches!(
        j.nouveau,
        StatutAbsence::EnAttente | StatutAbsence::Justifiee
    ) && !j.motif_donne
    {
        return Err(refus(
            "MOTIF_REQUIS",
            "Dire pourquoi l'élève était absent : maladie, décès, convocation…",
        ));
    }
    if j.nouveau == StatutAbsence::Justifiee && !j.justificatif_donne {
        return Err(refus(
            "JUSTIFICATIF_REQUIS",
            "Dire ce qui a été présenté : certificat, mot du tuteur, convocation…",
        ));
    }
    if j.jours_ecoules > i64::from(j.delai_jours) && !j.droit_hors_delai {
        return Err(RefusScolarite {
            code: "DELAI_DEPASSE",
            message: format!(
                "Le délai de justification de l'école est passé ({} jours écoulés, délai de {}) : seul le directeur peut encore trancher.",
                j.jours_ecoules, j.delai_jours
            ),
            saisie: false,
        });
    }
    if j.actuel == j.nouveau {
        return Err(regle("DEJA_DECIDEE", "Cette absence a déjà ce statut."));
    }
    Ok(())
}

// --- Dispenses (D54) -----------------------------------------------------------------------

/// Une dispense : des dates dans l'ordre et un motif (la base vérifie l'inscription et le
/// programme).
pub fn verifier_dispense(
    debut: time::Date,
    fin: time::Date,
    motif: &str,
) -> Result<(), RefusScolarite> {
    if fin < debut {
        return Err(refus(
            "DATES_INVERSEES",
            "La fin d'une dispense vient après son début.",
        ));
    }
    if motif.trim().is_empty() {
        return Err(refus("MOTIF_REQUIS", "Dire pourquoi l'élève est dispensé."));
    }
    Ok(())
}

// --- Enseignants (D55) ---------------------------------------------------------------------

/// L'absence ou le retard d'un enseignant : un retard se compte en minutes, rien d'autre.
pub fn verifier_absence_enseignant(
    genre: TypeAbsenceEnseignant,
    minutes_retard: Option<i16>,
) -> Result<(), RefusScolarite> {
    match (genre, minutes_retard) {
        (TypeAbsenceEnseignant::Retard, Some(m)) if m > 0 => Ok(()),
        (TypeAbsenceEnseignant::Retard, _) => Err(refus(
            "MINUTES_RETARD_REQUISES",
            "Un retard est un nombre de minutes positif.",
        )),
        (TypeAbsenceEnseignant::Absence, Some(_)) => Err(refus(
            "MINUTES_RETARD_INTERDITES",
            "Seul un retard se compte en minutes.",
        )),
        (TypeAbsenceEnseignant::Absence, None) => Ok(()),
    }
}

/// La direction tranche le justificatif d'un enseignant : ni délai, ni période.
pub fn verifier_decision_enseignant(
    actuel: StatutAbsence,
    nouveau: StatutAbsence,
    motif_donne: bool,
) -> Result<(), RefusScolarite> {
    verifier_justification(Justification {
        actuel,
        nouveau,
        motif_donne,
        justificatif_donne: true,
        jours_ecoules: 0,
        delai_jours: 0,
        droit_hors_delai: true,
    })
    .map_err(|e| match e.code {
        "MOTIF_REQUIS" => refus(
            "MOTIF_REQUIS",
            "Dire pourquoi l'enseignant était absent : maladie, convocation…",
        ),
        _ => e,
    })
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

    #[test]
    fn justifier_dans_l_ordre() {
        use StatutAbsence::*;
        let base = Justification {
            actuel: NonJustifiee,
            nouveau: Justifiee,
            motif_donne: true,
            justificatif_donne: true,
            jours_ecoules: 3,
            delai_jours: 7,
            droit_hors_delai: false,
        };
        let code = |j: Justification| verifier_justification(j).expect_err("refus").code;
        assert!(verifier_justification(base).is_ok());
        assert_eq!(
            code(Justification {
                nouveau: NonJustifiee,
                ..base
            }),
            "ABSENCE_DEJA_DECIDEE"
        );
        assert_eq!(
            code(Justification {
                motif_donne: false,
                ..base
            }),
            "MOTIF_REQUIS"
        );
        assert_eq!(
            code(Justification {
                justificatif_donne: false,
                ..base
            }),
            "JUSTIFICATIF_REQUIS"
        );
        // Refuser se fait sans motif ni justificatif.
        assert!(
            verifier_justification(Justification {
                nouveau: Refusee,
                motif_donne: false,
                justificatif_donne: false,
                ..base
            })
            .is_ok()
        );
        // Le délai : le jour même du délai passe, le lendemain non, sauf droit hors délai.
        assert!(
            verifier_justification(Justification {
                jours_ecoules: 7,
                ..base
            })
            .is_ok()
        );
        assert_eq!(
            code(Justification {
                jours_ecoules: 8,
                ..base
            }),
            "DELAI_DEPASSE"
        );
        assert!(
            verifier_justification(Justification {
                jours_ecoules: 8,
                droit_hors_delai: true,
                ..base
            })
            .is_ok()
        );
        assert_eq!(
            code(Justification {
                actuel: Justifiee,
                ..base
            }),
            "DEJA_DECIDEE"
        );
        // En attente : un motif suffit.
        assert!(
            verifier_justification(Justification {
                nouveau: EnAttente,
                justificatif_donne: false,
                ..base
            })
            .is_ok()
        );
    }

    #[test]
    fn dispenses_et_enseignants() {
        use TypeAbsenceEnseignant as T;
        use time::macros::date;
        let d = date!(2026 - 11 - 02);
        assert!(verifier_dispense(d, d, "Certificat du médecin").is_ok());
        assert_eq!(
            verifier_dispense(d, date!(2026 - 11 - 01), "x")
                .expect_err("dates")
                .code,
            "DATES_INVERSEES"
        );
        assert_eq!(
            verifier_dispense(d, d, "  ").expect_err("motif").code,
            "MOTIF_REQUIS"
        );
        assert!(verifier_absence_enseignant(T::Absence, None).is_ok());
        assert!(verifier_absence_enseignant(T::Retard, Some(15)).is_ok());
        assert_eq!(
            verifier_absence_enseignant(T::Retard, None)
                .expect_err("minutes")
                .code,
            "MINUTES_RETARD_REQUISES"
        );
        assert_eq!(
            verifier_absence_enseignant(T::Absence, Some(5))
                .expect_err("minutes")
                .code,
            "MINUTES_RETARD_INTERDITES"
        );
        assert!(
            verifier_decision_enseignant(
                StatutAbsence::NonJustifiee,
                StatutAbsence::Refusee,
                false
            )
            .is_ok()
        );
        assert_eq!(
            verifier_decision_enseignant(
                StatutAbsence::NonJustifiee,
                StatutAbsence::Justifiee,
                false
            )
            .expect_err("motif")
            .code,
            "MOTIF_REQUIS"
        );
    }
}
