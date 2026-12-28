//! Évaluations, notes et moyennes (D27 à D33, D40 à D45 ; référence `core/evaluation.py`,
//! `core/moyennes.py`).
//!
//! La formule, dans l'ordre (D41) :
//! 1. chaque note est ramenée sur la base du calendrier (10, 20…) ; « absent » vaut 0 ;
//! 2. par type d'évaluation, moyenne **simple** des notes comptées ;
//! 3. par matière, moyenne pondérée par le **poids des types** (types notés seulement) ;
//! 4. moyenne générale, pondérée par les **coefficients** (matières classées seulement) ;
//! 5. moyenne annuelle, pondérée par le **poids des périodes** (D42) ;
//! 6. arrondi au centième **à l'affichage et au bulletin seulement** : trois arrondis
//!    successifs déplaceraient un rang.
//!
//! Les calculs se font en `f64` : les entrées sont des centièmes (au plus 999,99) et les
//! moyennes des quotients ; l'écart d'un flottant reste très loin du centième, et l'arrondi
//! final, comme l'égalité des rangs, se juge au centième.

use std::collections::BTreeMap;

use time::Date;
use uuid::Uuid;

use crate::annee::Centiemes;
use crate::enums::{DecisionFinAnnee, StatutNote};
use crate::scolarite::RefusScolarite;

fn saisie(code: &'static str, message: String) -> RefusScolarite {
    RefusScolarite {
        code,
        message,
        saisie: true,
    }
}

// --- Notes -----------------------------------------------------------------------------

/// D31, D32, D-021 : une note cohérente avec son statut et le barème. « Absent justifié » et
/// « dispensé » s'appuient sur l'assiduité (D53, D54) : le cœur et la base le vérifient.
pub fn verifier_note(
    statut: StatutNote,
    valeur: Option<Centiemes>,
    note_sur: Centiemes,
) -> Result<(), RefusScolarite> {
    match (statut, valeur) {
        (StatutNote::Notee, None) => Err(saisie(
            "VALEUR_REQUISE",
            "Une note « notée » a une valeur.".into(),
        )),
        (StatutNote::Notee, Some(v)) if v > note_sur => Err(saisie(
            "NOTE_HORS_BAREME",
            format!("La note doit être comprise entre 0 et {note_sur}."),
        )),
        (StatutNote::Notee, Some(_)) => Ok(()),
        (_, Some(_)) => Err(saisie(
            "VALEUR_INTERDITE",
            "Seule une note « notée » a une valeur.".into(),
        )),
        (_, None) => Ok(()),
    }
}

/// Un élève parti en novembre n'a pas passé le devoir de décembre.
pub fn inscrit_a_la_date(jour: Date, entree: Date, sortie: Option<Date>) -> bool {
    entree <= jour && sortie.is_none_or(|s| jour <= s)
}

// --- Moyennes ----------------------------------------------------------------------------

/// Une note telle que le calcul la lit.
#[derive(Debug, Clone, Copy)]
pub struct NoteACompter {
    pub statut: StatutNote,
    pub valeur: Option<Centiemes>,
    pub note_sur: Centiemes,
    pub type_evaluation: Uuid,
    /// Faux : notée et affichée, hors de toute moyenne (ex. examen blanc, D110).
    pub compte: bool,
}

impl NoteACompter {
    /// La note ramenée sur la base ; `None` si elle ne compte pas (D32).
    pub fn ramenee_sur(&self, base: Centiemes) -> Option<f64> {
        if !self.compte {
            return None;
        }
        match self.statut {
            StatutNote::Absent => Some(0.0),
            StatutNote::Notee => self.valeur.map(|v| {
                v.en_centiemes() as f64 / self.note_sur.en_centiemes() as f64
                    * (base.en_centiemes() as f64 / 100.0)
            }),
            _ => None,
        }
    }
}

