//! Les finances de l'école (section 13 de la référence ; `core/finances.py`).
//!
//! Tout est en francs guinéens entiers (D67) : aucun calcul ne perd ni n'invente un franc.

use time::{Date, Duration, Month};

use crate::enums::Consequence;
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
/// anciens ; dates et libellés gardés, le reste de l'arrondi sur la dernière. **Des parts égales
/// restent égales** : 250 000 en trois, porté à 300 000, fait 100 000 trois fois, pas 99 999.
pub fn reajuster(echeances: &[Echeance], montant: i64) -> Result<Vec<Echeance>, RefusScolarite> {
    let ancien: i64 = echeances.iter().map(|e| e.montant).sum();
    if echeances.is_empty() || ancien <= 0 {
        return Ok(Vec::new());
    }
    if let Ok(egales) = repartir(ancien, echeances.len())
        && echeances.iter().map(|e| e.montant).eq(egales)
    {
        return Ok(echeances
            .iter()
            .zip(repartir(montant, echeances.len())?)
            .map(|(e, montant)| Echeance {
                montant,
                ..e.clone()
            })
            .collect());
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

// --- Encaisser (D66, D148) --------------------------------------------------------------------

/// Le préfixe de l'école sur un reçu : son code officiel, sinon les six premières lettres
/// de son nom (majuscules, lettres et chiffres).
pub fn code_ecole(code_officiel: Option<&str>, nom: &str) -> String {
    if let Some(c) = code_officiel.map(str::trim).filter(|c| !c.is_empty()) {
        return c.to_uppercase().chars().take(10).collect();
    }
    let lettres: String = nom
        .to_uppercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(6)
        .collect();
    if lettres.is_empty() {
        "ECOLE".into()
    } else {
        lettres
    }
}

/// Le numéro d'un reçu : `<école>-<appareil>-<année>-<séquence>`, la séquence sur quatre
/// chiffres au moins. Deux appareils ne produisent jamais le même numéro (D66, D148).
pub fn numero_de_recu(ecole: &str, appareil: &str, annee: i32, sequence: i32) -> String {
    format!("{ecole}-{appareil}-{annee}-{sequence:04}")
}

/// Ce qu'une ligne d'un paiement règle sur un frais.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Ligne<T> {
    pub frais: T,
    pub montant: i64,
}

/// Le premier jour où une année accepte un paiement ou un arrêté : son début ou, s'il n'est pas
/// encore arrivé, le jour où l'école l'a ouverte (on réinscrit et on paie avant la rentrée,
/// D-089). Une date d'avant la rentrée n'est jamais future.
pub fn premier_jour_de_caisse(
    debut: Date,
    ouverte_le: Date,
    date: Date,
    aujourd_hui: Date,
) -> Date {
    if date < debut && date <= aujourd_hui {
        debut.min(ouverte_le)
    } else {
        debut
    }
}

/// Un encaissement : la somme des lignes fait le montant du reçu, aucune ligne ne dépasse
/// le restant dû de son frais (pas de trop-perçu, D66). `restants` : chaque frais réglable
/// et ce qu'il en reste.
///
/// `debut` : la première date permise (voir [`premier_jour_de_caisse`]).
/// `fin` : la dernière date permise, soit la fin de l'année, soit aujourd'hui s'il est plus
/// tard (un arriéré se paie après la fin de l'année, jamais à une date future).
pub fn verifier_paiement<T: Copy + PartialEq>(
    montant: i64,
    payeur: &str,
    date: Date,
    debut: Date,
    fin: Date,
    lignes: &[Ligne<T>],
    restants: &[(T, i64)],
) -> Result<(), RefusScolarite> {
    if montant <= 0 {
        return Err(refus(
            "MONTANT_NON_POSITIF",
            "Un paiement porte un montant supérieur à zéro.",
        ));
    }
    if payeur.trim().is_empty() {
        return Err(refus(
            "PAYEUR_OBLIGATOIRE",
            "Écrire le nom de la personne qui paie : c'est ce qui permet de retrouver le reçu.",
        ));
    }
    if date < debut || date > fin {
        return Err(refus(
            "DATE_HORS_ANNEE",
            "Cette date ne tombe pas dans l'année scolaire.",
        ));
    }
    if lignes.is_empty() {
        return Err(refus(
            "LIGNES_OBLIGATOIRES",
            "Dire quels frais ce paiement règle.",
        ));
    }
    let total: i64 = lignes.iter().map(|l| l.montant).sum();
    if total != montant {
        return Err(refus(
            "PAIEMENT_INCOMPLET",
            format!(
                "Les lignes font {total} GNF, le reçu {montant} GNF : le reçu ne dirait pas la même chose que le compte de l'élève."
            ),
        ));
    }
    for (k, l) in lignes.iter().enumerate() {
        if l.montant <= 0 {
            return Err(refus(
                "MONTANT_NON_POSITIF",
                "Chaque ligne porte un montant supérieur à zéro.",
            ));
        }
        if lignes[..k].iter().any(|x| x.frais == l.frais) {
            return Err(refus(
                "LIGNE_EN_DOUBLE",
                "Deux lignes règlent le même frais : les regrouper.",
            ));
        }
        let Some((_, reste)) = restants.iter().find(|(f, _)| *f == l.frais) else {
            return Err(refus("FRAIS_INCONNU", "Un des frais réglés n'existe pas."));
        };
        if l.montant > *reste {
            return Err(refus(
                "TROP_PERCU",
                format!(
                    "Un versement de {} GNF dépasse ce qu'il reste à payer sur ce frais ({reste} GNF) : l'école devrait rembourser la différence.",
                    l.montant
                ),
            ));
        }
    }
    Ok(())
}

/// Propose la répartition d'un encaissement : les frais dont l'échéance impayée est **la
/// plus ancienne** d'abord. `dus` : (frais, date de cette échéance, restant dû). Rend les
/// lignes et ce qui ne se place pas (refusé à l'encaissement).
pub fn repartir_sur_les_frais<T: Copy>(
    dus: &[(T, Date, i64)],
    montant: i64,
) -> (Vec<Ligne<T>>, i64) {
    let mut tries: Vec<&(T, Date, i64)> = dus.iter().collect();
    tries.sort_by_key(|d| d.1);
    let mut restant = montant.max(0);
    let mut lignes = Vec::new();
    for (f, _, reste) in tries {
        if restant == 0 {
            break;
        }
        let pris = restant.min(*reste);
        if pris > 0 {
            lignes.push(Ligne {
                frais: *f,
                montant: pris,
            });
            restant -= pris;
        }
    }
    (lignes, restant)
}

// --- Arrêté de caisse (D69) --------------------------------------------------------------------

/// Établir son arrêté : compté ≥ 0, un écart non nul s'explique.
pub fn verifier_arrete(comptees: i64, ecart: i64, commentaire: &str) -> Result<(), RefusScolarite> {
    if comptees < 0 {
        return Err(refus(
            "MONTANT_NON_POSITIF",
            "Un montant compté ne peut pas être négatif.",
        ));
    }
    if ecart != 0 && commentaire.trim().is_empty() {
        return Err(refus(
            "COMMENTAIRE_OBLIGATOIRE",
            format!(
                "L'écart de {ecart} GNF doit être expliqué : c'est ce commentaire qui servira à retrouver l'erreur."
            ),
        ));
    }
    Ok(())
}

/// Ce que lit le comptable en fermant sa caisse.
pub fn message_d_arrete(ecart: i64, retardataires: i64) -> String {
    let mut m = match ecart.cmp(&0) {
        std::cmp::Ordering::Equal => "La caisse tombe juste.".to_owned(),
        std::cmp::Ordering::Greater => {
            format!("Excédent de {ecart} GNF : un encaissement a-t-il été oublié ?")
        }
        std::cmp::Ordering::Less => format!("Manque de {} GNF.", -ecart),
    };
    if retardataires > 0 {
        m.push_str(&format!(
            " {retardataires} encaissement(s) d'un jour précédent entrent dans cet arrêté."
        ));
    }
    m
}

// --- Le montant en toutes lettres (reçu) -----------------------------------------------------

const UNITES: [&str; 17] = [
    "zéro", "un", "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "neuf", "dix", "onze",
    "douze", "treize", "quatorze", "quinze", "seize",
];

fn dizaine(d: u64) -> &'static str {
    match d {
        20 => "vingt",
        30 => "trente",
        40 => "quarante",
        50 => "cinquante",
        60 => "soixante",
        _ => "quatre-vingt",
    }
}

