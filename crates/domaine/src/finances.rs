//! Les finances de l'école (section 13 de la référence ; `core/finances.py`).
//!
//! Tout est en francs guinéens entiers (D67) : aucun calcul ne perd ni n'invente un franc.

use time::{Date, Duration, Month};

use crate::scolarite::RefusScolarite;

fn refus(code: &'static str, message: impl Into<String>) -> RefusScolarite {
    RefusScolarite {
        code,
        message: message.into(),
        saisie: true,
    }
}

// --- Types de frais -------------------------------------------------------------------------

/// Le code d'un type de frais, en majuscules : `SCOLARITE`, `CANTINE`.
pub fn code_de_frais(code: &str) -> Result<String, RefusScolarite> {
    let c = code.trim().to_uppercase();
    if c.is_empty()
        || c.len() > 20
        || !c
            .chars()
            .all(|x| x.is_ascii_uppercase() || x.is_ascii_digit() || x == '_')
    {
        return Err(refus(
            "FORMAT_INVALIDE",
            "Le code d'un type de frais : lettres sans accent, chiffres ou « _ », 20 au plus (ex. SCOLARITE).",
        ));
    }
    Ok(c)
}

// --- Tarifs (D61) ---------------------------------------------------------------------------

pub fn verifier_tarif(montant: i64, cycle: bool, niveau: bool) -> Result<(), RefusScolarite> {
    if montant <= 0 {
        return Err(refus(
            "MONTANT_NON_POSITIF",
            "Un tarif est un montant en francs guinéens, supérieur à zéro.",
        ));
    }
    if cycle && niveau {
        return Err(refus(
            "PORTEE_DOUBLE",
            "Un tarif porte sur un cycle ou sur un niveau, pas les deux : le niveau appartient déjà à un cycle.",
        ));
    }
    Ok(())
}

/// La portée d'un tarif, telle que le choix du plus précis la lit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Portee<T> {
    pub tarif: T,
    pub cycle: Option<T>,
    pub niveau: Option<T>,
}

/// Le tarif d'un élève : **le plus précis l'emporte** — son niveau, sinon son cycle, sinon
/// l'école (D61).
pub fn tarif_applicable<T: Copy + PartialEq>(
    tarifs: &[Portee<T>],
    niveau: T,
    cycle: T,
) -> Option<T> {
    let du = |f: &dyn Fn(&Portee<T>) -> bool| tarifs.iter().find(|t| f(t)).map(|t| t.tarif);
    du(&|t| t.niveau == Some(niveau))
        .or_else(|| du(&|t| t.niveau.is_none() && t.cycle == Some(cycle)))
        .or_else(|| du(&|t| t.niveau.is_none() && t.cycle.is_none()))
}

// --- Échéanciers (D62) ----------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Echeance {
    pub libelle: String,
    pub date_limite: Date,
    pub montant: i64,
}

/// Parts égales au franc près, **le reste sur la dernière** : 500 000 en trois donne
/// 166 666, 166 666, 166 668.
pub fn repartir(montant: i64, parts: usize) -> Result<Vec<i64>, RefusScolarite> {
    let n = i64::try_from(parts).unwrap_or(i64::MAX);
    if parts == 0 || montant < n {
        return Err(refus(
            "MONTANT_TROP_PETIT",
            format!("{montant} GNF ne se coupent pas en {parts} échéances d'au moins un franc."),
        ));
    }
    let base = montant / n;
    let mut v = vec![base; parts];
    v[parts - 1] += montant - base * n;
    Ok(v)
}