/// Étapes 2 et 3. `None` : matière **non classée** (aucune note comptée, ou seulement des
/// types sans poids).
pub fn moyenne_de_la_matiere(
    notes: &[NoteACompter],
    poids: &BTreeMap<Uuid, Centiemes>,
    base: Centiemes,
) -> Option<f64> {
    let mut par_type: BTreeMap<Uuid, (f64, u32)> = BTreeMap::new();
    for n in notes {
        if let Some(v) = n.ramenee_sur(base) {
            let e = par_type.entry(n.type_evaluation).or_default();
            e.0 += v;
            e.1 += 1;
        }
    }
    let (mut num, mut den) = (0.0, 0.0);
    for (t, (somme, nombre)) in par_type {
        // Un type sans poids : la note est affichée, elle n'entre pas dans la moyenne.
        let Some(p) = poids.get(&t).filter(|p| p.en_centiemes() > 0) else {
            continue;
        };
        let p = p.en_centiemes() as f64;
        num += p * (somme / f64::from(nombre));
        den += p;
    }
    (den > 0.0).then(|| num / den)
}

/// Le résultat d'un élève dans une matière.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoyenneDeMatiere {
    pub matiere: Uuid,
    pub coefficient: Centiemes,
    pub moyenne: Option<f64>,
}

/// Étape 4. `None` : aucune matière classée, l'élève n'est pas classé.
pub fn moyenne_generale(matieres: &[MoyenneDeMatiere]) -> Option<f64> {
    moyenne_ponderee(matieres.iter().map(|m| (m.coefficient, m.moyenne)))
}

/// D110 : la moyenne d'un examen blanc, `Σ (coefficient × note ramenée sur la base) / Σ
/// coefficients` sur les épreuves qui comptent (absent : 0 ; dispensé, absent justifié ou non
/// saisi : hors du calcul, D32). `None` : aucune épreuve comptée.
pub fn moyenne_d_examen(epreuves: &[(Centiemes, NoteACompter)], base: Centiemes) -> Option<f64> {
    moyenne_ponderee(epreuves.iter().map(|(coefficient, n)| {
        let n = NoteACompter { compte: true, ..*n };
        (*coefficient, n.ramenee_sur(base))
    }))
}

/// Étape 5 : `(poids de la période, moyenne générale)`.
pub fn moyenne_annuelle(periodes: &[(Centiemes, Option<f64>)]) -> Option<f64> {
    moyenne_ponderee(periodes.iter().copied())
}

fn moyenne_ponderee(valeurs: impl Iterator<Item = (Centiemes, Option<f64>)>) -> Option<f64> {
    let (mut num, mut den) = (0.0, 0.0);
    for (poids, v) in valeurs {
        if let Some(v) = v
            && poids.en_centiemes() > 0
        {
            let p = poids.en_centiemes() as f64;
            num += p * v;
            den += p;
        }
    }
    (den > 0.0).then(|| num / den)
}

/// Étape 6 : au centième, la moitié vers le haut (12,345 → 12,35). La marge corrige l'écart
/// d'un flottant qui écrirait 12,345 en 12,3449999.
pub fn arrondir(v: f64) -> Centiemes {
    Centiemes::depuis_centiemes((v * 100.0 + 0.5 + 1e-7).floor() as i64)
}

/// D44 : rang par moyenne décroissante, ex aequo au même rang et le suivant sauté (1, 2, 2,
/// 4). Égalité jugée **au centième** : deux moyennes qui s'impriment pareil sont le même
/// résultat. Les non classés n'ont pas de rang et ne comptent pas.
pub fn classer<K: Ord + Clone>(moyennes: &[(K, Option<f64>)]) -> BTreeMap<K, Option<u32>> {
    let mut classables: Vec<(&K, Centiemes)> = moyennes
        .iter()
        .filter_map(|(k, m)| m.map(|m| (k, arrondir(m))))
        .collect();
    classables.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let mut rangs: BTreeMap<K, Option<u32>> =
        moyennes.iter().map(|(k, _)| (k.clone(), None)).collect();
    let mut precedente = None;
    let mut rang = 0;
    for (position, (k, m)) in classables.into_iter().enumerate() {
        if precedente != Some(m) {
            rang = position as u32 + 1;
            precedente = Some(m);
        }
        rangs.insert(k.clone(), Some(rang));
    }
    rangs
}