/// `accorde` est faux quand « mille » suit : « quatre-vingt mille ».
fn sous_cent(n: u64, accorde: bool) -> String {
    let u = |k: u64| UNITES[usize::try_from(k).unwrap_or(0)];
    if n < 17 {
        return u(n).into();
    }
    if n < 20 {
        return format!("dix-{}", u(n - 10));
    }
    let (d, reste) = match n {
        ..70 => (n / 10 * 10, n % 10),
        70..80 => (60, n - 60),
        _ => (80, n - 80),
    };
    let mot = dizaine(d);
    match reste {
        0 if d == 80 && accorde => format!("{mot}s"),
        0 => mot.into(),
        1 if d <= 60 => format!("{mot} et un"),
        11 if d == 60 => format!("{mot} et onze"),
        10.. => format!("{mot}-{}", sous_cent(reste, true)),
        _ => format!("{mot}-{}", u(reste)),
    }
}

fn sous_mille(n: u64, accorde: bool) -> String {
    if n < 100 {
        return sous_cent(n, accorde);
    }
    let (c, reste) = (n / 100, n % 100);
    let debut = if c == 1 {
        "cent".to_owned()
    } else {
        format!("{} cent", UNITES[usize::try_from(c).unwrap_or(0)])
    };
    if reste == 0 {
        if c > 1 && accorde {
            format!("{debut}s")
        } else {
            debut
        }
    } else {
        format!("{debut} {}", sous_cent(reste, true))
    }
}