/// Recalcule les montants d'un échéancier pour un nouveau montant, **en proportion** des
/// anciens ; dates et libellés gardés, le reste de l'arrondi sur la dernière.
pub fn reajuster(echeances: &[Echeance], montant: i64) -> Result<Vec<Echeance>, RefusScolarite> {
    let ancien: i64 = echeances.iter().map(|e| e.montant).sum();
    if echeances.is_empty() || ancien <= 0 {
        return Ok(Vec::new());
    }
    let mut v: Vec<Echeance> = echeances
        .iter()
        .map(|e| Echeance {
            montant: i64::try_from(
                i128::from(e.montant) * i128::from(montant) / i128::from(ancien),
            )
            .unwrap_or(i64::MAX),
            ..e.clone()
        })
        .collect();
    let somme: i64 = v.iter().map(|e| e.montant).sum();
    if let Some(d) = v.last_mut() {
        d.montant += montant - somme;
    }
    if v.iter().any(|e| e.montant <= 0) {
        return Err(refus(
            "MONTANT_TROP_PETIT",
            "Ce montant est trop petit pour l'échéancier du tarif : reposer l'échéancier.",
        ));
    }
    Ok(v)
}

/// Un échéancier posé par l'école : la somme fait **exactement** le montant du tarif.
pub fn verifier_echeancier(
    montant: i64,
    echeances: &[Echeance],
    debut: Date,
    fin: Date,
) -> Result<(), RefusScolarite> {
    if echeances.is_empty() {
        return Err(refus(
            "ECHEANCIER_VIDE",
            "Un échéancier a au moins une échéance.",
        ));
    }
    for e in echeances {
        if e.libelle.trim().is_empty() {
            return Err(refus(
                "CHAMP_OBLIGATOIRE",
                "Chaque échéance porte un libellé (ex. Octobre).",
            ));
        }
        if e.montant <= 0 {
            return Err(refus(
                "MONTANT_NON_POSITIF",
                "Chaque échéance porte un montant supérieur à zéro.",
            ));
        }
        if e.date_limite < debut || e.date_limite > fin {
            return Err(refus(
                "ECHEANCE_HORS_ANNEE",
                format!(
                    "L'échéance « {} » tombe hors de l'année scolaire.",
                    e.libelle.trim()
                ),
            ));
        }
    }
    let mut dates: Vec<Date> = echeances.iter().map(|e| e.date_limite).collect();
    dates.sort();
    if dates.windows(2).any(|w| w[0] == w[1]) {
        return Err(refus(
            "ECHEANCES_MEME_JOUR",
            "Deux échéances tombent le même jour : les regrouper en une seule.",
        ));
    }
    let total: i64 = echeances.iter().map(|e| e.montant).sum();
    if total != montant {
        return Err(refus(
            "ECHEANCIER_INCOMPLET",
            format!(
                "Les échéances font {total} GNF, le tarif {montant} GNF : {} GNF d'écart.",
                (montant - total).abs()
            ),
        ));
    }
    Ok(())
}

/// Les modèles proposés à l'école (D62), toujours modifiables ensuite.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "modele", rename_all = "snake_case")]
pub enum Modele {
    /// Une seule échéance, ce jour-là (vide : le début de l'année).
    Unique { date: Option<Date> },
    /// Une échéance par période du calendrier, N jours après son début.
    ParPeriode { jours_apres_debut: i16 },
    /// Une échéance par mois de l'année, ce jour du mois (fin du mois s'il manque).
    Mensuel { jour: u8 },
    /// N tranches à intervalles égaux sur l'année [HYPOTHÈSE].
    Tranches { nombre: u8 },
}

/// Une période du calendrier : libellé, début, fin.
pub type PeriodeDuCalendrier = (String, Date, Date);

const MOIS: [&str; 12] = [
    "Janvier",
    "Février",
    "Mars",
    "Avril",
    "Mai",
    "Juin",
    "Juillet",
    "Août",
    "Septembre",
    "Octobre",
    "Novembre",
    "Décembre",
];

fn jour_du_mois(annee: i32, mois: Month, jour: u8) -> Date {
    let dernier = mois.length(annee);
    Date::from_calendar_date(annee, mois, jour.clamp(1, dernier)).unwrap_or(
        // Impossible : le jour est ramené dans le mois.
        Date::MIN,
    )
}

