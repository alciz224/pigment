//! Discipline (T7 D1 ; référence section 16, D112 à D117, D120, D122 ; D-042). Règles
//! pures : niveau et permission d'une nature, état d'une sanction à une date, ce qui doit
//! précéder une sanction majeure, quand une annulation est encore possible.
//!
//! Principe (D112) : **aucune sanction automatique** — l'application signale, une personne
//! décide ; le fait (incident) et la sanction sont distincts.

use time::Date;

use uuid::Uuid;

use crate::annee::Centiemes;
use crate::enums::{CategorieFaute, GraviteFaute, NatureSanction, PorteeSeuil, StatutSanction};
use crate::scolarite::RefusScolarite;

pub const SIGNALER: &str = "incident.signaler";
pub const MINEURE: &str = "sanction.prononcer_mineure";
pub const MINEURE_SIENNES: &str = "sanction.prononcer_mineure_siennes";
pub const MAJEURE: &str = "sanction.prononcer_majeure";
pub const DEFINITIVE: &str = "sanction.prononcer_exclusion_definitive";
pub const ANNULER: &str = "sanction.annuler";
pub const CONSEIL: &str = "conseil_discipline.gerer";
pub const CONSULTER: &str = "discipline.consulter";
pub const CONSULTER_SIENNES: &str = "discipline.consulter_siennes";
pub const PARAMETRER: &str = "discipline.parametrer";
pub const PORTAIL: &str = "portail.discipline_consulter";
/// D121 : la discipline des années archivées (directeur).
pub const ARCHIVES: &str = "discipline.archives_consulter";
/// D118 : la note de conduite de tous les élèves, ou de la classe dont on est titulaire.
pub const CONDUITE: &str = "note_conduite.saisir";
pub const CONDUITE_SIENNES: &str = "note_conduite.saisir_siennes";

fn refus(code: &'static str, message: &str) -> RefusScolarite {
    RefusScolarite {
        code,
        message: message.to_owned(),
        saisie: false,
    }
}

fn saisie(code: &'static str, message: &str) -> RefusScolarite {
    RefusScolarite {
        code,
        message: message.to_owned(),
        saisie: true,
    }
}

/// Le niveau d'une sanction (D115), qui fixe qui peut la prononcer (D116).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Niveau {
    Mineure,
    Majeure,
    Definitive,
}

impl NatureSanction {
    pub fn niveau(self) -> Niveau {
        use NatureSanction::*;
        match self {
            AvertissementOral | AvertissementEcrit | Retenue | TravailEducatif | ExclusionCours => {
                Niveau::Mineure
            }
            Blame | ExclusionTemporaire => Niveau::Majeure,
            ExclusionDefinitive => Niveau::Definitive,
        }
    }

    /// Une retenue, un travail éducatif, une exclusion ont leurs dates.
    pub fn a_des_dates(self) -> bool {
        use NatureSanction::*;
        matches!(
            self,
            Retenue | TravailEducatif | ExclusionCours | ExclusionTemporaire | ExclusionDefinitive
        )
    }

    /// D120 : un avertissement oral reste à l'école par défaut ; le reste est visible.
    pub fn visible_par_defaut(self) -> bool {
        self != NatureSanction::AvertissementOral
    }
}

impl Niveau {
    /// La permission qui permet de prononcer à ce niveau envers tout élève.
    pub fn permission(self) -> &'static str {
        match self {
            Niveau::Mineure => MINEURE,
            Niveau::Majeure => MAJEURE,
            Niveau::Definitive => DEFINITIVE,
        }
    }
}

/// Ce qu'est une sanction à une date donnée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EtatSanction {
    AVenir,
    EnCours,
    Executee,
    Annulee,
}

/// **[ADAPTATION]** « Exécutée » se lit aux dates plutôt que d'être écrite par une tâche :
/// à sa date de fin, ou le jour de la décision pour une sanction sans dates (référence).
pub fn etat_sanction(
    statut: StatutSanction,
    decision: Date,
    dates: Option<(Date, Date)>,
    le: Date,
) -> EtatSanction {
    if statut == StatutSanction::Annulee {
        return EtatSanction::Annulee;
    }
    match dates {
        None if le >= decision => EtatSanction::Executee,
        None => EtatSanction::AVenir,
        Some((debut, _)) if le < debut => EtatSanction::AVenir,
        Some((_, fin)) if le <= fin => EtatSanction::EnCours,
        Some(_) => EtatSanction::Executee,
    }
}