/// Un montant en toutes lettres, pour un reçu : un chiffre se retouche, une phrase non.
pub fn en_lettres(montant: i64) -> String {
    let m = montant.unsigned_abs();
    if m == 0 {
        return "zéro franc guinéen".into();
    }
    let (milliards, reste) = (m / 1_000_000_000, m % 1_000_000_000);
    let (millions, reste) = (reste / 1_000_000, reste % 1_000_000);
    let (milliers, unites) = (reste / 1_000, reste % 1_000);
    let mut v = Vec::new();
    let s = |n: u64| if n > 1 { "s" } else { "" };
    if milliards > 0 {
        v.push(format!(
            "{} milliard{}",
            sous_mille(milliards, true),
            s(milliards)
        ));
    }
    if millions > 0 {
        v.push(format!(
            "{} million{}",
            sous_mille(millions, true),
            s(millions)
        ));
    }
    if milliers == 1 {
        v.push("mille".into());
    } else if milliers > 1 {
        v.push(format!("{} mille", sous_mille(milliers, false)));
    }
    if unites > 0 {
        v.push(sous_mille(unites, true));
    }
    let de = if (millions > 0 || milliards > 0) && milliers == 0 && unites == 0 {
        "de "
    } else {
        ""
    };
    format!("{} {de}franc{p} guinéen{p}", v.join(" "), p = s(m))
}

// --- Impayés (D68, D143) -----------------------------------------------------------------------

/// Une conséquence que l'école a choisie, telle que l'évaluation la lit. `type_frais` vide :
/// tous les types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Politique<T> {
    pub consequence: Consequence,
    pub type_frais: Option<T>,
    pub jours_apres_echeance: i32,
    pub montant_minimum: Option<i64>,
}

