//! Règles de l'organisation de l'année : statut, jours de repos, périodes, nom des classes,
//! programme d'une classe (référence `server/core/annee.py`, `structure.py`, `programme.py`).

use time::Date;
use uuid::Uuid;

use crate::ErreurValeur;
use crate::enums::StatutAnnee;

/// Un refus d'une règle de l'année, avec un code stable et un message lisible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusAnnee {
    pub code: &'static str,
    pub message: String,
}

fn refus(code: &'static str, message: impl Into<String>) -> RefusAnnee {
    RefusAnnee {
        code,
        message: message.into(),
    }
}

// --- Nombres décimaux -----------------------------------------------------------------

/// Un nombre à deux décimales au plus (coefficient, heures, base de notation, poids),
/// gardé en centièmes : jamais de flottant (DATA_MODEL § 1.3). Écrit « 4 », « 2.5 » ou « 2,5 ».
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct Centiemes(i64);

/// Plus grande valeur d'un `numeric(5,2)` : 999,99.
pub const CENTIEMES_MAX: i64 = 99_999;

impl Centiemes {
    pub const fn entier(n: i64) -> Self {
        Self(n * 100)
    }

    pub const fn depuis_centiemes(n: i64) -> Self {
        Self(n)
    }

    pub const fn en_centiemes(self) -> i64 {
        self.0
    }

    /// Lit un nombre positif ou nul, deux décimales au plus, 999,99 au plus.
    pub fn lire(champ: &'static str, texte: &str) -> Result<Self, ErreurValeur> {
        let invalide = || ErreurValeur::Nombre { champ };
        let t = texte.trim().replace(',', ".");
        let (entiere, decimales) = t.split_once('.').unwrap_or((&t, ""));
        if entiere.is_empty()
            || (t.contains('.') && decimales.is_empty())
            || decimales.len() > 2
            || !entiere.bytes().all(|b| b.is_ascii_digit())
            || !decimales.bytes().all(|b| b.is_ascii_digit())
            || entiere.len() > 3
        {
            return Err(invalide());
        }
        let e: i64 = entiere.parse().map_err(|_| invalide())?;
        let d: i64 = format!("{decimales:0<2}").parse().map_err(|_| invalide())?;
        let n = e * 100 + d;
        if n > CENTIEMES_MAX {
            return Err(invalide());
        }
        Ok(Self(n))
    }

    /// Lit un nombre strictement positif (coefficient, base de notation, poids).
    pub fn lire_positif(champ: &'static str, texte: &str) -> Result<Self, ErreurValeur> {
        let n = Self::lire(champ, texte)?;
        if n.0 == 0 {
            return Err(ErreurValeur::NonPositif { champ });
        }
        Ok(n)
    }
}

impl std::fmt::Display for Centiemes {
    /// « 4 », « 2,5 », « 2,25 » : comme l'école l'écrit.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (e, d) = (self.0 / 100, self.0 % 100);
        match d {
            0 => write!(f, "{e}"),
            d if d % 10 == 0 => write!(f, "{e},{}", d / 10),
            d => write!(f, "{e},{d:02}"),
        }
    }
}

// --- Année -----------------------------------------------------------------------------

/// Le sens de l'histoire (référence `transitions_permises`) : on ne revient jamais en arrière.
pub fn peut_passer(de: StatutAnnee, vers: StatutAnnee) -> Result<(), RefusAnnee> {
    use StatutAnnee::*;
    match (de, vers) {
        (Preparation, EnCours) | (EnCours, Cloturee) => Ok(()),
        (Cloturee, _) => Err(refus(
            "ANNEE_CLOTUREE",
            "Cette année scolaire est clôturée : elle ne se modifie plus.",
        )),
        (Preparation, Cloturee) => Err(refus(
            "PASSAGE_DE_STATUT_INTERDIT",
            "Seule une année en cours peut être clôturée.",
        )),
        _ => Err(refus(
            "PASSAGE_DE_STATUT_INTERDIT",
            format!("Passage impossible de « {de} » à « {vers} »."),
        )),
    }
}

pub fn verifier_dates(debut: Date, fin: Date) -> Result<(), ErreurValeur> {
    if fin <= debut {
        return Err(ErreurValeur::DatesInversees);
    }
    Ok(())
}

fn jour_fr(d: Date) -> String {
    format!("{:02}/{:02}/{}", d.day(), u8::from(d.month()), d.year())
}