/// Une demande de sanction, vue sans la base.
#[derive(Debug, Clone, Copy)]
pub struct Projet {
    pub nature: NatureSanction,
    pub decision: Date,
    pub dates: Option<(Date, Date)>,
    pub tuteur_informe: Option<Date>,
    pub conseil: bool,
    pub aujourd_hui: Date,
}

/// Les règles de la sanction que la base ne peut pas voir seule (D117) ; rend les dates à
/// écrire (une exclusion définitive commence et finit le même jour : l'élève part).
pub fn verifier_sanction(p: &Projet) -> Result<Option<(Date, Date)>, RefusScolarite> {
    if p.decision > p.aujourd_hui {
        return Err(saisie(
            "DECISION_FUTURE",
            "Une sanction se note le jour de la décision ou après, jamais d'avance.",
        ));
    }
    let dates = match (p.nature.a_des_dates(), p.dates) {
        (false, Some(_)) => {
            return Err(saisie(
                "SANCTION_SANS_DATES",
                "Un avertissement ou un blâme n'a pas de dates.",
            ));
        }
        (false, None) => None,
        (true, None) => {
            return Err(saisie(
                "SANCTION_DATES_REQUISES",
                "Cette sanction a une date de début et une date de fin.",
            ));
        }
        (true, Some((debut, fin))) => {
            if p.nature == NatureSanction::ExclusionDefinitive {
                Some((debut, debut))
            } else {
                Some((debut, fin))
            }
        }
    };
    let niveau = p.nature.niveau();
    if niveau == Niveau::Definitive && !p.conseil {
        return Err(refus(
            "CONSEIL_REQUIS",
            "Une exclusion définitive se prononce après un conseil de discipline (élève entendu, tuteur convoqué).",
        ));
    }
    // D117 : tuteur informé avant l'exécution d'une sanction majeure. Une sanction qui
    // commence plus tard peut être notée d'abord, l'information suivra.
    if niveau >= Niveau::Majeure && p.tuteur_informe.is_none() {
        let commence = dates.map_or(p.decision, |(debut, _)| debut);
        if commence <= p.aujourd_hui {
            return Err(refus(
                "TUTEUR_A_INFORMER",
                "Le tuteur doit être informé avant le début d'une sanction majeure : dire quand et comment.",
            ));
        }
    }
    if let (Some(informe), Some((debut, _))) = (p.tuteur_informe, dates)
        && informe > debut
    {
        return Err(refus(
            "TUTEUR_INFORME_TROP_TARD",
            "Le tuteur est informé au plus tard le premier jour de la sanction.",
        ));
    }
    Ok(dates)
}

/// Une annulation (erreur ou recours) : motivée ; une sanction exécutée ne s'annule plus
/// que par un recours accepté (référence).
pub fn verifier_annulation(
    etat: EtatSanction,
    motif: &str,
    par_recours: bool,
) -> Result<(), RefusScolarite> {
    if motif.trim().is_empty() {
        return Err(saisie(
            "MOTIF_REQUIS",
            "Dire pourquoi la sanction est annulée.",
        ));
    }
    match etat {
        EtatSanction::Annulee => Err(refus(
            "SANCTION_DEJA_ANNULEE",
            "Cette sanction est déjà annulée.",
        )),
        EtatSanction::Executee if !par_recours => Err(refus(
            "SANCTION_EXECUTEE",
            "Cette sanction est exécutée : seul un recours accepté l'annule encore.",
        )),
        _ => Ok(()),
    }
}