/// Ce qui est en retard sur un type de frais, et depuis quand (l'échéance impayée la plus
/// ancienne).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retard<T> {
    pub type_frais: T,
    pub montant: i64,
    pub plus_ancienne: Date,
}

/// Les retards d'un élève par type de frais, à la date `le` : les échéances passées
/// (`date_limite < le`) et pas encore réglées.
pub fn retards<T: Clone + PartialEq>(
    frais: &[(T, &[EcheanceRemplie])],
    le: Date,
) -> Vec<Retard<T>> {
    let mut v: Vec<Retard<T>> = Vec::new();
    for (t, echeances) in frais {
        for e in echeances
            .iter()
            .filter(|e| e.date_limite < le && e.reste() > 0)
        {
            match v.iter_mut().find(|r| r.type_frais == *t) {
                Some(r) => {
                    r.montant += e.reste();
                    r.plus_ancienne = r.plus_ancienne.min(e.date_limite);
                }
                None => v.push(Retard {
                    type_frais: t.clone(),
                    montant: e.reste(),
                    plus_ancienne: e.date_limite,
                }),
            }
        }
    }
    v
}

/// Une politique : délai en jours ≥ 0, montant minimum vide ou > 0.
pub fn verifier_politique(jours: i32, montant_minimum: Option<i64>) -> Result<(), RefusScolarite> {
    if jours < 0 {
        return Err(refus(
            "DELAI_NEGATIF",
            "Un délai après échéance se compte en jours, à partir de 0.",
        ));
    }
    if montant_minimum.is_some_and(|m| m <= 0) {
        return Err(refus(
            "MONTANT_NON_POSITIF",
            "Le montant minimum est une somme en francs guinéens, ou rien du tout pour déclencher dès le premier franc.",
        ));
    }
    Ok(())
}

/// Cette politique se déclenche-t-elle à la date `le` ? Il faut, sur les types qu'elle
/// vise, un retard dont le **délai de l'école** est écoulé (une famille qui paie le 6 pour
/// une échéance du 5 n'est pas bloquée), et au moins le **montant minimum** (bloquer une
/// réinscription pour mille francs oubliés ferait plus de mal que de bien).
pub fn politique_declenchee<T: PartialEq>(
    p: &Politique<T>,
    retards: &[Retard<T>],
    le: Date,
) -> bool {
    let montant: i64 = retards
        .iter()
        .filter(|r| p.type_frais.as_ref().is_none_or(|t| *t == r.type_frais))
        .filter(|r| (le - r.plus_ancienne).whole_days() >= i64::from(p.jours_apres_echeance))
        .map(|r| r.montant)
        .sum();
    montant > 0 && p.montant_minimum.is_none_or(|m| montant >= m)
}

/// Les conséquences qui s'appliquent à cet élève à la date `le`, dans l'ordre des
/// politiques, chacune une fois. Une dérogation retire **sa** conséquence seulement :
/// autoriser la remise d'un bulletin n'autorise pas la réinscription.
pub fn consequences_applicables<T: PartialEq>(
    politiques: &[Politique<T>],
    retards: &[Retard<T>],
    le: Date,
    derogations: &[Consequence],
) -> Vec<Consequence> {
    let mut v = Vec::new();
    for p in politiques {
        if derogations.contains(&p.consequence) || v.contains(&p.consequence) {
            continue;
        }
        if politique_declenchee(p, retards, le) {
            v.push(p.consequence);
        }
    }
    v
}