/// L'année civile où commence l'année scolaire « 2026-2027 ».
pub fn premiere_annee_civile(code: &str) -> Option<i32> {
    let (de, a) = code.split_once('-')?;
    let (de, a) = (de.parse::<i32>().ok()?, a.parse::<i32>().ok()?);
    (a == de + 1).then_some(de)
}

/// Des dates qui vont avec le nom de l'année : « 2026-2027 » tient entre 2026 et 2027. Une
/// faute de frappe d'un an décalerait tout le reste. **[AMÉLIORATION]**
pub fn dates_de_l_annee(code: &str, debut: Date, fin: Date) -> Result<(), RefusAnnee> {
    let Some(de) = premiere_annee_civile(code) else {
        return Ok(());
    };
    if debut.year() < de || fin.year() > de + 1 || debut.year() > de + 1 {
        return Err(refus(
            "DATES_AUTRE_ANNEE",
            format!(
                "L'année {code} commence en {de} et finit en {} : vérifier l'année saisie.",
                de + 1
            ),
        ));
    }
    Ok(())
}

/// Des périodes à proposer quand rien ne se reprend : l'année en parts égales, bout à bout.
/// **[HYPOTHÈSE]** (l'école corrige avant d'enregistrer).
pub fn partager(debut: Date, fin: Date, n: usize) -> Vec<(Date, Date)> {
    let jours = (fin - debut).whole_days() + 1;
    let n = n as i64;
    (0..n)
        .map(|i| {
            (
                debut + time::Duration::days(jours * i / n),
                debut + time::Duration::days(jours * (i + 1) / n - 1),
            )
        })
        .collect()
}

/// Les dates connues restent ; celles qui manquent se partagent la place libre entre leurs
/// voisines. Sans place, on propose la part égale : l'école corrigera.
pub fn completer_periodes(
    connues: &[Option<(Date, Date)>],
    debut: Date,
    fin: Date,
) -> Vec<(Date, Date)> {
    let egales = partager(debut, fin, connues.len());
    (0..connues.len())
        .map(|i| {
            if let Some(d) = connues[i] {
                return d;
            }
            let avant = connues[..i].iter().rposition(Option::is_some);
            let apres = connues[i..].iter().position(Option::is_some).map(|n| n + i);
            let du = avant
                .and_then(|a| connues[a]?.1.next_day())
                .unwrap_or(debut);
            let au = apres
                .and_then(|a| connues[a]?.0.previous_day())
                .unwrap_or(fin);
            let premier = avant.map_or(0, |a| a + 1);
            let combien = apres.unwrap_or(connues.len()) - premier;
            if (au - du).whole_days() + 1 < 2 * combien as i64 {
                return egales[i];
            }
            partager(du, au, combien)[i - premier]
        })
        .collect()
}

/// Les jours sans cours de la semaine, 1 = lundi … 7 = dimanche (D175) : triés, sans
/// doublon, au moins un jour de cours.
pub fn jours_de_repos(jours: &[i16]) -> Result<Vec<i16>, ErreurValeur> {
    let mut j: Vec<i16> = jours.to_vec();
    j.sort_unstable();
    j.dedup();
    if j.iter().any(|d| !(1..=7).contains(d)) || j.len() > 6 {
        return Err(ErreurValeur::JoursDeRepos);
    }
    Ok(j)
}

// --- Périodes d'un calendrier ---------------------------------------------------------

/// Une période posée (ou à poser) dans un calendrier.
#[derive(Debug, Clone)]
pub struct PeriodePosee {
    pub code: String,
    pub ordre: i16,
    pub debut: Date,
    pub fin: Date,
}