/// Ce que le moteur propose ; rien n'est écrit.
pub fn proposer(
    modele: &Modele,
    montant: i64,
    debut: Date,
    fin: Date,
    periodes: &[PeriodeDuCalendrier],
) -> Result<Vec<Echeance>, RefusScolarite> {
    let dates: Vec<(String, Date)> = match modele {
        Modele::Unique { date } => vec![("Paiement unique".into(), date.unwrap_or(debut))],
        Modele::ParPeriode { jours_apres_debut } => {
            if periodes.is_empty() {
                return Err(refus(
                    "CALENDRIER_NON_DECOUPE",
                    "Le calendrier de ce cycle n'a pas encore de périodes.",
                ));
            }
            periodes
                .iter()
                .map(|(l, d, f)| {
                    let limite = *d + Duration::days(i64::from(*jours_apres_debut).max(0));
                    (l.clone(), limite.min(*f))
                })
                .collect()
        }
        Modele::Mensuel { jour } => {
            let mut v = Vec::new();
            let (mut a, mut m) = (debut.year(), debut.month());
            while (a, m as u8) <= (fin.year(), fin.month() as u8) {
                let d = jour_du_mois(a, m, *jour);
                if d >= debut && d <= fin {
                    v.push((format!("{} {a}", MOIS[m as usize - 1]), d));
                }
                if m == Month::December {
                    a += 1;
                }
                m = m.next();
            }
            if v.is_empty() {
                v.push((
                    format!("{} {}", MOIS[debut.month() as usize - 1], debut.year()),
                    debut,
                ));
            }
            v
        }
        Modele::Tranches { nombre } => {
            let n = i64::from((*nombre).max(1));
            let duree = (fin - debut).whole_days();
            (0..n)
                .map(|k| {
                    (
                        format!("Tranche {}", k + 1),
                        debut + Duration::days(duree * k / n),
                    )
                })
                .collect()
        }
    };
    let parts = repartir(montant, dates.len())?;
    Ok(dates
        .into_iter()
        .zip(parts)
        .map(|((libelle, date_limite), montant)| Echeance {
            libelle,
            date_limite,
            montant,
        })
        .collect())
}

/// La même date un an plus tard ; le 29 février devient le 28 (reconduction).
pub fn decaler_d_un_an(jour: Date) -> Date {
    jour.replace_year(jour.year() + 1)
        .or_else(|_| {
            jour.replace_day(28)
                .and_then(|d| d.replace_year(jour.year() + 1))
        })
        .unwrap_or(jour)
}

// --- Ce que doit un élève (D63) -------------------------------------------------------------

/// Les échéances d'un élève arrivé en cours d'année : celles qui ne sont pas encore échues,
/// **au moins la dernière** (sinon il ne devrait rien du tout).
pub fn echeances_a_retenir(echeances: &[Echeance], arrivee: Date) -> Vec<Echeance> {
    let mut v: Vec<Echeance> = echeances
        .iter()
        .filter(|e| e.date_limite >= arrivee)
        .cloned()
        .collect();
    if v.is_empty()
        && let Some(d) = echeances.iter().max_by_key(|e| e.date_limite)
    {
        v.push(d.clone());
    }
    v
}

/// Ce qu'il reste à payer. **Jamais stocké, toujours calculé** ; jamais négatif.
pub fn restant_du(montant_initial: i64, reductions: i64, verse: i64) -> i64 {
    (montant_initial - reductions - verse).max(0)
}

/// Où en est une échéance, à une date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EtatEcheance {
    Payee,
    Partielle,
    EnRetard,
    AVenir,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EcheanceRemplie {
    pub libelle: String,
    pub date_limite: Date,
    pub montant: i64,
    pub verse: i64,
    pub etat: EtatEcheance,
}

impl EcheanceRemplie {
    pub fn reste(&self) -> i64 {
        (self.montant - self.verse).max(0)
    }
}