/// Proposition de décision de fin d'année (D34, jamais écrite d'office). **[HYPOTHÈSE]**
/// (D-023) : au dernier niveau d'un cycle à examen (CEE, BEPC, BAC) l'élève attend l'examen ;
/// ailleurs, admis si la moyenne annuelle (arrondie) atteint la moitié de la base, sinon
/// redouble ; rien sans moyenne.
pub fn proposer_decision(
    niveau_a_examen: bool,
    maternelle: bool,
    moyenne: Option<f64>,
    base: Centiemes,
) -> Option<DecisionFinAnnee> {
    if niveau_a_examen {
        return Some(DecisionFinAnnee::EnAttenteExamen);
    }
    if maternelle && moyenne.is_none() {
        return Some(DecisionFinAnnee::Admis);
    }
    let m = arrondir(moyenne?).en_centiemes();
    Some(if m * 2 >= base.en_centiemes() {
        DecisionFinAnnee::Admis
    } else {
        DecisionFinAnnee::Redouble
    })
}

/// Tout près de la barre, juste en dessous : à moins d'un vingtième de la base (9,00 à 9,99 sur
/// 20). Le conseil regarde ces élèves un par un **[HYPOTHÈSE]** (D-088).
pub fn tout_pres_de_la_moyenne(moyenne: f64, base: Centiemes) -> bool {
    let (m, b) = (arrondir(moyenne).en_centiemes(), base.en_centiemes());
    m * 2 < b && m * 20 >= b * 9
}

/// D-019, critère « niveau scolaire » : le groupe d'un élève selon sa dernière moyenne
/// annuelle en pourcentage de la base. **[HYPOTHÈSE]** (D-023) : 0 sous 50 %, 1 de 50 à
/// 70 %, 2 à partir de 70 % (seuils des mentions « passable » et « bien »).
pub fn groupe_de_niveau(moyenne: Centiemes, base: Centiemes) -> Option<u8> {
    let (m, b) = (
        i128::from(moyenne.en_centiemes()),
        i128::from(base.en_centiemes()),
    );
    if b <= 0 {
        return None;
    }
    Some(if m * 100 >= b * 70 {
        2
    } else if m * 100 >= b * 50 {
        1
    } else {
        0
    })
}

/// Une mention et le pourcentage de la base à partir duquel elle vaut (D45).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palier {
    pub code: String,
    pub libelle: String,
    pub seuil_min: Centiemes,
}

/// Le palier le plus haut atteint par la moyenne, exprimée en pourcentage de la base. Jugé
/// sur la moyenne arrondie : c'est elle que lit la famille.
pub fn mention_de(moyenne: Option<f64>, base: Centiemes, paliers: &[Palier]) -> Option<&Palier> {
    let m = arrondir(moyenne?).en_centiemes();
    let base = base.en_centiemes();
    if base <= 0 {
        return None;
    }
    // m / base × 100 ≥ seuil ⇔ m × 10 000 ≥ seuil (centièmes) × base : sans division.
    paliers
        .iter()
        .filter(|p| {
            i128::from(m) * 10_000 >= i128::from(p.seuil_min.en_centiemes()) * i128::from(base)
        })
        .max_by_key(|p| p.seuil_min)
}

/// Les repères de la classe sur un bulletin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResumeDeClasse {
    pub effectif_classe: u32,
    pub moyenne_classe: Option<f64>,
    pub moyenne_max: Option<f64>,
    pub moyenne_min: Option<f64>,
}