/// Une nouvelle période : dans l'année, sans chevauchement, et dans l'ordre des périodes
/// (référence `peut_poser_une_periode`). Le chevauchement est aussi refusé par la base.
pub fn peut_poser_periode(
    nouvelle: &PeriodePosee,
    annee: (Date, Date),
    existantes: &[PeriodePosee],
) -> Result<(), RefusAnnee> {
    if nouvelle.fin <= nouvelle.debut {
        return Err(refus(
            "DATES_INVERSEES",
            "La fin d'une période vient après son début.",
        ));
    }
    if nouvelle.debut < annee.0 || nouvelle.fin > annee.1 {
        return Err(refus(
            "PERIODE_HORS_ANNEE",
            "Une période reste à l'intérieur des dates de l'année scolaire.",
        ));
    }
    for e in existantes {
        if nouvelle.debut <= e.fin && e.debut <= nouvelle.fin {
            return Err(refus(
                "PERIODES_CHEVAUCHEES",
                format!(
                    "{} chevauche {} (du {} au {}).",
                    nouvelle.code,
                    e.code,
                    jour_fr(e.debut),
                    jour_fr(e.fin)
                ),
            ));
        }
        // L'ordre et les dates doivent raconter la même chose, sinon la moyenne annuelle
        // additionnerait les trimestres à l'envers.
        if (e.ordre < nouvelle.ordre && e.debut > nouvelle.debut)
            || (e.ordre > nouvelle.ordre && e.fin < nouvelle.fin)
        {
            return Err(refus(
                "PERIODES_DESORDONNEES",
                format!(
                    "{} et {} : les dates et l'ordre des périodes se contredisent.",
                    e.code, nouvelle.code
                ),
            ));
        }
    }
    Ok(())
}

// --- Classes --------------------------------------------------------------------------

/// « 8ème Année A », « 11ème Année SM B », « Tle SM A » (D177, D-108) : libellé du niveau, série,
/// lettre. Ce n'est qu'une proposition : l'école garde le dernier mot sur le nom.
pub fn nom_de_classe_propose(libelle_niveau: &str, serie: Option<&str>, section: &str) -> String {
    let niveau = match libelle_niveau.trim() {
        "Terminale" => "Tle",
        l => l,
    };
    [
        niveau,
        serie.map(str::trim).unwrap_or(""),
        &section.trim().to_uppercase(),
    ]
    .iter()
    .filter(|m| !m.is_empty())
    .copied()
    .collect::<Vec<_>>()
    .join(" ")
}

// --- Programme d'une classe -----------------------------------------------------------

/// Une ligne de programme telle que le calcul la lit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LigneDeProgramme {
    pub programme_id: Uuid,
    pub matiere_id: Uuid,
    pub serie_id: Option<Uuid>,
    pub coefficient: Centiemes,
}

/// Une ligne par matière : celle de la série de la classe l'emporte sur la ligne « toutes
/// séries » (D154) ; les lignes d'une autre série sont écartées. L'ordre d'entrée est gardé.
pub fn programme_de_la_classe(
    lignes: &[LigneDeProgramme],
    serie: Option<Uuid>,
) -> Vec<LigneDeProgramme> {
    let mut retenues: Vec<LigneDeProgramme> = Vec::new();
    for l in lignes {
        if l.serie_id.is_some() && l.serie_id != serie {
            continue;
        }
        match retenues.iter_mut().find(|r| r.matiere_id == l.matiere_id) {
            None => retenues.push(l.clone()),
            Some(r) if r.serie_id.is_none() && l.serie_id.is_some() => *r = l.clone(),
            Some(_) => {}
        }
    }
    retenues
}

