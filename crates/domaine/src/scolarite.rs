//! Règles de la scolarité : état civil, matricule, départs, homonymes, contact principal
//! (référence `server/core/eleves.py`, `server/core/repartition.py`).

use time::{Date, Month};
use uuid::Uuid;

use crate::enums::StatutInscription;
use crate::texte::cle_de_comparaison;

/// Un refus d'une règle de la scolarité, avec un code stable et un message lisible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusScolarite {
    pub code: &'static str,
    pub message: String,
    /// Une valeur saisie est fausse (date, statut), plutôt qu'une règle qui refuse.
    pub saisie: bool,
}

fn refus(code: &'static str, message: impl Into<String>) -> RefusScolarite {
    RefusScolarite {
        code,
        message: message.into(),
        saisie: false,
    }
}

fn saisie(code: &'static str, message: impl Into<String>) -> RefusScolarite {
    RefusScolarite {
        saisie: true,
        ..refus(code, message)
    }
}

/// Un signalement qui n'empêche pas l'opération.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Avertissement {
    pub code: &'static str,
    pub message: String,
}

/// La plus ancienne date de naissance admise (exclue) : garde-fou contre les fautes de
/// frappe, aussi tenu par la base (`eleve_date_naissance_plausible`, point 5 validé).
pub const NAISSANCE_APRES: Date = match Date::from_calendar_date(1950, Month::January, 1) {
    Ok(d) => d,
    Err(_) => panic!("date fixe"),
};

/// D20 : la date de naissance est facultative (un enfant sans acte s'inscrit), mais on le
/// signale ; une date dans le futur ou avant 1950 est une faute de frappe.
pub fn verifier_naissance(
    date: Option<Date>,
    aujourd_hui: Date,
) -> Result<Option<Avertissement>, RefusScolarite> {
    match date {
        None => Ok(Some(Avertissement {
            code: "DATE_NAISSANCE_MANQUANTE",
            message: "Date de naissance manquante : à compléter avant les examens.".into(),
        })),
        Some(d) if d > aujourd_hui => Err(saisie(
            "DATE_NAISSANCE_FUTURE",
            "La date de naissance est dans le futur.",
        )),
        Some(d) if d <= NAISSANCE_APRES => Err(saisie(
            "DATE_NAISSANCE_INVALIDE",
            "Date de naissance invalide : vérifier l'année.",
        )),
        Some(_) => Ok(None),
    }
}

/// D85, D86 : le préfixe du matricule est l'année d'entrée (« 2026-2027 » → « 2026 »).
pub fn prefixe_matricule(libelle_annee: &str) -> &str {
    libelle_annee
        .split('-')
        .next()
        .unwrap_or(libelle_annee)
        .trim()
}

/// Le matricule par défaut : `2026-0451`. Au-delà de 9999, le numéro s'allonge.
pub fn matricule(prefixe: &str, numero: i32) -> String {
    format!("{prefixe}-{numero:04}")
}

/// La date d'entrée tombe dans l'année scolaire.
pub fn verifier_entree(entree: Date, debut: Date, fin: Date) -> Result<(), RefusScolarite> {
    if entree < debut || entree > fin {
        return Err(saisie(
            "DATE_HORS_ANNEE",
            "La date d'entrée doit tomber dans l'année scolaire.",
        ));
    }
    Ok(())
}

/// Ce qu'il faut savoir d'une inscription pour la faire partir.
#[derive(Debug, Clone, Copy)]
pub struct Depart {
    pub actuel: StatutInscription,
    pub nouveau: StatutInscription,
    pub date_sortie: Option<Date>,
    pub date_entree: Date,
    pub debut_annee: Date,
    pub fin_annee: Date,
}

/// D22 : seule une inscription en cours part ; un départ est daté, dans l'année et pas
/// avant l'entrée. On ne revient pas d'un départ : on réinscrit (référence
/// `peut_changer_de_statut`). Rend la date de sortie.
pub fn peut_partir(d: Depart) -> Result<Date, RefusScolarite> {
    if d.actuel != StatutInscription::Inscrit {
        return Err(refus(
            "INSCRIPTION_CLOSE",
            "Cette inscription est close : elle ne change plus. Pour un retour, réinscrire l'élève.",
        ));
    }
    if d.nouveau == StatutInscription::Inscrit {
        return Err(saisie(
            "STATUT_INVALIDE",
            "Un départ est un transfert, un abandon ou une exclusion.",
        ));
    }
    let Some(sortie) = d.date_sortie else {
        return Err(saisie(
            "DATE_SORTIE_MANQUANTE",
            "Un départ se date : indiquer le jour où l'élève est parti.",
        ));
    };
    if sortie < d.debut_annee || sortie > d.fin_annee {
        return Err(saisie(
            "DATE_HORS_ANNEE",
            "La date de départ doit tomber dans l'année scolaire.",
        ));
    }
    if sortie < d.date_entree {
        return Err(saisie(
            "SORTIE_AVANT_ENTREE",
            "La date de départ vient après la date d'entrée.",
        ));
    }
    Ok(sortie)
}

/// Un élève présent dans une classe, dans l'ordre où il y a été réparti.
#[derive(Debug, Clone)]
pub struct EleveDeClasse {
    pub inscription: Uuid,
    pub nom: String,
    pub prenom: String,
}