/// Répartit ce qui a été versé sur les échéances, **dans l'ordre des dates** : c'est lui qui
/// dit quelle échéance est en retard (D62).
pub fn remplir(echeances: &[Echeance], verse: i64, le: Date) -> Vec<EcheanceRemplie> {
    let mut triees: Vec<&Echeance> = echeances.iter().collect();
    triees.sort_by_key(|e| e.date_limite);
    let mut restant = verse.max(0);
    triees
        .into_iter()
        .map(|e| {
            let pris = restant.min(e.montant);
            restant -= pris;
            let etat = if pris >= e.montant {
                EtatEcheance::Payee
            } else if e.date_limite < le {
                EtatEcheance::EnRetard
            } else if pris > 0 {
                EtatEcheance::Partielle
            } else {
                EtatEcheance::AVenir
            };
            EcheanceRemplie {
                libelle: e.libelle.clone(),
                date_limite: e.date_limite,
                montant: e.montant,
                verse: pris,
                etat,
            }
        })
        .collect()
}

/// Ce qui est **en retard** à la date, pas ce qui reste à payer : une échéance de juin
/// n'est pas un impayé en octobre.
pub fn impaye(echeances: &[EcheanceRemplie], le: Date) -> i64 {
    echeances
        .iter()
        .filter(|e| e.date_limite < le)
        .map(EcheanceRemplie::reste)
        .sum()
}

// --- Réductions (D64, D142) -----------------------------------------------------------------

/// La valeur d'une réduction : pourcentage entier de 1 à 100, ou montant > 0.
pub fn verifier_valeur(pourcentage: bool, valeur: i64) -> Result<(), RefusScolarite> {
    if valeur <= 0 || (pourcentage && valeur > 100) {
        return Err(refus(
            "VALEUR_INVALIDE",
            if pourcentage {
                "Un pourcentage de réduction est un entier de 1 à 100."
            } else {
                "Une réduction en montant est supérieure à zéro."
            },
        ));
    }
    Ok(())
}

/// Le montant d'une réduction, figé à l'octroi. Un pourcentage se calcule sur le **montant
/// initial**, arrondi vers le bas : le franc restant reste dû à l'école.
pub fn montant_de_reduction(pourcentage: bool, valeur: i64, montant_initial: i64) -> i64 {
    if pourcentage {
        i64::try_from(i128::from(montant_initial) * i128::from(valeur) / 100).unwrap_or(i64::MAX)
    } else {
        valeur
    }
}

/// Une réduction accordée : un motif, un montant, jamais au-delà du restant dû (D142).
pub fn verifier_reduction(montant: i64, restant: i64, motif: &str) -> Result<(), RefusScolarite> {
    if motif.trim().is_empty() {
        return Err(refus(
            "MOTIF_OBLIGATOIRE",
            "Dire pourquoi cette réduction est accordée.",
        ));
    }
    if montant <= 0 {
        return Err(refus(
            "REDUCTION_NULLE",
            "Cette réduction ne retire rien : vérifier le pourcentage ou le montant.",
        ));
    }
    if montant > restant {
        return Err(refus(
            "REDUCTION_TROP_ELEVEE",
            format!(
                "Cette réduction ({montant} GNF) dépasse ce qu'il reste à payer ({restant} GNF) : elle créerait un trop-perçu."
            ),
        ));
    }
    Ok(())
}