/// **[AMÉLIORATION]** Des types proposés à une école qui commence : elle les prend, les
/// renomme ou les laisse (rien n'est créé sans elle).
pub fn fautes_proposees() -> Vec<(&'static str, &'static str, CategorieFaute, GraviteFaute)> {
    use CategorieFaute as C;
    use GraviteFaute as G;
    vec![
        ("RETARDS", "Retards répétés", C::Retard, G::Legere),
        (
            "ABSENCE_NJ",
            "Absence non justifiée",
            C::Absence,
            G::Moyenne,
        ),
        ("BAVARDAGE", "Bavardage répété", C::Comportement, G::Legere),
        (
            "INSOLENCE",
            "Insolence envers un adulte",
            C::Comportement,
            G::Moyenne,
        ),
        ("TRICHERIE", "Tricherie en devoir", C::Tricherie, G::Moyenne),
        ("BAGARRE", "Bagarre", C::Violence, G::Grave),
        (
            "DEGRADATION",
            "Dégradation du matériel",
            C::Degradation,
            G::Moyenne,
        ),
    ]
}

pub fn sanctions_proposees() -> Vec<(&'static str, &'static str, NatureSanction, Option<i16>)> {
    use NatureSanction as N;
    vec![
        (
            "AVERT_ORAL",
            "Avertissement oral",
            N::AvertissementOral,
            None,
        ),
        (
            "AVERT_ECRIT",
            "Avertissement écrit",
            N::AvertissementEcrit,
            None,
        ),
        ("RETENUE", "Retenue", N::Retenue, None),
        ("TRAVAIL", "Travail éducatif", N::TravailEducatif, None),
        ("EXCL_COURS", "Exclusion de cours", N::ExclusionCours, None),
        ("BLAME", "Blâme", N::Blame, None),
        (
            "EXCL_3J",
            "Exclusion de 3 jours",
            N::ExclusionTemporaire,
            Some(3),
        ),
        (
            "EXCL_DEF",
            "Exclusion définitive",
            N::ExclusionDefinitive,
            None,
        ),
    ]
}

// --- T7 D2 : réglages, conduite, seuils (D118, D119) ------------------------------------------

/// D118 : comptée dans la moyenne, la note de conduite est active et a un coefficient
/// positif ; sinon, pas de coefficient (la base le revérifie).
pub fn verifier_reglages_conduite(
    active: bool,
    compte_moyenne: bool,
    coefficient: Option<Centiemes>,
) -> Result<(), RefusScolarite> {
    if compte_moyenne && !active {
        return Err(saisie(
            "CONDUITE_INCOHERENTE",
            "Pour compter la conduite dans la moyenne, activer d'abord la note de conduite.",
        ));
    }
    match (compte_moyenne, coefficient) {
        (true, None) => Err(saisie(
            "COEFFICIENT_REQUIS",
            "Donner le coefficient de la conduite dans la moyenne.",
        )),
        (true, Some(c)) if c.en_centiemes() <= 0 => Err(saisie(
            "COEFFICIENT_REQUIS",
            "Le coefficient de la conduite est plus grand que zéro.",
        )),
        (false, Some(_)) => Err(saisie(
            "CONDUITE_INCOHERENTE",
            "Un coefficient ne se donne que si la conduite compte dans la moyenne.",
        )),
        _ => Ok(()),
    }
}

/// Les fautes qu'un seuil compte : un type, une catégorie, ou toutes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CibleSeuil {
    Type(Uuid),
    Categorie(CategorieFaute),
    Toutes,
}

/// Un incident où l'élève est auteur, tel que les seuils le voient.
#[derive(Debug, Clone, Copy)]
pub struct FauteComptee {
    pub type_faute: Uuid,
    pub categorie: CategorieFaute,
    pub date: Date,
}

/// D119 : le nombre d'incidents qu'un seuil compte sur `[du, au]` (la période en cours ou
/// l'année, selon sa portée ; c'est l'appelant qui donne les bornes).
pub fn compter_pour_seuil(cible: CibleSeuil, fautes: &[FauteComptee], du: Date, au: Date) -> usize {
    fautes
        .iter()
        .filter(|f| f.date >= du && f.date <= au)
        .filter(|f| match cible {
            CibleSeuil::Type(t) => f.type_faute == t,
            CibleSeuil::Categorie(c) => f.categorie == c,
            CibleSeuil::Toutes => true,
        })
        .count()
}