pub fn resumer_la_classe(moyennes: &[Option<f64>]) -> ResumeDeClasse {
    let classees: Vec<f64> = moyennes.iter().flatten().copied().collect();
    if classees.is_empty() {
        return ResumeDeClasse {
            effectif_classe: 0,
            moyenne_classe: None,
            moyenne_max: None,
            moyenne_min: None,
        };
    }
    ResumeDeClasse {
        effectif_classe: classees.len() as u32,
        moyenne_classe: Some(classees.iter().sum::<f64>() / classees.len() as f64),
        moyenne_max: classees.iter().copied().reduce(f64::max),
        moyenne_min: classees.iter().copied().reduce(f64::min),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    const DEVOIR: Uuid = Uuid::from_u128(1);
    const COMPO: Uuid = Uuid::from_u128(2);
    const INTERRO: Uuid = Uuid::from_u128(3);

    fn c(n: i64) -> Centiemes {
        Centiemes::depuis_centiemes(n)
    }
    fn note(t: Uuid, valeur: i64, sur: i64) -> NoteACompter {
        NoteACompter {
            statut: StatutNote::Notee,
            valeur: Some(Centiemes::entier(valeur)),
            note_sur: Centiemes::entier(sur),
            type_evaluation: t,
            compte: true,
        }
    }
    fn statut(t: Uuid, statut: StatutNote) -> NoteACompter {
        NoteACompter {
            statut,
            valeur: None,
            note_sur: Centiemes::entier(20),
            type_evaluation: t,
            compte: true,
        }
    }
    fn poids() -> BTreeMap<Uuid, Centiemes> {
        BTreeMap::from([
            (DEVOIR, Centiemes::entier(1)),
            (COMPO, Centiemes::entier(2)),
        ])
    }

    #[test]
    fn saisie_d_une_note() {
        let sur = Centiemes::entier(20);
        assert!(verifier_note(StatutNote::Notee, Some(Centiemes::entier(20)), sur).is_ok());
        assert!(verifier_note(StatutNote::Notee, Some(Centiemes::entier(0)), sur).is_ok());
        assert!(verifier_note(StatutNote::Absent, None, sur).is_ok());
        assert!(verifier_note(StatutNote::NonSaisie, None, sur).is_ok());
        let code = |s, v| verifier_note(s, v, sur).expect_err("refus").code;
        assert_eq!(code(StatutNote::Notee, None), "VALEUR_REQUISE");
        assert_eq!(code(StatutNote::Notee, Some(c(2001))), "NOTE_HORS_BAREME");
        assert_eq!(code(StatutNote::Absent, Some(c(500))), "VALEUR_INTERDITE");
        // Sans valeur, « absent justifié » et « dispensé » passent ici : leur appui
        // (absence justifiée, dispense) se vérifie en base (D53, D54).
        assert!(verifier_note(StatutNote::AbsentJustifie, None, c(2000)).is_ok());
        assert!(verifier_note(StatutNote::Dispense, None, c(2000)).is_ok());
        assert_eq!(code(StatutNote::Dispense, Some(c(500))), "VALEUR_INTERDITE");
    }

    #[test]
    fn inscrit_le_jour_de_l_evaluation() {
        let entree = date!(2026 - 10 - 01);
        assert!(inscrit_a_la_date(entree, entree, None));
        assert!(!inscrit_a_la_date(date!(2026 - 09 - 30), entree, None));
        let sortie = Some(date!(2026 - 11 - 15));
        assert!(inscrit_a_la_date(date!(2026 - 11 - 15), entree, sortie));
        assert!(!inscrit_a_la_date(date!(2026 - 11 - 16), entree, sortie));
    }

    /// L'exemple de la référence, calculé à la main : devoirs 14 et 10 → 12 ; composition 9 ;
    /// (1 × 12 + 2 × 9) / 3 = 10.
    #[test]
    fn moyenne_de_matiere_exemple_de_la_reference() {
        let notes = [
            note(DEVOIR, 14, 20),
            note(DEVOIR, 10, 20),
            note(COMPO, 9, 20),
        ];
        let m = moyenne_de_la_matiere(&notes, &poids(), Centiemes::entier(20)).expect("classée");
        assert_eq!(arrondir(m), Centiemes::entier(10));
    }

    #[test]
    fn notes_ramenees_sur_la_base() {
        // 30/40 sur une base 20 = 15 ; 7/10 = 14 ; moyenne simple des devoirs = 14,5.
        let notes = [note(DEVOIR, 30, 40), note(DEVOIR, 7, 10)];
        let m = moyenne_de_la_matiere(&notes, &poids(), Centiemes::entier(20)).expect("classée");
        assert_eq!(arrondir(m), c(1450));
        // Base 10 (primaire) : 15/20 = 7,5.
        let m = moyenne_de_la_matiere(&[note(DEVOIR, 15, 20)], &poids(), Centiemes::entier(10));
        assert_eq!(m.map(arrondir), Some(c(750)));
    }

    #[test]
    fn absences_et_exclusions() {
        let base = Centiemes::entier(20);
        // Absent compte 0 : (16 + 0) / 2 = 8.
        let notes = [note(DEVOIR, 16, 20), statut(DEVOIR, StatutNote::Absent)];
        assert_eq!(
            moyenne_de_la_matiere(&notes, &poids(), base).map(arrondir),
            Some(c(800))
        );
        // Non saisie exclue : 16.
        let notes = [note(DEVOIR, 16, 20), statut(DEVOIR, StatutNote::NonSaisie)];
        assert_eq!(
            moyenne_de_la_matiere(&notes, &poids(), base).map(arrondir),
            Some(c(1600))
        );
        // Rien de compté : non classée.
        assert_eq!(
            moyenne_de_la_matiere(&[statut(DEVOIR, StatutNote::NonSaisie)], &poids(), base),
            None
        );
        // Évaluation hors moyenne, type sans poids : non classée.
        let mut blanc = note(COMPO, 18, 20);
        blanc.compte = false;
        assert_eq!(
            moyenne_de_la_matiere(&[blanc, note(INTERRO, 12, 20)], &poids(), base),
            None
        );
        // Un type sans composition encore : seuls les devoirs comptent.
        assert_eq!(
            moyenne_de_la_matiere(
                &[note(DEVOIR, 11, 20), note(INTERRO, 2, 20)],
                &poids(),
                base
            )
            .map(arrondir),
            Some(c(1100))
        );
    }

    #[test]
    fn moyenne_generale_et_annuelle() {
        let m = |coef: i64, moyenne: Option<f64>| MoyenneDeMatiere {
            matiere: Uuid::now_v7(),
            coefficient: Centiemes::entier(coef),
            moyenne,
        };
        // (4 × 10 + 2 × 13) / 6 = 11 ; la matière non classée ne compte pas.
        let g = moyenne_generale(&[m(4, Some(10.0)), m(2, Some(13.0)), m(3, None)]);
        assert_eq!(g.map(arrondir), Some(c(1100)));
        assert_eq!(moyenne_generale(&[m(3, None)]), None);
        // Trimestres 10, 12, 14 de poids 1, 1, 2 : (10 + 12 + 28) / 4 = 12,5.
        let a = moyenne_annuelle(&[
            (Centiemes::entier(1), Some(10.0)),
            (Centiemes::entier(1), Some(12.0)),
            (Centiemes::entier(2), Some(14.0)),
            (Centiemes::entier(5), None),
        ]);
        assert_eq!(a.map(arrondir), Some(c(1250)));
    }

    #[test]
    fn arrondi_au_centieme() {
        assert_eq!(arrondir(12.345), c(1235));
        assert_eq!(arrondir(12.344_999), c(1234));
        assert_eq!(arrondir(10.0 / 3.0), c(333));
        assert_eq!(arrondir(20.0 / 3.0), c(667));
        assert_eq!(arrondir(0.0), c(0));
        assert_eq!(arrondir(20.0), c(2000));
    }

    #[test]
    fn rangs_ex_aequo_et_non_classes() {
        let r = classer(&[
            ("a", Some(15.0)),
            ("b", Some(14.5)),
            ("c", Some(14.499_999_999)),
            ("d", None),
            ("e", Some(9.0)),
        ]);
        assert_eq!(r["a"], Some(1));
        assert_eq!(r["b"], Some(2));
        assert_eq!(r["c"], Some(2), "égales au centième");
        assert_eq!(r["d"], None);
        assert_eq!(
            r["e"],
            Some(4),
            "le rang suivant est sauté, le non classé ne compte pas"
        );
    }

    #[test]
    fn mentions_en_pourcentage_de_la_base() {
        let p = |code: &str, seuil: i64| Palier {
            code: code.into(),
            libelle: code.into(),
            seuil_min: Centiemes::entier(seuil),
        };
        let paliers = [
            p("INSUFFISANT", 0),
            p("PASSABLE", 50),
            p("B", 70),
            p("TB", 80),
        ];
        let code = |m: f64, base: i64| {
            mention_de(Some(m), Centiemes::entier(base), &paliers).map(|p| p.code.clone())
        };
        assert_eq!(code(14.0, 20).as_deref(), Some("B"), "70 % pile");
        assert_eq!(code(7.0, 10).as_deref(), Some("B"), "même seuil sur 10");
        assert_eq!(
            code(13.995, 20).as_deref(),
            Some("B"),
            "jugée sur la moyenne arrondie (14)"
        );
        assert_eq!(code(13.99, 20).as_deref(), Some("PASSABLE"));
        assert_eq!(code(0.0, 20).as_deref(), Some("INSUFFISANT"));
        assert_eq!(mention_de(None, Centiemes::entier(20), &paliers), None);
    }

    #[test]
    fn resume_de_la_classe() {
        let r = resumer_la_classe(&[Some(12.0), None, Some(8.0), Some(16.0)]);
        assert_eq!(r.effectif_classe, 3);
        assert_eq!(r.moyenne_classe, Some(12.0));
        assert_eq!((r.moyenne_max, r.moyenne_min), (Some(16.0), Some(8.0)));
        assert_eq!(resumer_la_classe(&[None]).effectif_classe, 0);
    }

    #[test]
    fn proposition_de_fin_d_annee() {
        let vingt = Centiemes::depuis_centiemes(2000);
        assert_eq!(
            proposer_decision(true, false, None, vingt),
            Some(DecisionFinAnnee::EnAttenteExamen)
        );
        assert_eq!(proposer_decision(false, false, None, vingt), None);
        // La maternelle n'a pas de notes : le passage est proposé, sauf si elle en a.
        assert_eq!(
            proposer_decision(false, true, None, vingt),
            Some(DecisionFinAnnee::Admis)
        );
        assert_eq!(
            proposer_decision(false, true, Some(5.0), vingt),
            Some(DecisionFinAnnee::Redouble)
        );
        let pres = |m| tout_pres_de_la_moyenne(m, vingt);
        assert!(pres(9.0) && pres(9.99) && !pres(8.99) && !pres(9.995) && !pres(10.0));
        assert_eq!(
            proposer_decision(false, false, Some(10.0), vingt),
            Some(DecisionFinAnnee::Admis)
        );
        // 9,995 s'arrondit à 10 : admis.
        assert_eq!(
            proposer_decision(false, false, Some(9.995), vingt),
            Some(DecisionFinAnnee::Admis)
        );
        assert_eq!(
            proposer_decision(false, false, Some(9.99), vingt),
            Some(DecisionFinAnnee::Redouble)
        );
    }

    #[test]
    fn groupes_de_niveau() {
        let vingt = Centiemes::depuis_centiemes(2000);
        let g = |c| groupe_de_niveau(Centiemes::depuis_centiemes(c), vingt);
        assert_eq!(g(999), Some(0));
        assert_eq!(g(1000), Some(1));
        assert_eq!(g(1399), Some(1));
        assert_eq!(g(1400), Some(2));
        assert_eq!(
            groupe_de_niveau(
                Centiemes::depuis_centiemes(1400),
                Centiemes::depuis_centiemes(0)
            ),
            None
        );
    }

    /// D110 : la moyenne d'un examen blanc pondère par le coefficient de chaque épreuve ;
    /// absent compte 0, une note non comptée dans la période compte quand même ; dispensé et
    /// non noté sont hors calcul.
    #[test]
    fn moyenne_d_examen_blanc() {
        let base = Centiemes::entier(20);
        let epreuves = [
            (Centiemes::entier(4), note(DEVOIR, 16, 20)),
            (Centiemes::entier(1), note(DEVOIR, 9, 10)),
            (Centiemes::entier(2), statut(DEVOIR, StatutNote::Absent)),
            (Centiemes::entier(3), statut(DEVOIR, StatutNote::Dispense)),
        ];
        // (64 + 18 + 0) / 7
        let m = moyenne_d_examen(&epreuves, base).expect("moyenne");
        assert!((m - 82.0 / 7.0).abs() < 1e-9, "{m}");
        let hors = [(
            Centiemes::entier(1),
            NoteACompter {
                compte: false,
                ..note(DEVOIR, 12, 20)
            },
        )];
        assert_eq!(moyenne_d_examen(&hors, base), Some(12.0));
        assert_eq!(moyenne_d_examen(&epreuves[3..], base), None);
        assert_eq!(moyenne_d_examen(&[], base), None);
    }
}