/// Les matières de la classe que personne n'enseigne encore : une colonne vide sur tous les
/// bulletins si personne ne le voit avant la rentrée.
pub fn matieres_sans_enseignant(
    lignes: &[LigneDeProgramme],
    attribuees: &[Uuid],
) -> Vec<LigneDeProgramme> {
    lignes
        .iter()
        .filter(|l| !attribuees.contains(&l.programme_id))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn centiemes_lus_comme_l_ecole_les_ecrit() {
        assert_eq!(
            Centiemes::lire("c", "4")
                .expect("valeur attendue")
                .en_centiemes(),
            400
        );
        assert_eq!(
            Centiemes::lire("c", "2,5")
                .expect("valeur attendue")
                .en_centiemes(),
            250
        );
        assert_eq!(
            Centiemes::lire("c", " 2.25 ")
                .expect("valeur attendue")
                .en_centiemes(),
            225
        );
        assert_eq!(
            Centiemes::lire("c", "999.99")
                .expect("valeur attendue")
                .en_centiemes(),
            99_999
        );
        for faux in ["", "-1", "2,555", "1000", "a", "2,", ",5", "1e3", "+3"] {
            assert!(Centiemes::lire("c", faux).is_err(), "{faux}");
        }
        assert_eq!(
            Centiemes::lire_positif("coefficient", "0"),
            Err(ErreurValeur::NonPositif {
                champ: "coefficient"
            })
        );
        assert_eq!(Centiemes::depuis_centiemes(250).to_string(), "2,5");
        assert_eq!(Centiemes::depuis_centiemes(225).to_string(), "2,25");
        assert_eq!(Centiemes::entier(20).to_string(), "20");
    }

    #[test]
    fn le_statut_n_avance_que_dans_un_sens() {
        use StatutAnnee::*;
        assert!(peut_passer(Preparation, EnCours).is_ok());
        assert!(peut_passer(EnCours, Cloturee).is_ok());
        assert_eq!(
            peut_passer(Cloturee, EnCours)
                .expect_err("refus attendu")
                .code,
            "ANNEE_CLOTUREE"
        );
        assert_eq!(
            peut_passer(Preparation, Cloturee)
                .expect_err("refus attendu")
                .code,
            "PASSAGE_DE_STATUT_INTERDIT"
        );
        assert_eq!(
            peut_passer(EnCours, Preparation)
                .expect_err("refus attendu")
                .code,
            "PASSAGE_DE_STATUT_INTERDIT"
        );
        assert!(peut_passer(EnCours, EnCours).is_err());
    }

    #[test]
    fn jours_de_repos_tries_et_bornes() {
        assert_eq!(
            jours_de_repos(&[7, 6, 7]).expect("valeur attendue"),
            vec![6, 7]
        );
        assert_eq!(
            jours_de_repos(&[]).expect("valeur attendue"),
            Vec::<i16>::new()
        );
        assert!(jours_de_repos(&[0]).is_err());
        assert!(jours_de_repos(&[8]).is_err());
        assert!(jours_de_repos(&[1, 2, 3, 4, 5, 6, 7]).is_err());
    }

    fn p(code: &str, ordre: i16, debut: Date, fin: Date) -> PeriodePosee {
        PeriodePosee {
            code: code.into(),
            ordre,
            debut,
            fin,
        }
    }

    #[test]
    fn dates_qui_vont_avec_le_nom_de_l_annee() {
        let ok = |a, b| dates_de_l_annee("2026-2027", a, b).is_ok();
        assert!(ok(date!(2026 - 10 - 01), date!(2027 - 06 - 30)));
        // Une rentrée repoussée en janvier reste possible.
        assert!(ok(date!(2027 - 01 - 10), date!(2027 - 09 - 30)));
        assert!(!ok(date!(2025 - 10 - 01), date!(2027 - 06 - 30)));
        assert!(!ok(date!(2026 - 10 - 01), date!(2028 - 06 - 30)));
        assert!(!ok(date!(2028 - 10 - 01), date!(2028 - 12 - 30)));
        assert_eq!(premiere_annee_civile("2026-2028"), None);
    }

    #[test]
    fn l_annee_se_partage_sans_trou() {
        let (debut, fin) = (date!(2026 - 10 - 01), date!(2027 - 06 - 30));
        for n in 1..=4 {
            let p = partager(debut, fin, n);
            assert_eq!((p.len(), p[0].0, p[n - 1].1), (n, debut, fin));
            assert!(p.windows(2).all(|w| w[0].1.next_day() == Some(w[1].0)));
        }
        assert_eq!(partager(debut, fin, 3)[0].1, date!(2026 - 12 - 30));
    }

    #[test]
    fn une_periode_manquante_prend_la_place_libre() {
        let (debut, fin) = (date!(2026 - 10 - 01), date!(2027 - 06 - 30));
        let t1 = (date!(2026 - 10 - 01), date!(2026 - 12 - 20));
        let t2 = (date!(2027 - 01 - 05), date!(2027 - 03 - 31));
        assert_eq!(
            completer_periodes(&[Some(t1), Some(t2), None], debut, fin),
            [t1, t2, (date!(2027 - 04 - 01), fin)]
        );
        let trou = completer_periodes(&[Some(t1), None, None], debut, fin);
        assert_eq!((trou[1].0, trou[2].1), (date!(2026 - 12 - 21), fin));
        assert_eq!(trou[1].1.next_day(), Some(trou[2].0));
        assert_eq!(
            completer_periodes(&[None, None, None], debut, fin),
            partager(debut, fin, 3)
        );
        // Plus de place : la part égale, à corriger.
        assert_eq!(
            completer_periodes(&[Some((debut, fin)), None], debut, fin)[1],
            partager(debut, fin, 2)[1]
        );
    }

    #[test]
    fn periodes_dans_l_annee_sans_chevauchement_et_dans_l_ordre() {
        let annee = (date!(2026 - 10 - 01), date!(2027 - 06 - 30));
        let t1 = p("T1", 1, date!(2026 - 10 - 01), date!(2026 - 12 - 20));
        let t3 = p("T3", 3, date!(2027 - 04 - 01), date!(2027 - 06 - 30));
        let t2 = p("T2", 2, date!(2027 - 01 - 05), date!(2027 - 03 - 31));
        assert!(peut_poser_periode(&t2, annee, &[t1.clone(), t3.clone()]).is_ok());

        let code = |n: &PeriodePosee, e: &[PeriodePosee]| {
            peut_poser_periode(n, annee, e)
                .expect_err("refus attendu")
                .code
        };
        let chevauche = p("T2", 2, date!(2026 - 12 - 20), date!(2027 - 03 - 31));
        assert_eq!(
            code(&chevauche, std::slice::from_ref(&t1)),
            "PERIODES_CHEVAUCHEES"
        );
        let dehors = p("T3", 3, date!(2027 - 04 - 01), date!(2027 - 07 - 01));
        assert_eq!(code(&dehors, &[]), "PERIODE_HORS_ANNEE");
        let avant_t1 = p("T2", 2, date!(2026 - 10 - 01), date!(2026 - 11 - 01));
        let t1_tard = p("T1", 1, date!(2027 - 01 - 05), date!(2027 - 02 - 01));
        assert_eq!(code(&avant_t1, &[t1_tard]), "PERIODES_DESORDONNEES");
        assert_eq!(
            code(
                &t3,
                &[p("T2", 2, date!(2027 - 05 - 01), date!(2027 - 06 - 01))]
            ),
            "PERIODES_CHEVAUCHEES"
        );
        let t2_apres_t3 = p("T2", 2, date!(2027 - 05 - 01), date!(2027 - 06 - 01));
        let t3_tot = p("T3", 3, date!(2027 - 01 - 05), date!(2027 - 02 - 01));
        assert_eq!(code(&t2_apres_t3, &[t3_tot]), "PERIODES_DESORDONNEES");
        let inversee = p("T1", 1, date!(2026 - 12 - 01), date!(2026 - 11 - 01));
        assert_eq!(code(&inversee, &[]), "DATES_INVERSEES");
    }

    #[test]
    fn nom_propose_comme_la_reference() {
        assert_eq!(
            nom_de_classe_propose("8ème Année", None, "a"),
            "8ème Année A"
        );
        assert_eq!(
            nom_de_classe_propose("11ème Année", Some("SM"), "B"),
            "11ème Année SM B"
        );
        assert_eq!(nom_de_classe_propose("CM2", None, ""), "CM2");
        assert_eq!(
            nom_de_classe_propose("Terminale", Some("SM"), "a"),
            "Tle SM A"
        );
    }

    #[test]
    fn la_ligne_de_la_serie_l_emporte() {
        let (math, fr) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let (sm, se) = (Uuid::from_u128(10), Uuid::from_u128(11));
        let l = |id: u128, matiere, serie, coef| LigneDeProgramme {
            programme_id: Uuid::from_u128(id),
            matiere_id: matiere,
            serie_id: serie,
            coefficient: Centiemes::entier(coef),
        };
        let lignes = [
            l(100, math, None, 4),
            l(101, math, Some(sm), 7),
            l(102, fr, None, 3),
            l(103, fr, Some(se), 5),
        ];
        let sm_classe = programme_de_la_classe(&lignes, Some(sm));
        assert_eq!(
            sm_classe,
            vec![l(101, math, Some(sm), 7), l(102, fr, None, 3)]
        );
        // L'ordre de lecture ne change rien.
        let mut inverse = lignes.to_vec();
        inverse.reverse();
        let mut a = programme_de_la_classe(&inverse, Some(sm));
        a.sort_by_key(|x| x.programme_id);
        assert_eq!(a, sm_classe);
        let sans_serie = programme_de_la_classe(&lignes, None);
        assert_eq!(sans_serie, vec![l(100, math, None, 4), l(102, fr, None, 3)]);

        let reste = matieres_sans_enseignant(&sm_classe, &[Uuid::from_u128(101)]);
        assert_eq!(reste, vec![l(102, fr, None, 3)]);
    }
}