/// Les bornes d'un seuil : la période qui contient `le`, ou l'année.
pub fn bornes_du_seuil(
    portee: PorteeSeuil,
    annee: (Date, Date),
    periode: Option<(Date, Date)>,
) -> (Date, Date) {
    match (portee, periode) {
        (PorteeSeuil::Periode, Some(p)) => p,
        _ => annee,
    }
}

#[cfg(test)]
mod tests_discipline {
    use super::*;
    use time::macros::date;

    fn projet(nature: NatureSanction) -> Projet {
        Projet {
            nature,
            decision: date!(2026 - 11 - 02),
            dates: Some((date!(2026 - 11 - 03), date!(2026 - 11 - 05))),
            tuteur_informe: None,
            conseil: false,
            aujourd_hui: date!(2026 - 11 - 02),
        }
    }

    #[test]
    fn niveaux_et_permissions() {
        assert_eq!(NatureSanction::Retenue.niveau(), Niveau::Mineure);
        assert_eq!(NatureSanction::Blame.niveau(), Niveau::Majeure);
        assert_eq!(Niveau::Definitive.permission(), DEFINITIVE);
        assert!(!NatureSanction::AvertissementOral.visible_par_defaut());
        assert!(NatureSanction::AvertissementEcrit.visible_par_defaut());
        assert!(!NatureSanction::Blame.a_des_dates());
    }

    #[test]
    fn etat_aux_dates() {
        let d = date!(2026 - 11 - 02);
        let dates = Some((date!(2026 - 11 - 03), date!(2026 - 11 - 05)));
        let p = StatutSanction::Prononcee;
        assert_eq!(etat_sanction(p, d, dates, d), EtatSanction::AVenir);
        assert_eq!(
            etat_sanction(p, d, dates, date!(2026 - 11 - 05)),
            EtatSanction::EnCours
        );
        assert_eq!(
            etat_sanction(p, d, dates, date!(2026 - 11 - 06)),
            EtatSanction::Executee
        );
        assert_eq!(etat_sanction(p, d, None, d), EtatSanction::Executee);
        assert_eq!(
            etat_sanction(StatutSanction::Annulee, d, None, d),
            EtatSanction::Annulee
        );
    }

    #[test]
    fn ce_qui_precede_une_sanction() {
        // Exclusion qui commence demain : notée, l'information du tuteur suivra.
        assert!(verifier_sanction(&projet(NatureSanction::ExclusionTemporaire)).is_ok());
        // Qui commence aujourd'hui : le tuteur doit être informé.
        let mut p = projet(NatureSanction::ExclusionTemporaire);
        p.dates = Some((p.aujourd_hui, p.aujourd_hui));
        assert_eq!(
            verifier_sanction(&p).expect_err("refus").code,
            "TUTEUR_A_INFORMER"
        );
        p.tuteur_informe = Some(p.aujourd_hui);
        assert!(verifier_sanction(&p).is_ok());
        // Un blâme est majeur, sans dates : informé avant d'être noté.
        let mut b = projet(NatureSanction::Blame);
        b.dates = None;
        assert_eq!(
            verifier_sanction(&b).expect_err("refus").code,
            "TUTEUR_A_INFORMER"
        );
        // L'exclusion définitive : conseil d'abord, et elle finit le jour où elle commence.
        let mut x = projet(NatureSanction::ExclusionDefinitive);
        assert_eq!(
            verifier_sanction(&x).expect_err("refus").code,
            "CONSEIL_REQUIS"
        );
        x.conseil = true;
        x.tuteur_informe = Some(x.aujourd_hui);
        assert_eq!(
            verifier_sanction(&x).expect("ok"),
            Some((date!(2026 - 11 - 03), date!(2026 - 11 - 03)))
        );
        // Dates : un avertissement n'en a pas, une retenue en a ; rien d'avance.
        let mut a = projet(NatureSanction::AvertissementEcrit);
        assert_eq!(
            verifier_sanction(&a).expect_err("refus").code,
            "SANCTION_SANS_DATES"
        );
        a.dates = None;
        assert!(verifier_sanction(&a).is_ok());
        let mut r = projet(NatureSanction::Retenue);
        r.dates = None;
        assert_eq!(
            verifier_sanction(&r).expect_err("refus").code,
            "SANCTION_DATES_REQUISES"
        );
        r.decision = date!(2026 - 11 - 09);
        assert_eq!(
            verifier_sanction(&r).expect_err("refus").code,
            "DECISION_FUTURE"
        );
        let mut t = projet(NatureSanction::ExclusionTemporaire);
        t.tuteur_informe = Some(date!(2026 - 11 - 04));
        assert_eq!(
            verifier_sanction(&t).expect_err("refus").code,
            "TUTEUR_INFORME_TROP_TARD"
        );
    }