/// Accorder une dérogation : un motif (il expliquera en juin pourquoi cet élève a eu son
/// bulletin et un autre non) ; une date de fin pas déjà passée, et pas au-delà de l'année
/// tant qu'elle court (`fin_annee` vide : l'année est finie ou close).
pub fn verifier_derogation(
    motif: &str,
    date_fin: Option<Date>,
    aujourd_hui: Date,
    fin_annee: Option<Date>,
) -> Result<(), RefusScolarite> {
    if motif.trim().is_empty() {
        return Err(refus(
            "MOTIF_OBLIGATOIRE",
            "Dire pourquoi cette dérogation est accordée.",
        ));
    }
    if let Some(d) = date_fin {
        if d < aujourd_hui {
            return Err(refus(
                "DATE_FIN_PASSEE",
                "Cette dérogation serait déjà terminée le jour où on l'accorde.",
            ));
        }
        if fin_annee.is_some_and(|f| d > f) {
            return Err(refus(
                "DATE_HORS_ANNEE",
                "Une dérogation ne dépasse pas la fin de l'année : la reconduire l'année suivante est une nouvelle décision.",
            ));
        }
    }
    Ok(())
}

/// Ce qu'on dit à la personne devant l'écran : le montant, et qu'une dérogation existe.
pub fn message_de_blocage(consequence: Consequence, montant: i64) -> String {
    match consequence {
        Consequence::BloquerDelivranceBulletin => format!(
            "La remise du bulletin est bloquée : {montant} GNF en retard. Le bulletin reste imprimable pour les archives de l'école, et le directeur peut accorder une dérogation."
        ),
        Consequence::BloquerReinscription => format!(
            "La réinscription est bloquée : {montant} GNF restent dus d'une année précédente. Régler la dette, ou demander une dérogation au directeur."
        ),
        _ => format!("{montant} GNF en retard."),
    }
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

    #[test]
    fn montants_en_lettres() {
        // Valeurs écrites à la main (règles de l'orthographe des nombres).
        for (n, attendu) in [
            (0, "zéro franc guinéen"),
            (1, "un franc guinéen"),
            (21, "vingt et un francs guinéens"),
            (71, "soixante et onze francs guinéens"),
            (80, "quatre-vingts francs guinéens"),
            (91, "quatre-vingt-onze francs guinéens"),
            (200, "deux cents francs guinéens"),
            (230, "deux cent trente francs guinéens"),
            (1_000, "mille francs guinéens"),
            (80_000, "quatre-vingt mille francs guinéens"),
            (500_000, "cinq cent mille francs guinéens"),
            (
                750_250,
                "sept cent cinquante mille deux cent cinquante francs guinéens",
            ),
            (1_000_000, "un million de francs guinéens"),
            (2_500_000, "deux millions cinq cent mille francs guinéens"),
            (3_000_000_000, "trois milliards de francs guinéens"),
        ] {
            assert_eq!(en_lettres(n), attendu, "{n}");
        }
    }

    #[test]
    fn numero_et_code_de_l_ecole() {
        assert_eq!(code_ecole(Some(" gn-123 "), "x"), "GN-123");
        assert_eq!(code_ecole(None, "École Les Étoiles"), "ÉCOLEL");
        assert_eq!(code_ecole(None, "  "), "ECOLE");
        assert_eq!(numero_de_recu("GN1", "SRV", 2026, 7), "GN1-SRV-2026-0007");
        assert_eq!(
            numero_de_recu("GN1", "SRV", 2026, 12_345),
            "GN1-SRV-2026-12345"
        );
    }

    #[test]
    fn on_paie_des_que_l_annee_est_ouverte() {
        let (debut, ouverte) = (date!(2027 - 10 - 01), date!(2027 - 07 - 10));
        let p = |d, auj| premier_jour_de_caisse(debut, ouverte, d, auj);
        let septembre = date!(2027 - 09 - 15);
        assert_eq!(p(septembre, septembre), ouverte);
        assert_eq!(p(date!(2027 - 09 - 16), septembre), debut, "pas demain");
        assert_eq!(p(debut, debut), debut);
        // Ouverte après son début : le début compte toujours.
        let tard = date!(2027 - 11 - 02);
        assert_eq!(premier_jour_de_caisse(debut, tard, septembre, tard), debut);
    }

    #[test]
    fn un_paiement_se_verifie() {
        let (d, f) = (date!(2026 - 10 - 01), date!(2027 - 06 - 30));
        let l = |frais: u8, montant: i64| Ligne { frais, montant };
        let restants = [(1u8, 300), (2, 100)];
        let v = |m: i64, lignes: &[Ligne<u8>]| {
            verifier_paiement(m, "Mariama", date!(2026 - 12 - 01), d, f, lignes, &restants)
                .map_err(|e| e.code)
        };
        assert_eq!(v(400, &[l(1, 300), l(2, 100)]), Ok(()));
        assert_eq!(v(0, &[]), Err("MONTANT_NON_POSITIF"));
        assert_eq!(
            verifier_paiement(1, " ", d, d, f, &[l(1, 1)], &restants).map_err(|e| e.code),
            Err("PAYEUR_OBLIGATOIRE")
        );
        assert_eq!(
            verifier_paiement(1, "x", date!(2027 - 07 - 01), d, f, &[l(1, 1)], &restants)
                .map_err(|e| e.code),
            Err("DATE_HORS_ANNEE")
        );
        assert_eq!(v(1, &[]), Err("LIGNES_OBLIGATOIRES"));
        assert_eq!(v(400, &[l(1, 300)]), Err("PAIEMENT_INCOMPLET"));
        assert_eq!(v(300, &[l(1, 301), l(2, -1)]), Err("TROP_PERCU"));
        assert_eq!(v(300, &[l(1, 200), l(1, 100)]), Err("LIGNE_EN_DOUBLE"));
        assert_eq!(v(1, &[l(3, 1)]), Err("FRAIS_INCONNU"));
        assert_eq!(v(101, &[l(2, 101)]), Err("TROP_PERCU"));
    }

    #[test]
    fn repartition_les_plus_anciennes_d_abord() {
        let dus = [
            (1u8, date!(2027 - 01 - 31), 200),
            (2, date!(2026 - 10 - 31), 150),
            (3, date!(2027 - 06 - 30), 100),
        ];
        let (lignes, reste) = repartir_sur_les_frais(&dus, 300);
        assert_eq!(
            lignes,
            [
                Ligne {
                    frais: 2,
                    montant: 150
                },
                Ligne {
                    frais: 1,
                    montant: 150
                }
            ]
        );
        assert_eq!(reste, 0);
        assert_eq!(repartir_sur_les_frais(&dus, 500).1, 50);
        assert_eq!(
            verifier_arrete(10, 5, " ").expect_err("commentaire").code,
            "COMMENTAIRE_OBLIGATOIRE"
        );
        assert!(verifier_arrete(10, 0, "").is_ok());
        assert_eq!(
            message_d_arrete(-500, 1),
            "Manque de 500 GNF. 1 encaissement(s) d'un jour précédent entrent dans cet arrêté."
        );
    }

    fn ech(d: Date, montant: i64, verse: i64) -> EcheanceRemplie {
        EcheanceRemplie {
            libelle: "x".into(),
            date_limite: d,
            montant,
            verse,
            etat: EtatEcheance::EnRetard,
        }
    }

    #[test]
    fn les_retards_par_type() {
        let a = [
            ech(date!(2026 - 10 - 31), 200, 150),
            ech(date!(2027 - 01 - 31), 200, 0),
        ];
        let b = [ech(date!(2026 - 11 - 30), 30, 0)];
        let c = [ech(date!(2026 - 10 - 31), 10, 10)];
        let r = retards(
            &[(1u8, &a[..]), (2, &b[..]), (1, &c[..])],
            date!(2026 - 12 - 01),
        );
        assert_eq!(
            r,
            [
                Retard {
                    type_frais: 1,
                    montant: 50,
                    plus_ancienne: date!(2026 - 10 - 31)
                },
                Retard {
                    type_frais: 2,
                    montant: 30,
                    plus_ancienne: date!(2026 - 11 - 30)
                },
            ]
        );
        assert!(
            retards(&[(1u8, &a[..])], date!(2026 - 10 - 31)).is_empty(),
            "le jour même : pas encore"
        );
    }

    #[test]
    fn une_politique_se_declenche() {
        let le = date!(2026 - 12 - 01);
        let r = [
            Retard {
                type_frais: 1u8,
                montant: 50_000,
                plus_ancienne: date!(2026 - 10 - 31),
            },
            Retard {
                type_frais: 2,
                montant: 30_000,
                plus_ancienne: date!(2026 - 11 - 30),
            },
        ];
        let p = |t: Option<u8>, jours: i32, min: Option<i64>| Politique {
            consequence: Consequence::BloquerDelivranceBulletin,
            type_frais: t,
            jours_apres_echeance: jours,
            montant_minimum: min,
        };
        assert!(politique_declenchee(&p(None, 0, None), &r, le));
        assert!(
            politique_declenchee(&p(Some(2), 1, None), &r, le),
            "un jour écoulé"
        );
        assert!(
            !politique_declenchee(&p(Some(2), 2, None), &r, le),
            "délai pas écoulé"
        );
        assert!(
            !politique_declenchee(&p(Some(3), 0, None), &r, le),
            "autre type"
        );
        assert!(politique_declenchee(&p(None, 0, Some(80_000)), &r, le));
        assert!(!politique_declenchee(&p(None, 0, Some(80_001)), &r, le));
        // Le minimum se compte sur les retards dont le délai est écoulé.
        assert!(!politique_declenchee(&p(None, 10, Some(60_000)), &r, le));
        assert!(!politique_declenchee(&p(None, 0, None), &[], le));
        let mut alerte = p(None, 0, None);
        alerte.consequence = Consequence::Alerte;
        let toutes = [
            alerte.clone(),
            p(None, 0, None),
            alerte,
            p(Some(3), 0, None),
        ];
        assert_eq!(
            consequences_applicables(&toutes, &r, le, &[]),
            [Consequence::Alerte, Consequence::BloquerDelivranceBulletin]
        );
        assert_eq!(
            consequences_applicables(&toutes, &r, le, &[Consequence::BloquerDelivranceBulletin]),
            [Consequence::Alerte],
            "la dérogation ne retire que sa conséquence"
        );
        assert_eq!(
            verifier_politique(-1, None).map_err(|e| e.code),
            Err("DELAI_NEGATIF")
        );
        assert_eq!(
            verifier_politique(0, Some(0)).map_err(|e| e.code),
            Err("MONTANT_NON_POSITIF")
        );
        assert!(verifier_politique(0, None).is_ok());
    }

    #[test]
    fn une_derogation_se_verifie() {
        let (le, fin) = (date!(2026 - 12 - 01), Some(date!(2027 - 06 - 30)));
        let v = |m: &str, d: Option<Date>, f: Option<Date>| {
            verifier_derogation(m, d, le, f).map_err(|e| e.code)
        };
        assert_eq!(v(" ", None, fin), Err("MOTIF_OBLIGATOIRE"));
        assert_eq!(
            v("Accord", Some(date!(2026 - 11 - 30)), fin),
            Err("DATE_FIN_PASSEE")
        );
        assert_eq!(
            v("Accord", Some(date!(2027 - 07 - 01)), fin),
            Err("DATE_HORS_ANNEE")
        );
        assert_eq!(
            v("Accord", Some(date!(2027 - 07 - 01)), None),
            Ok(()),
            "année finie"
        );
        assert_eq!(v("Accord", Some(le), fin), Ok(()));
        assert!(
            message_de_blocage(Consequence::BloquerReinscription, 150_000)
                .contains("150000 GNF restent dus")
        );
    }
}