/// D87, D88 : les homonymes d'une classe (même nom et même prénom, sans accents ni
/// majuscules) reçoivent **tous** un numéro, dans l'ordre de répartition ; les autres
/// n'en ont pas. Rend le numéro de chaque inscription, dans l'ordre reçu.
pub fn attribuer_les_suffixes(eleves: &[EleveDeClasse]) -> Vec<(Uuid, Option<i16>)> {
    let cles: Vec<(String, String)> = eleves
        .iter()
        .map(|e| (cle_de_comparaison(&e.nom), cle_de_comparaison(&e.prenom)))
        .collect();
    eleves
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let meme = |j: &usize| cles[*j] == cles[i];
            let total = (0..cles.len()).filter(meme).count();
            let rang = (0..=i).filter(meme).count();
            let suffixe = (total > 1).then(|| i16::try_from(rang).unwrap_or(i16::MAX));
            (e.inscription, suffixe)
        })
        .collect()
}

/// D146 : pas de répartition sans un contact principal.
pub fn exiger_contact_principal(a_un_contact: bool) -> Result<(), RefusScolarite> {
    if a_un_contact {
        Ok(())
    } else {
        Err(refus(
            "CONTACT_PRINCIPAL_MANQUANT",
            "Désigner le contact principal de l'élève avant de le placer dans une classe.",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn naissance() {
        let jour = date!(2026 - 12 - 20);
        assert_eq!(
            verifier_naissance(None, jour)
                .expect("acceptée")
                .expect("avertie")
                .code,
            "DATE_NAISSANCE_MANQUANTE"
        );
        assert_eq!(
            verifier_naissance(Some(date!(2015 - 03 - 02)), jour).expect("acceptée"),
            None
        );
        assert_eq!(
            verifier_naissance(Some(date!(2026 - 12 - 21)), jour)
                .expect_err("future")
                .code,
            "DATE_NAISSANCE_FUTURE"
        );
        assert_eq!(
            verifier_naissance(Some(date!(1950 - 01 - 01)), jour)
                .expect_err("trop ancienne")
                .code,
            "DATE_NAISSANCE_INVALIDE"
        );
        assert!(verifier_naissance(Some(date!(1950 - 01 - 02)), jour).is_ok());
    }

    #[test]
    fn matricule_par_defaut() {
        assert_eq!(prefixe_matricule("2026-2027"), "2026");
        assert_eq!(matricule("2026", 451), "2026-0451");
        assert_eq!(matricule("2026", 1), "2026-0001");
        assert_eq!(matricule("2026", 12345), "2026-12345");
    }

    fn depart(nouveau: StatutInscription, sortie: Option<Date>) -> Depart {
        Depart {
            actuel: StatutInscription::Inscrit,
            nouveau,
            date_sortie: sortie,
            date_entree: date!(2026 - 11 - 02),
            debut_annee: date!(2026 - 10 - 01),
            fin_annee: date!(2027 - 06 - 30),
        }
    }

    #[test]
    fn departs() {
        use StatutInscription::*;
        let ok = depart(Abandon, Some(date!(2027 - 01 - 15)));
        assert_eq!(peut_partir(ok).expect("accepté"), date!(2027 - 01 - 15));
        let code = |d| peut_partir(d).expect_err("refusé").code;
        assert_eq!(code(depart(Exclu, None)), "DATE_SORTIE_MANQUANTE");
        assert_eq!(
            code(depart(Inscrit, Some(date!(2027 - 01 - 15)))),
            "STATUT_INVALIDE"
        );
        assert_eq!(
            code(depart(Transfere, Some(date!(2027 - 07 - 01)))),
            "DATE_HORS_ANNEE"
        );
        assert_eq!(
            code(depart(Transfere, Some(date!(2026 - 10 - 15)))),
            "SORTIE_AVANT_ENTREE"
        );
        let close = Depart {
            actuel: Abandon,
            ..ok
        };
        assert_eq!(code(close), "INSCRIPTION_CLOSE");
        assert!(peut_partir(depart(Transfere, Some(date!(2026 - 11 - 02)))).is_ok());
    }

    #[test]
    fn entree() {
        let (d, f) = (date!(2026 - 10 - 01), date!(2027 - 06 - 30));
        assert!(verifier_entree(d, d, f).is_ok());
        assert!(verifier_entree(f, d, f).is_ok());
        assert_eq!(
            verifier_entree(date!(2026 - 09 - 30), d, f)
                .expect_err("avant")
                .code,
            "DATE_HORS_ANNEE"
        );
    }

    fn eleve(n: u128, nom: &str, prenom: &str) -> EleveDeClasse {
        EleveDeClasse {
            inscription: Uuid::from_u128(n),
            nom: nom.into(),
            prenom: prenom.into(),
        }
    }

    #[test]
    fn homonymes_tous_numerotes_dans_l_ordre() {
        let classe = [
            eleve(1, "Bah", "Mamadou"),
            eleve(2, "Diallo", "Aïssatou"),
            eleve(3, "BAH", "Mamadou"),
            eleve(4, "Diallo", "Aissatou"),
            eleve(5, "Bah", " mamadou "),
            eleve(6, "Bah", "Mamadou Saliou"),
        ];
        let suffixes: Vec<Option<i16>> = attribuer_les_suffixes(&classe)
            .into_iter()
            .map(|(_, s)| s)
            .collect();
        assert_eq!(
            suffixes,
            [Some(1), Some(1), Some(2), Some(2), Some(3), None]
        );
    }

    #[test]
    fn un_seul_homonyme_restant_perd_son_numero() {
        let classe = [eleve(1, "Bah", "Mamadou"), eleve(2, "Camara", "Fodé")];
        assert!(
            attribuer_les_suffixes(&classe)
                .iter()
                .all(|(_, s)| s.is_none())
        );
    }

    #[test]
    fn contact_principal() {
        assert!(exiger_contact_principal(true).is_ok());
        assert_eq!(
            exiger_contact_principal(false).expect_err("refusé").code,
            "CONTACT_PRINCIPAL_MANQUANT"
        );
    }
}