    #[test]
    fn annulation() {
        assert_eq!(
            verifier_annulation(EtatSanction::EnCours, " ", false)
                .expect_err("refus")
                .code,
            "MOTIF_REQUIS"
        );
        assert!(verifier_annulation(EtatSanction::EnCours, "Erreur d'élève", false).is_ok());
        assert_eq!(
            verifier_annulation(EtatSanction::Executee, "Erreur", false)
                .expect_err("refus")
                .code,
            "SANCTION_EXECUTEE"
        );
        assert!(verifier_annulation(EtatSanction::Executee, "Recours", true).is_ok());
        assert_eq!(
            verifier_annulation(EtatSanction::Annulee, "x", true)
                .expect_err("refus")
                .code,
            "SANCTION_DEJA_ANNULEE"
        );
    }

    #[test]
    fn reglages_de_la_conduite() {
        let c = |v| Some(Centiemes::depuis_centiemes(v));
        assert!(verifier_reglages_conduite(false, false, None).is_ok());
        assert!(verifier_reglages_conduite(true, false, None).is_ok());
        assert!(verifier_reglages_conduite(true, true, c(100)).is_ok());
        let code = |r: Result<(), RefusScolarite>| r.expect_err("refus").code;
        assert_eq!(
            code(verifier_reglages_conduite(false, true, c(100))),
            "CONDUITE_INCOHERENTE"
        );
        assert_eq!(
            code(verifier_reglages_conduite(true, true, None)),
            "COEFFICIENT_REQUIS"
        );
        assert_eq!(
            code(verifier_reglages_conduite(true, true, c(0))),
            "COEFFICIENT_REQUIS"
        );
        assert_eq!(
            code(verifier_reglages_conduite(true, false, c(100))),
            "CONDUITE_INCOHERENTE"
        );
    }

    #[test]
    fn seuils() {
        let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
        let f = |t, c, d| FauteComptee {
            type_faute: t,
            categorie: c,
            date: d,
        };
        let fautes = [
            f(a, CategorieFaute::Violence, date!(2026 - 10 - 05)),
            f(a, CategorieFaute::Violence, date!(2026 - 11 - 05)),
            f(b, CategorieFaute::Retard, date!(2026 - 11 - 06)),
        ];
        let annee = (date!(2026 - 10 - 01), date!(2027 - 06 - 30));
        let t1 = (date!(2026 - 11 - 01), date!(2026 - 12 - 20));
        let (du, au) = bornes_du_seuil(PorteeSeuil::Annee, annee, Some(t1));
        assert_eq!(compter_pour_seuil(CibleSeuil::Type(a), &fautes, du, au), 2);
        let (du, au) = bornes_du_seuil(PorteeSeuil::Periode, annee, Some(t1));
        assert_eq!(compter_pour_seuil(CibleSeuil::Type(a), &fautes, du, au), 1);
        assert_eq!(
            compter_pour_seuil(
                CibleSeuil::Categorie(CategorieFaute::Retard),
                &fautes,
                du,
                au
            ),
            1
        );
        assert_eq!(compter_pour_seuil(CibleSeuil::Toutes, &fautes, du, au), 2);
        // Hors de toute période (vacances) : l'année.
        assert_eq!(bornes_du_seuil(PorteeSeuil::Periode, annee, None), annee);
    }
}