/// Répartit une réduction sur les échéances **non payées**, en proportion de leur reste ;
/// le reste de l'arrondi sur la dernière qui doit encore. Alignée sur `echeances`.
pub fn repartir_sur_impayees(echeances: &[EcheanceRemplie], reduction: i64) -> Vec<i64> {
    let restes: Vec<i64> = echeances.iter().map(EcheanceRemplie::reste).collect();
    let total: i64 = restes.iter().sum();
    if total <= 0 || reduction <= 0 {
        return vec![0; echeances.len()];
    }
    let r = reduction.min(total);
    let mut parts: Vec<i64> = restes
        .iter()
        .map(|x| i64::try_from(i128::from(*x) * i128::from(r) / i128::from(total)).unwrap_or(0))
        .collect();
    let manque = r - parts.iter().sum::<i64>();
    if let Some(i) = restes.iter().rposition(|x| *x > 0) {
        parts[i] += manque;
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    fn e(libelle: &str, d: Date, montant: i64) -> Echeance {
        Echeance {
            libelle: libelle.into(),
            date_limite: d,
            montant,
        }
    }

    #[test]
    fn repartir_ne_perd_jamais_un_franc() {
        assert_eq!(
            repartir(500_000, 3).expect("3"),
            [166_666, 166_666, 166_668]
        );
        for (m, n) in [(1, 1), (7, 7), (1_000_001, 9), (450_000, 10)] {
            let v = repartir(m, n).expect("parts");
            assert_eq!(v.iter().sum::<i64>(), m);
            assert!(v.iter().all(|x| *x > 0));
        }
        assert_eq!(
            repartir(2, 3).expect_err("trop petit").code,
            "MONTANT_TROP_PETIT"
        );
        assert_eq!(repartir(5, 0).expect_err("zéro").code, "MONTANT_TROP_PETIT");
    }

    #[test]
    fn le_plus_precis_l_emporte() {
        let ecole = Portee {
            tarif: 1,
            cycle: None,
            niveau: None,
        };
        let college = Portee {
            tarif: 2,
            cycle: Some(10),
            niveau: None,
        };
        let terminale = Portee {
            tarif: 3,
            cycle: None,
            niveau: Some(100),
        };
        let tous = [ecole, college, terminale];
        assert_eq!(tarif_applicable(&tous, 100, 10), Some(3));
        assert_eq!(tarif_applicable(&tous, 101, 10), Some(2));
        assert_eq!(tarif_applicable(&tous, 200, 20), Some(1));
        assert_eq!(tarif_applicable(&[college], 200, 20), None);
        // L'ordre des lignes ne change rien.
        assert_eq!(
            tarif_applicable(&[terminale, college, ecole], 100, 10),
            Some(3)
        );
    }

    #[test]
    fn tarifs_et_codes() {
        assert_eq!(code_de_frais(" scolarite ").expect("code"), "SCOLARITE");
        assert_eq!(
            code_de_frais("FRAIS-1").expect_err("tiret").code,
            "FORMAT_INVALIDE"
        );
        assert_eq!(code_de_frais("").expect_err("vide").code, "FORMAT_INVALIDE");
        assert_eq!(
            verifier_tarif(0, false, false).expect_err("zéro").code,
            "MONTANT_NON_POSITIF"
        );
        assert_eq!(
            verifier_tarif(5, true, true).expect_err("deux").code,
            "PORTEE_DOUBLE"
        );
        assert!(verifier_tarif(5, false, true).is_ok());
    }

    #[test]
    fn un_echeancier_fait_exactement_le_montant() {
        let (d, f) = (date!(2026 - 10 - 01), date!(2027 - 06 - 30));
        let ok = [
            e("Octobre", date!(2026 - 10 - 05), 60),
            e("Janvier", date!(2027 - 01 - 05), 40),
        ];
        assert!(verifier_echeancier(100, &ok, d, f).is_ok());
        let code = |v: &[Echeance]| verifier_echeancier(100, v, d, f).expect_err("refus").code;
        assert_eq!(code(&[]), "ECHEANCIER_VIDE");
        assert_eq!(
            code(&[e("A", date!(2026 - 10 - 05), 0)]),
            "MONTANT_NON_POSITIF"
        );
        assert_eq!(
            code(&[e("A", date!(2027 - 07 - 01), 100)]),
            "ECHEANCE_HORS_ANNEE"
        );
        assert_eq!(
            code(&[
                e("A", date!(2026 - 10 - 05), 50),
                e("B", date!(2026 - 10 - 05), 50)
            ]),
            "ECHEANCES_MEME_JOUR"
        );
        let r = verifier_echeancier(100, &ok[..1], d, f).expect_err("manque");
        assert_eq!(r.code, "ECHEANCIER_INCOMPLET");
        assert!(r.message.contains("40 GNF"), "{}", r.message);
        assert_eq!(
            code(&[e(" ", date!(2026 - 10 - 05), 100)]),
            "CHAMP_OBLIGATOIRE"
        );
    }

    #[test]
    fn modeles_proposes() {
        let (d, f) = (date!(2026 - 10 - 01), date!(2027 - 06 - 30));
        let mensuel = proposer(&Modele::Mensuel { jour: 31 }, 900_000, d, f, &[]).expect("mensuel");
        assert_eq!(mensuel.len(), 9, "octobre à juin");
        assert_eq!(mensuel[0].libelle, "Octobre 2026");
        assert_eq!(
            mensuel[4].date_limite,
            date!(2027 - 02 - 28),
            "février n'est pas perdu"
        );
        assert!(mensuel.iter().all(|x| x.montant == 100_000));
        // Le 5 : octobre commence le 1er, le 5 y est.
        let le5 = proposer(
            &Modele::Mensuel { jour: 5 },
            9,
            date!(2026 - 10 - 06),
            f,
            &[],
        )
        .expect("le 5");
        assert_eq!(
            le5[0].date_limite,
            date!(2026 - 11 - 05),
            "le 5 octobre est avant le début"
        );
        let unique = proposer(&Modele::Unique { date: None }, 50_000, d, f, &[]).expect("unique");
        assert_eq!(unique, [e("Paiement unique", d, 50_000)]);
        let periodes = vec![
            ("Trimestre 1".to_owned(), d, date!(2026 - 12 - 20)),
            (
                "Trimestre 2".to_owned(),
                date!(2027 - 01 - 05),
                date!(2027 - 01 - 10),
            ),
        ];
        let p = proposer(
            &Modele::ParPeriode {
                jours_apres_debut: 15,
            },
            101,
            d,
            f,
            &periodes,
        )
        .expect("par période");
        assert_eq!(p[0].date_limite, date!(2026 - 10 - 16));
        assert_eq!(
            p[1].date_limite,
            date!(2027 - 01 - 10),
            "jamais après la fin de la période"
        );
        assert_eq!((p[0].montant, p[1].montant), (50, 51));
        let r = proposer(
            &Modele::ParPeriode {
                jours_apres_debut: 15,
            },
            101,
            d,
            f,
            &[],
        );
        assert_eq!(r.expect_err("sans période").code, "CALENDRIER_NON_DECOUPE");
        let t = proposer(&Modele::Tranches { nombre: 3 }, 300, d, f, &[]).expect("tranches");
        assert_eq!(t[0].date_limite, d);
        assert!(
            t.windows(2).all(|w| w[0].date_limite < w[1].date_limite),
            "jamais le même jour"
        );
        // Chaque proposition est un échéancier valide.
        for v in [&mensuel, &unique, &p, &t] {
            let total = v.iter().map(|x| x.montant).sum();
            assert!(verifier_echeancier(total, v, d, f).is_ok());
        }
    }

    #[test]
    fn reajuster_garde_les_dates_et_le_total() {
        let v = [
            e("A", date!(2026 - 10 - 05), 60),
            e("B", date!(2027 - 01 - 05), 40),
        ];
        let r = reajuster(&v, 1001).expect("réajusté");
        assert_eq!((r[0].montant, r[1].montant), (600, 401));
        assert_eq!(r[0].date_limite, v[0].date_limite);
        assert_eq!(
            reajuster(&v, 1).expect_err("trop petit").code,
            "MONTANT_TROP_PETIT"
        );
        assert!(reajuster(&[], 50).expect("vide").is_empty());
    }

    #[test]
    fn un_an_plus_tard() {
        assert_eq!(
            decaler_d_un_an(date!(2026 - 10 - 05)),
            date!(2027 - 10 - 05)
        );
        assert_eq!(
            decaler_d_un_an(date!(2028 - 02 - 29)),
            date!(2029 - 02 - 28)
        );
    }

    #[test]
    fn arrivee_en_cours_d_annee() {
        let v = vec![
            e("Oct", date!(2026 - 10 - 31), 100),
            e("Jan", date!(2027 - 01 - 31), 100),
            e("Avr", date!(2027 - 04 - 30), 100),
        ];
        assert_eq!(echeances_a_retenir(&v, date!(2027 - 01 - 31)).len(), 2);
        let tard = echeances_a_retenir(&v, date!(2027 - 06 - 01));
        assert_eq!(tard, vec![e("Avr", date!(2027 - 04 - 30), 100)]);
        assert!(echeances_a_retenir(&[], date!(2027 - 06 - 01)).is_empty());
    }

    #[test]
    fn echeances_remplies_dans_l_ordre_des_dates() {
        let v = vec![
            e("Jan", date!(2027 - 01 - 31), 100),
            e("Oct", date!(2026 - 10 - 31), 100),
            e("Avr", date!(2027 - 04 - 30), 100),
        ];
        let r = remplir(&v, 150, date!(2027 - 02 - 15));
        let etats: Vec<_> = r
            .iter()
            .map(|x| (x.libelle.as_str(), x.verse, x.etat))
            .collect();
        assert_eq!(
            etats,
            vec![
                ("Oct", 100, EtatEcheance::Payee),
                ("Jan", 50, EtatEcheance::EnRetard),
                ("Avr", 0, EtatEcheance::AVenir),
            ]
        );
        assert_eq!(impaye(&r, date!(2027 - 02 - 15)), 50);
        let avant = remplir(&v, 150, date!(2027 - 01 - 01));
        assert_eq!(avant[1].etat, EtatEcheance::Partielle);
        assert_eq!(impaye(&avant, date!(2027 - 01 - 01)), 0);
        assert_eq!(restant_du(300, 50, 400), 0);
    }

    #[test]
    fn reductions() {
        assert_eq!(montant_de_reduction(true, 10, 500_001), 50_000);
        assert_eq!(montant_de_reduction(false, 75_000, 500_000), 75_000);
        assert_eq!(
            verifier_valeur(true, 101).expect_err("101").code,
            "VALEUR_INVALIDE"
        );
        assert_eq!(
            verifier_valeur(false, 0).expect_err("0").code,
            "VALEUR_INVALIDE"
        );
        assert!(verifier_valeur(true, 100).is_ok());
        assert_eq!(
            verifier_reduction(10, 100, " ").expect_err("motif").code,
            "MOTIF_OBLIGATOIRE"
        );
        assert_eq!(
            verifier_reduction(0, 100, "x").expect_err("nulle").code,
            "REDUCTION_NULLE"
        );
        assert_eq!(
            verifier_reduction(101, 100, "x").expect_err("trop").code,
            "REDUCTION_TROP_ELEVEE"
        );
        assert!(verifier_reduction(100, 100, "x").is_ok());
    }

    #[test]
    fn reduction_sur_les_echeances_non_payees() {
        let v = vec![
            e("Oct", date!(2026 - 10 - 31), 100_000),
            e("Jan", date!(2027 - 01 - 31), 100_000),
            e("Avr", date!(2027 - 04 - 30), 200_000),
        ];
        // Octobre payé : rien sur lui ; 100 001 en proportion 1/3, 2/3, reste sur la dernière.
        let r = remplir(&v, 100_000, date!(2026 - 11 - 01));
        assert_eq!(repartir_sur_impayees(&r, 100_001), vec![0, 33_333, 66_668]);
        // Le reste de l'arrondi ne tombe pas sur une échéance payée.
        let fin_payee = remplir(
            &[
                e("A", date!(2026 - 10 - 31), 3),
                e("B", date!(2026 - 11 - 30), 3),
            ],
            0,
            date!(2026 - 10 - 01),
        );
        assert_eq!(repartir_sur_impayees(&fin_payee, 5), vec![2, 3]);
        assert_eq!(repartir_sur_impayees(&r, 0), vec![0, 0, 0]);
    }
}
