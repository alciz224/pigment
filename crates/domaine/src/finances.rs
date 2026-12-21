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
}
