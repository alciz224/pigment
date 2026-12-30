//! « Années scolaires » (B31, D-090) : chaque année de l'école, ce qui reste à faire pour la
//! démarrer ou la clôturer, ses dates et ses règles, et le calendrier de chaque cycle.

use std::collections::BTreeMap;

use domaine::annee::{Centiemes, completer_periodes, partager, premiere_annee_civile};
use domaine::enums::{ModeAppel, StatutAnnee};
use domaine::finances::decaler_d_un_an;
use domaine::id::{AnneeScolaireId, CalendrierId};
use sqlx::{PgConnection, PgPool};
use time::{Date, Month};
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::annee::calendrier::{
    BASE_NOTATION_PAR_DEFAUT, ReglageCalendrier, regler_calendrier, supprimer_calendrier,
};
use crate::annee::{
    DemandeAnnee, ParametresAnnee, annuler_ouverture, cloturer_annee, demarrer_annee, ouvrir_annee,
    parametrer_annee, reste_avant_cloture,
};
use crate::assiduite::{ReglagesAssiduite, date_fr, regler_assiduite};
use crate::contexte::Contexte;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AnneeCarte {
    pub annee: AnneeScolaireId,
    pub libelle: String,
    pub etat: &'static str,
    pub ton: &'static str,
    /// « du 01/10/2026 au 30/06/2027 ».
    pub dates: String,
    pub actif: bool,
}

/// Une année du référentiel que l'école peut ouvrir, avec des dates à corriger.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AnneeAOuvrir {
    pub annee: String,
    pub date_debut: Date,
    pub date_fin: Date,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Ouverture {
    pub bouton: String,
    pub choix: Vec<AnneeAOuvrir>,
    /// Ce qui sera repris de l'année d'avant.
    pub a_savoir: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Obstacle {
    pub phrase: String,
    /// L'écran où le lever.
    pub ecran: &'static str,
    pub bouton: &'static str,
}

/// Démarrer ou clôturer : ce qui l'empêche, sinon ce que cela fait.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Passage {
    /// « demarrer » ou « cloturer ».
    pub action: &'static str,
    pub titre: String,
    pub obstacles: Vec<Obstacle>,
    pub a_savoir: Vec<String>,
    pub bouton: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct JourSemaine {
    pub jour: i16,
    pub libelle: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ModeChoix {
    pub mode: ModeAppel,
    pub libelle: &'static str,
    pub detail: &'static str,
}

/// Les dates et les règles : ce qui se lit, et les valeurs du formulaire.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Regles {
    pub phrases_dates: Vec<String>,
    pub phrases_appel: Vec<String>,
    pub date_debut: Date,
    pub date_fin: Date,
    pub jours_de_repos: Vec<i16>,
    pub delai_abandon_jours: i16,
    pub mode_appel: ModeAppel,
    pub delai_justification_jours: i16,
    pub seuil_alerte_absences: Option<i16>,
    pub afficher_absences_bulletin: bool,
    pub transmettre_absences_transfert: bool,
    /// Des appels sont faits : quand un nouveau mode commencerait.
    pub mode_a_savoir: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PeriodeLue {
    pub libelle: String,
    pub dates: String,
    pub etat: &'static str,
    pub ton: &'static str,
    /// « compte 2 fois » quand toutes ne pèsent pas pareil (D42).
    pub poids: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PeriodeAPoser {
    pub periode: String,
    pub libelle: String,
    pub date_debut: Date,
    pub date_fin: Date,
    pub poids: String,
    /// Clôturée : ses dates ne changent plus.
    pub fixe: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Decoupage {
    pub type_periode: String,
    pub libelle: String,
    pub periodes: Vec<PeriodeAPoser>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TypeAPonderer {
    pub type_evaluation: String,
    pub libelle: String,
    pub poids: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CycleAnnee {
    pub cycle: String,
    pub libelle: String,
    /// Vide : pas encore de calendrier.
    pub calendrier: Option<CalendrierId>,
    pub version: Option<i64>,
    /// « Trimestriel · notes sur 10 · rang imprimé ».
    pub resume: String,
    /// « Interrogation compte 1, Composition compte 2 ».
    pub poids: Option<String>,
    pub alerte: Option<&'static str>,
    pub periodes: Vec<PeriodeLue>,
    /// Le formulaire, prêt ; vide pour qui ne peut que lire.
    pub decoupages: Vec<Decoupage>,
    pub type_periode: String,
    pub base_notation: String,
    pub afficher_rang: bool,
    pub types: Vec<TypeAPonderer>,
    /// Ce qui ne change plus, dit avant d'essayer.
    pub a_savoir: Vec<&'static str>,
    pub decoupage_fixe: bool,
    pub base_fixe: bool,
    pub poids_fixes: bool,
    pub peut_retirer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AnneeDetail {
    pub annee: AnneeScolaireId,
    pub version: i64,
    pub libelle: String,
    pub etat: &'static str,
    pub ton: &'static str,
    pub phrase: String,
    pub passage: Option<Passage>,
    pub regles: Regles,
    pub cycles: Vec<CycleAnnee>,
    pub sans_cycle: Option<&'static str>,
    pub peut_regler: bool,
    pub peut_annuler: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranAnnees {
    pub titre: &'static str,
    pub resume: String,
    pub annees: Vec<AnneeCarte>,
    pub ouvrir: Option<Ouverture>,
    pub choisie: Option<AnneeDetail>,
    pub vide: Option<&'static str>,
    pub jours: Vec<JourSemaine>,
    pub modes: Vec<ModeChoix>,
    pub fait: Option<String>,
}

const JOURS: [&str; 7] = [
    "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
];

fn modes() -> Vec<ModeChoix> {
    [ModeAppel::DemiJournee, ModeAppel::Journee, ModeAppel::Cours]
        .into_iter()
        .map(|mode| {
            let (libelle, detail) = mode_dit(mode);
            ModeChoix {
                mode,
                libelle,
                detail,
            }
        })
        .collect()
}

fn mode_dit(m: ModeAppel) -> (&'static str, &'static str) {
    match m {
        ModeAppel::DemiJournee => (
            "Matin et après-midi",
            "Un appel le matin, un appel l'après-midi.",
        ),
        ModeAppel::Journee => (
            "Début et fin de journée",
            "Un appel en arrivant, un appel avant de partir.",
        ),
        ModeAppel::Cours => (
            "À chaque cours",
            "Chaque enseignant fait l'appel de son cours.",
        ),
    }
}

fn etat(s: StatutAnnee) -> (&'static str, &'static str) {
    match s {
        StatutAnnee::Preparation => ("En préparation", "attention"),
        StatutAnnee::EnCours => ("En cours", "bon"),
        StatutAnnee::Cloturee => ("Clôturée", "neutre"),
    }
}

fn pluriel(n: i64, un: &str, plusieurs: &str) -> String {
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

fn du_au(debut: Date, fin: Date) -> String {
    format!("du {} au {}", date_fr(debut), date_fr(fin))
}

fn enumerer(noms: &[String]) -> String {
    match noms {
        [] => String::new(),
        [un] => un.clone(),
        [debut @ .., dernier] => format!("{} et {dernier}", debut.join(", ")),
    }
}

struct Lue {
    id: Uuid,
    code: String,
    statut: StatutAnnee,
    debut: Date,
    fin: Date,
}

/// Les années de l'école, la plus récente d'abord.
async fn lire_annees(cx: &mut PgConnection, ctx: &Contexte) -> Result<Vec<Lue>, Erreur> {
    sqlx::query!(
        "SELECT s.id, a.code, s.statut, s.date_debut, s.date_fin
           FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
          WHERE s.ecole_id = $1 AND s.deleted_at IS NULL ORDER BY s.date_debut DESC",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        Ok(Lue {
            id: r.id,
            code: r.code,
            statut: r.statut.parse()?,
            debut: r.date_debut,
            fin: r.date_fin,
        })
    })
    .collect()
}

/// L'année à ouvrir ensuite, telle que cet écran la propose : « Préparer l'année » dit la même.
pub(crate) async fn prochaine(
    cx: &mut PgConnection,
    ctx: &Contexte,
    le: Date,
) -> Result<Option<Ouverture>, Erreur> {
    let annees = lire_annees(cx, ctx).await?;
    ouverture(cx, &annees, le).await
}

/// Les années de l'école et, pour celle choisie (sinon l'année de travail), tout le reste.
pub async fn ecran_annees(
    pool: &PgPool,
    ctx: &Contexte,
    choisie: Option<AnneeScolaireId>,
    le: Date,
) -> Result<EcranAnnees, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let peut_annee = d.exiger("annee.gerer").is_ok();
    let peut_calendrier = d.exiger("calendrier.gerer").is_ok();
    if !peut_calendrier {
        d.exiger("annee.gerer")?;
    }
    let annees = lire_annees(&mut cx, ctx).await?;
    let travail = annee_de_travail(&mut cx, ctx.ecole_id)
        .await?
        .map(|a| a.0.0);
    let id = match choisie {
        Some(c) if annees.iter().any(|a| a.id == c.0) => Some(c.0),
        Some(_) => {
            return Err(Erreur::Introuvable {
                entite: "année scolaire",
            });
        }
        None => travail.or(annees.first().map(|a| a.id)),
    };
    let detail = match annees.iter().find(|a| Some(a.id) == id) {
        Some(a) => {
            Some(lire_annee(&mut cx, ctx, a, &annees, peut_annee, peut_calendrier, le).await?)
        }
        None => None,
    };
    let ouvrir = if peut_annee {
        ouverture(&mut cx, &annees, le).await?
    } else {
        None
    };
    Ok(EcranAnnees {
        titre: "Années scolaires",
        resume: match annees.iter().find(|a| Some(a.id) == travail) {
            Some(a) if a.statut == StatutAnnee::EnCours => format!("Année en cours : {}", a.code),
            Some(a) if a.debut <= le => format!("{} reste à démarrer", a.code),
            Some(a) => format!("{} se prépare", a.code),
            None if annees.is_empty() => "Aucune année ouverte".into(),
            None => "Toutes les années sont clôturées : ouvrir la suivante".into(),
        },
        vide: annees.is_empty().then_some(
            "Tout commence par l'année scolaire : les classes, les élèves, les notes et la caisse en dépendent.",
        ),
        annees: annees
            .iter()
            .map(|a| {
                let (etat, ton) = etat(a.statut);
                AnneeCarte {
                    annee: a.id.into(),
                    libelle: a.code.clone(),
                    etat,
                    ton,
                    dates: du_au(a.debut, a.fin),
                    actif: Some(a.id) == id,
                }
            })
            .collect(),
        ouvrir,
        choisie: detail,
        jours: JOURS
            .iter()
            .enumerate()
            .map(|(i, l)| JourSemaine {
                jour: i as i16 + 1,
                libelle: l,
            })
            .collect(),
        modes: modes(),
        fait: None,
    })
}

/// Un découpage : code, libellé, puis ses périodes (code, libellé).
type Decoupe = (String, String, Vec<(String, String)>);

/// L'année à ouvrir : celle qui suit la dernière ; pour une école neuve, le choix part de la
/// rentrée la plus proche. Une seule année se prépare à la fois **[HYPOTHÈSE]** ; une année dont
/// la rentrée est passée ne se prépare plus, même si l'école n'a jamais appuyé sur « démarrer ».
async fn ouverture(
    cx: &mut PgConnection,
    annees: &[Lue],
    le: Date,
) -> Result<Option<Ouverture>, Erreur> {
    if annees
        .iter()
        .any(|a| a.statut == StatutAnnee::Preparation && a.debut > le)
    {
        return Ok(None);
    }
    let mut codes: Vec<(i32, String)> = sqlx::query_scalar!(
        "SELECT code FROM annee WHERE actif AND deleted_at IS NULL ORDER BY code"
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .filter_map(|c| premiere_annee_civile(&c).map(|a| (a, c)))
    .collect();
    let derniere = annees.first();
    let de = match derniere.and_then(|a| premiere_annee_civile(&a.code)) {
        Some(a) => a + 1,
        // Dès juillet, on prépare la rentrée qui vient. **[HYPOTHÈSE]**
        None => le.year() - i32::from(u8::from(le.month()) < 7),
    };
    codes.retain(|(a, _)| *a >= de);
    // Pas de saut d'année : une année non ouverte manquerait aux parcours des élèves. Une école
    // neuve choisit entre l'année qui court et la suivante.
    codes.truncate(if derniere.is_some() { 1 } else { 2 });
    let jour = |a: i32, m: Month, j: u8| Date::from_calendar_date(a, m, j).unwrap_or(le);
    let choix: Vec<AnneeAOuvrir> = codes
        .iter()
        .map(|(a, code)| {
            let (date_debut, date_fin) = match derniere {
                Some(d) => {
                    // Les dates de l'année d'avant, un an plus tard, jamais sur elle.
                    let debut = decaler_d_un_an(d.debut).max(d.fin.next_day().unwrap_or(d.fin));
                    (debut, decaler_d_un_an(d.fin))
                }
                None => (jour(*a, Month::October, 1), jour(a + 1, Month::June, 30)),
            };
            AnneeAOuvrir {
                annee: code.clone(),
                date_debut,
                date_fin,
            }
        })
        .collect();
    if choix.is_empty() {
        return Ok(None);
    }
    let mut a_savoir = Vec::new();
    if let Some(d) = derniere {
        let r = sqlx::query!(
            r#"SELECT
                 (SELECT count(*) FROM programme WHERE annee_scolaire_id = $1 AND deleted_at IS NULL) AS "programme!",
                 (SELECT count(*) FROM tarif t JOIN type_frais f ON f.id = t.type_frais_id
                   WHERE t.annee_scolaire_id = $1 AND t.deleted_at IS NULL AND f.actif
                     AND f.deleted_at IS NULL) AS "tarifs!""#,
            d.id
        )
        .fetch_one(&mut *cx)
        .await?;
        if r.programme > 0 {
            a_savoir.push(format!(
                "Le programme de {} est repris ({}) ; il se corrige ensuite.",
                d.code,
                pluriel(r.programme, "matière", "matières")
            ));
        }
        if r.tarifs > 0 {
            a_savoir.push(format!(
                "Les frais sont repris ({}), avec leurs échéances un an plus tard : à relire avant les premières réinscriptions.",
                pluriel(r.tarifs, "tarif", "tarifs")
            ));
        }
        a_savoir.push(
            "Les règles d'appel et d'absences sont reprises ; les classes sont à créer.".into(),
        );
        if d.statut != StatutAnnee::Cloturee {
            a_savoir.push(format!(
                "{} reste l'année de travail jusqu'à sa clôture : préparer la suivante ne change rien aux notes, à l'appel ni à la caisse.",
                d.code
            ));
        }
    } else {
        a_savoir.push("Les dates se corrigent ensuite, si la rentrée change.".into());
    }
    Ok(Some(Ouverture {
        bouton: match choix.as_slice() {
            [un] => format!("Ouvrir {}", un.annee),
            _ => "Ouvrir une année".into(),
        },
        choix,
        a_savoir,
    }))
}

async fn lire_annee(
    cx: &mut PgConnection,
    ctx: &Contexte,
    a: &Lue,
    annees: &[Lue],
    peut_annee: bool,
    peut_calendrier: bool,
    le: Date,
) -> Result<AnneeDetail, Erreur> {
    let annee = AnneeScolaireId(a.id);
    let ouverte = a.statut != StatutAnnee::Cloturee;
    let r = sqlx::query!(
        r#"SELECT version, jours_de_repos, delai_abandon_jours, mode_appel_du(id, 'infinity') AS "mode!",
                  delai_justification_jours, seuil_alerte_absences, afficher_absences_bulletin,
                  transmettre_absences_transfert,
                  EXISTS (SELECT 1 FROM appel p WHERE p.annee_scolaire_id = s.id AND p.deleted_at IS NULL)
                      AS "appels!",
                  (SELECT count(*) FROM classe c WHERE c.annee_scolaire_id = s.id AND c.deleted_at IS NULL)
                      AS "classes!",
                  (SELECT count(*) FROM inscription i WHERE i.annee_scolaire_id = s.id
                      AND i.statut = 'inscrit' AND i.deleted_at IS NULL) AS "inscrits!",
                  (SELECT count(*) FROM decision_fin_annee f JOIN inscription i ON i.id = f.inscription_id
                    WHERE i.annee_scolaire_id = s.id AND f.decision = 'en_attente_examen'
                      AND f.deleted_at IS NULL) AS "examens!"
             FROM annee_scolaire s WHERE id = $1"#,
        a.id
    )
    .fetch_one(&mut *cx)
    .await?;
    let mode: ModeAppel = r.mode.parse()?;
    let cycles = cycles_de(cx, ctx, a, peut_calendrier && ouverte).await?;
    let repos: Vec<String> = r
        .jours_de_repos
        .iter()
        .filter_map(|j| JOURS.get(*j as usize - 1).map(|j| (*j).to_owned()))
        .collect();
    let regles = Regles {
        phrases_dates: vec![
            format!("{}.", majuscule(&du_au(a.debut, a.fin))),
            match repos.as_slice() {
                [] => "Cours tous les jours de la semaine.".into(),
                [un] => format!("Pas de cours le {un}."),
                _ => format!("Pas de cours les {}.", enumerer(&repos)),
            },
            format!(
                "Parti sans prévenir : la direction décide après {} d'absence.",
                pluriel(i64::from(r.delai_abandon_jours), "jour", "jours")
            ),
        ],
        phrases_appel: vec![
            format!("Appel : {}.", minuscule(mode_dit(mode).0)),
            match r.delai_justification_jours {
                0 => "Une absence se justifie le jour même.".into(),
                n => format!(
                    "Une absence se justifie dans les {}.",
                    pluriel(i64::from(n), "jour", "jours")
                ),
            },
            match r.seuil_alerte_absences {
                None => "Pas d'alerte automatique sur les absences.".into(),
                Some(n) => format!(
                    "Alerte dès {} dans une période.",
                    pluriel(
                        i64::from(n),
                        "demi-journée non justifiée",
                        "demi-journées non justifiées"
                    )
                ),
            },
            format!(
                "Absences {} sur le bulletin, {} dans le dossier de transfert.",
                if r.afficher_absences_bulletin { "écrites" } else { "non écrites" },
                if r.transmettre_absences_transfert { "écrites" } else { "non écrites" }
            ),
        ],
        date_debut: a.debut,
        date_fin: a.fin,
        jours_de_repos: r.jours_de_repos,
        delai_abandon_jours: r.delai_abandon_jours,
        mode_appel: mode,
        delai_justification_jours: r.delai_justification_jours,
        seuil_alerte_absences: r.seuil_alerte_absences,
        afficher_absences_bulletin: r.afficher_absences_bulletin,
        transmettre_absences_transfert: r.transmettre_absences_transfert,
        mode_a_savoir: r.appels.then_some(
            "Des appels sont déjà faits : une autre façon de faire l'appel commencera le lendemain du dernier.",
        ),
    };
    let sans_calendrier: Vec<String> = cycles
        .iter()
        .filter(|c| c.calendrier.is_none())
        .map(|c| c.libelle.clone())
        .collect();
    let passage = match a.statut {
        _ if !peut_annee => None,
        StatutAnnee::Cloturee => None,
        StatutAnnee::Preparation => {
            let mut a_savoir = vec![format!("{} devient l'année en cours de l'école.", a.code)];
            if a.debut > le {
                a_savoir.push(format!("La rentrée est le {}.", date_fr(a.debut)));
            }
            if !sans_calendrier.is_empty() {
                a_savoir.push(format!(
                    "Sans calendrier, donc sans notes possibles : {}.",
                    enumerer(&sans_calendrier)
                ));
            }
            if r.classes == 0 {
                a_savoir.push("Aucune classe n'est encore créée.".into());
            }
            let sans_classe = reste_avant_cloture(cx, annee).await?.sans_classe;
            if sans_classe > 0 {
                a_savoir.push(format!(
                    "{} de classe.",
                    pluriel(
                        sans_classe,
                        "élève n'a pas encore",
                        "élèves n'ont pas encore"
                    )
                ));
            }
            a_savoir.push("Une année démarrée ne revient pas en préparation.".into());
            Some(Passage {
                action: "demarrer",
                titre: format!("Démarrer {}", a.code),
                obstacles: annees
                    .iter()
                    .filter(|x| x.statut != StatutAnnee::Cloturee && x.debut < a.debut)
                    .map(|x| Obstacle {
                        phrase: match x.statut {
                            StatutAnnee::EnCours => {
                                format!("{} est encore en cours : la clôturer d'abord.", x.code)
                            }
                            _ => format!(
                                "{} n'a jamais été démarrée : la démarrer, puis la clôturer d'abord.",
                                x.code
                            ),
                        },
                        ecran: "",
                        bouton: "",
                    })
                    .collect(),
                a_savoir,
                bouton: format!("Démarrer {}", a.code),
            })
        }
        StatutAnnee::EnCours => {
            let reste = reste_avant_cloture(cx, annee).await?;
            let mut obstacles = Vec::new();
            let mut obstacle = |n: i64, un, plusieurs, ecran, bouton| {
                if n > 0 {
                    obstacles.push(Obstacle {
                        phrase: format!("{}.", pluriel(n, un, plusieurs)),
                        ecran,
                        bouton,
                    });
                }
            };
            obstacle(
                reste.periodes,
                "période n'est pas clôturée",
                "périodes ne sont pas clôturées",
                "notes.cloturer",
                "Clôturer une période",
            );
            obstacle(
                reste.reouvertures,
                "classe rouverte n'est pas terminée",
                "classes rouvertes ne sont pas terminées",
                "notes.cloturer",
                "Terminer",
            );
            obstacle(
                reste.sans_classe,
                "élève n'a pas de classe",
                "élèves n'ont pas de classe",
                "eleves.classes",
                "Placer dans une classe",
            );
            obstacle(
                reste.sans_decision,
                "élève n'a pas de décision de fin d'année",
                "élèves n'ont pas de décision de fin d'année",
                "notes.fin_d_annee",
                "Décider",
            );
            let mut a_savoir = Vec::new();
            if a.fin > le {
                a_savoir.push(format!(
                    "L'année finit le {} : la clôturer si les cours sont vraiment terminés.",
                    date_fr(a.fin)
                ));
            }
            a_savoir.push(
                "Les notes, les absences, les classes et les décisions ne changent plus.".into(),
            );
            if r.examens > 0 {
                a_savoir.push(format!(
                    "{} le résultat de l'examen : il s'enregistre aussi après la clôture.",
                    pluriel(r.examens, "élève attend", "élèves attendent")
                ));
            }
            let demandes = sqlx::query_scalar!(
                r#"SELECT count(*) AS "n!" FROM demande_portail d
                    WHERE d.annee_scolaire_id = $1 AND d.deleted_at IS NULL AND d.retiree_le IS NULL
                      AND NOT EXISTS (SELECT 1 FROM reponse_demande r
                                       WHERE r.demande_portail_id = d.id AND r.deleted_at IS NULL
                                         AND r.statut <> 'prise_en_charge')"#,
                annee.0
            )
            .fetch_one(&mut *cx)
            .await?;
            if demandes > 0 {
                a_savoir.push(format!(
                    "{} une réponse : y répondre avant, dans Messages.",
                    pluriel(
                        demandes,
                        "demande de parent attend",
                        "demandes de parents attendent"
                    )
                ));
            }
            a_savoir
                .push("Ce que les familles doivent encore se paie toujours à la caisse.".into());
            a_savoir.push("Une année clôturée ne se rouvre pas.".into());
            Some(Passage {
                action: "cloturer",
                titre: format!("Clôturer {}", a.code),
                obstacles,
                a_savoir,
                bouton: format!("Clôturer {}", a.code),
            })
        }
    };
    let (etat, ton) = etat(a.statut);
    let faits = format!(
        "{}, {}",
        pluriel(r.classes, "classe", "classes"),
        pluriel(r.inscrits, "élève inscrit", "élèves inscrits")
    );
    Ok(AnneeDetail {
        annee,
        version: r.version,
        libelle: a.code.clone(),
        etat,
        ton,
        phrase: match a.statut {
            StatutAnnee::Cloturee => format!("Année clôturée : elle se consulte, elle ne change plus. {faits}."),
            StatutAnnee::EnCours => format!("{faits}."),
            StatutAnnee::Preparation if a.debut > le => format!(
                "Rentrée dans {}. {faits}.",
                pluriel((a.debut - le).whole_days(), "jour", "jours")
            ),
            StatutAnnee::Preparation => format!("La rentrée du {} est passée. {faits}.", date_fr(a.debut)),
        },
        passage,
        regles,
        sans_cycle: cycles.is_empty().then_some(
            "L'école n'a pas encore dit quels cycles elle propose (maternelle, primaire, collège, lycée).",
        ),
        peut_regler: peut_annee && ouverte,
        peut_annuler: peut_annee
            && a.statut == StatutAnnee::Preparation
            && r.classes == 0
            && r.inscrits == 0,
        cycles,
    })
}

fn majuscule(t: &str) -> String {
    let mut c = t.chars();
    c.next()
        .map_or(String::new(), |p| p.to_uppercase().chain(c).collect())
}

fn minuscule(t: &str) -> String {
    let mut c = t.chars();
    c.next()
        .map_or(String::new(), |p| p.to_lowercase().chain(c).collect())
}

/// Un calendrier lu : ses périodes par code, ses poids par type.
struct Calendrier {
    id: Uuid,
    version: i64,
    type_periode: String,
    base: Centiemes,
    rang: bool,
    bulletins: bool,
    contenu: bool,
    conduite: bool,
    decisions: bool,
    classes: bool,
}

struct Pose {
    debut: Date,
    fin: Date,
    poids: Centiemes,
    cloturee: bool,
}

async fn cycles_de(
    cx: &mut PgConnection,
    ctx: &Contexte,
    a: &Lue,
    modifiable: bool,
) -> Result<Vec<CycleAnnee>, Erreur> {
    // Les cycles offerts, et ceux d'une année passée même retirés depuis.
    let cycles = sqlx::query!(
        r#"SELECT c.id, c.code, c.libelle,
                  EXISTS (SELECT 1 FROM ecole_cycle e WHERE e.ecole_id = $1 AND e.cycle_id = c.id
                             AND e.deleted_at IS NULL) AS "offert!"
             FROM cycle c
            WHERE EXISTS (SELECT 1 FROM calendrier k WHERE k.annee_scolaire_id = $2
                             AND k.cycle_id = c.id AND k.deleted_at IS NULL)
               OR ($3 AND EXISTS (SELECT 1 FROM ecole_cycle e WHERE e.ecole_id = $1
                                     AND e.cycle_id = c.id AND e.deleted_at IS NULL))
            ORDER BY c.ordre"#,
        ctx.ecole_id.0,
        a.id,
        a.statut != StatutAnnee::Cloturee
    )
    .fetch_all(&mut *cx)
    .await?;
    let mut decoupages: Vec<Decoupe> = Vec::new();
    for p in sqlx::query!(
        "SELECT t.code AS type_periode, t.libelle AS decoupage, p.code, p.libelle
           FROM type_periode t JOIN periode p ON p.type_periode_id = t.id AND p.actif
                AND p.deleted_at IS NULL
          WHERE t.actif AND t.deleted_at IS NULL
          ORDER BY t.code DESC, p.ordre"
    )
    .fetch_all(&mut *cx)
    .await?
    {
        match decoupages.last_mut() {
            Some(d) if d.0 == p.type_periode => d.2.push((p.code, p.libelle)),
            _ => decoupages.push((p.type_periode, p.decoupage, vec![(p.code, p.libelle)])),
        }
    }
    let types = sqlx::query!(
        "SELECT code, libelle FROM type_evaluation WHERE actif AND deleted_at IS NULL ORDER BY libelle"
    )
    .fetch_all(&mut *cx)
    .await?;

    let mut vues = Vec::new();
    for c in cycles {
        let ici = calendrier_de(cx, ctx, c.id, a, false).await?;
        // Rien encore : celui de la dernière année du cycle se propose, un an plus tard.
        let avant = match (&ici, modifiable) {
            (None, true) => calendrier_de(cx, ctx, c.id, a, true).await?,
            _ => None,
        };
        let modele = ici.as_ref().or(avant.as_ref());
        let decale = ici.is_none();
        let (poses, poids) = match modele {
            Some(k) => contenu_de(cx, k.id).await?,
            None => Default::default(),
        };
        let formulaire: Vec<Decoupage> = decoupages
            .iter()
            .map(|(code, libelle, periodes)| {
                let connues: Vec<Option<(Date, Date)>> = periodes
                    .iter()
                    .map(|(p, _)| {
                        poses.get(p).map(|x| {
                            if decale {
                                (decaler_d_un_an(x.debut), decaler_d_un_an(x.fin))
                            } else {
                                (x.debut, x.fin)
                            }
                        })
                    })
                    .collect();
                // Reprises de l'année d'avant seulement si elles tiennent dans celle-ci.
                let tiennent = connues
                    .iter()
                    .flatten()
                    .all(|(d, f)| *d >= a.debut && *f <= a.fin);
                let dates = if decale && !tiennent {
                    partager(a.debut, a.fin, periodes.len())
                } else {
                    completer_periodes(&connues, a.debut, a.fin)
                };
                Decoupage {
                    type_periode: code.clone(),
                    libelle: libelle.clone(),
                    periodes: periodes
                        .iter()
                        .zip(dates)
                        .map(|((p, l), (d, f))| {
                            let x = poses.get(p);
                            PeriodeAPoser {
                                periode: p.clone(),
                                libelle: l.clone(),
                                date_debut: d,
                                date_fin: f,
                                poids: x.map_or(Centiemes::entier(1), |x| x.poids).to_string(),
                                fixe: !decale && x.is_some_and(|x| x.cloturee),
                            }
                        })
                        .collect(),
                }
            })
            .collect();
        let libelles: BTreeMap<&String, &String> = decoupages
            .iter()
            .flat_map(|d| &d.2)
            .map(|(c, l)| (c, l))
            .collect();
        let inegales = poses.values().any(|p| p.poids != Centiemes::entier(1));
        let mut periodes: Vec<(Date, PeriodeLue)> = if ici.is_some() {
            poses
                .iter()
                .map(|(code, p)| {
                    (
                        p.debut,
                        PeriodeLue {
                            libelle: libelles.get(code).map_or(code.clone(), |l| (*l).clone()),
                            dates: du_au(p.debut, p.fin),
                            etat: if p.cloturee { "Clôturée" } else { "Ouverte" },
                            ton: if p.cloturee { "neutre" } else { "bon" },
                            poids: inegales.then(|| format!("compte {}", p.poids)),
                        },
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        periodes.sort_by_key(|p| p.0);
        let decoupage = modele.map_or_else(
            || decoupages.first().map_or(String::new(), |d| d.0.clone()),
            |k| k.type_periode.clone(),
        );
        let dit: Vec<String> = types
            .iter()
            .filter_map(|t| {
                poids
                    .get(&t.code)
                    .map(|p| format!("{} compte {p}", t.libelle))
            })
            .collect();
        let attendues = decoupages
            .iter()
            .find(|d| d.0 == decoupage)
            .map_or(0, |d| d.2.len());
        let mut a_savoir = Vec::new();
        if let Some(k) = &ici {
            if poses.values().any(|p| p.cloturee) {
                a_savoir.push("Une période clôturée garde ses dates.");
            }
            if k.contenu {
                a_savoir.push(
                    "Le découpage ne change plus : des notes ou des bulletins s'y trouvent déjà.",
                );
            }
            if k.bulletins {
                a_savoir.push("Les bulletins déjà faits gardent leurs moyennes ; un nouveau poids vaut pour les suivants.");
            }
            if k.decisions {
                a_savoir.push("Des décisions de fin d'année sont prises : le poids des périodes ne change plus.");
            }
        } else if avant.is_some() {
            a_savoir.push("Repris de l'année d'avant, un an plus tard : à corriger si besoin.");
        }
        vues.push(CycleAnnee {
            resume: match &ici {
                None => "Pas encore de calendrier.".into(),
                Some(k) => format!(
                    "{} · notes sur {} · rang {}",
                    decoupages
                        .iter()
                        .find(|d| d.0 == k.type_periode)
                        .map_or(k.type_periode.as_str(), |d| d.1.as_str()),
                    k.base,
                    if k.rang { "imprimé" } else { "non imprimé" }
                ),
            },
            poids: (ici.is_some() && !dit.is_empty()).then(|| format!("{}.", enumerer(&dit))),
            alerte: match &ici {
                None => (a.statut != StatutAnnee::Cloturee)
                    .then_some("Sans calendrier, pas de classe, pas de notes, pas de bulletins."),
                Some(_) if periodes.len() < attendues => {
                    Some("Des périodes manquent : la moyenne de l'année serait incomplète.")
                }
                Some(_) if dit.is_empty() => {
                    Some("Aucun type d'évaluation ne compte encore dans les moyennes.")
                }
                Some(_) => None,
            },
            periodes: periodes.into_iter().map(|p| p.1).collect(),
            decoupages: if modifiable && c.offert {
                formulaire
            } else {
                Vec::new()
            },
            type_periode: decoupage,
            base_notation: modele
                .map_or(BASE_NOTATION_PAR_DEFAUT, |k| k.base)
                .to_string(),
            afficher_rang: modele.is_none_or(|k| k.rang),
            types: types
                .iter()
                .map(|t| TypeAPonderer {
                    type_evaluation: t.code.clone(),
                    libelle: t.libelle.clone(),
                    // Une école neuve : chaque type compte pareil. **[HYPOTHÈSE]**
                    poids: match (poids.get(&t.code), modele.is_none()) {
                        (Some(p), _) => p.to_string(),
                        (None, true) => "1".into(),
                        (None, false) => String::new(),
                    },
                })
                .collect(),
            a_savoir,
            decoupage_fixe: ici.as_ref().is_some_and(|k| k.contenu),
            base_fixe: ici.as_ref().is_some_and(|k| k.bulletins || k.conduite),
            poids_fixes: ici.as_ref().is_some_and(|k| k.decisions),
            peut_retirer: modifiable && ici.as_ref().is_some_and(|k| !k.classes && !k.contenu),
            calendrier: ici.as_ref().map(|k| k.id.into()),
            version: ici.as_ref().map(|k| k.version),
            cycle: c.code,
            libelle: c.libelle,
        });
    }
    Ok(vues)
}

/// Le calendrier du cycle dans l'année, ou celui de la dernière année d'avant (`avant`).
async fn calendrier_de(
    cx: &mut PgConnection,
    ctx: &Contexte,
    cycle: Uuid,
    a: &Lue,
    avant: bool,
) -> Result<Option<Calendrier>, Erreur> {
    let r = sqlx::query!(
        r#"SELECT k.id, k.version, t.code AS type_periode, (k.base_notation * 100)::int8 AS "base!",
                  k.afficher_rang,
                  EXISTS (SELECT 1 FROM bulletin b WHERE b.calendrier_id = k.id AND b.deleted_at IS NULL)
                      AS "bulletins!",
                  EXISTS (SELECT 1 FROM evaluation e WHERE e.calendrier_id = k.id AND e.deleted_at IS NULL)
                      OR EXISTS (SELECT 1 FROM session_examen_blanc s
                                   JOIN calendrier_periode p ON p.id = s.calendrier_periode_id
                                  WHERE p.calendrier_id = k.id AND s.deleted_at IS NULL) AS "evaluations!",
                  EXISTS (SELECT 1 FROM note_conduite n
                            JOIN calendrier_periode p ON p.id = n.calendrier_periode_id
                           WHERE p.calendrier_id = k.id AND n.deleted_at IS NULL) AS "conduite!",
                  EXISTS (SELECT 1 FROM decision_fin_annee d JOIN inscription i ON i.id = d.inscription_id
                            JOIN niveau v ON v.id = i.niveau_id
                           WHERE i.annee_scolaire_id = k.annee_scolaire_id AND v.cycle_id = k.cycle_id
                             AND d.deleted_at IS NULL AND i.deleted_at IS NULL) AS "decisions!",
                  EXISTS (SELECT 1 FROM classe c WHERE c.annee_scolaire_id = k.annee_scolaire_id
                             AND c.cycle_id = k.cycle_id AND c.deleted_at IS NULL) AS "classes!"
             FROM calendrier k JOIN type_periode t ON t.id = k.type_periode_id
             JOIN annee_scolaire s ON s.id = k.annee_scolaire_id
            WHERE k.ecole_id = $1 AND k.cycle_id = $2 AND k.deleted_at IS NULL
              AND s.deleted_at IS NULL
              AND CASE WHEN $4 THEN s.date_debut < $5 ELSE s.id = $3 END
            ORDER BY s.date_debut DESC LIMIT 1"#,
        ctx.ecole_id.0,
        cycle,
        a.id,
        avant,
        a.debut
    )
    .fetch_optional(&mut *cx)
    .await?;
    Ok(r.map(|r| Calendrier {
        id: r.id,
        version: r.version,
        type_periode: r.type_periode,
        base: Centiemes::depuis_centiemes(r.base),
        rang: r.afficher_rang,
        bulletins: r.bulletins,
        contenu: r.bulletins || r.evaluations || r.conduite,
        conduite: r.conduite,
        decisions: r.decisions,
        classes: r.classes,
    }))
}

type Contenu = (BTreeMap<String, Pose>, BTreeMap<String, Centiemes>);

async fn contenu_de(cx: &mut PgConnection, calendrier: Uuid) -> Result<Contenu, Erreur> {
    let poses = sqlx::query!(
        r#"SELECT p.code, cp.date_debut, cp.date_fin, cp.cloturee,
                  (cp.poids_moyenne_annuelle * 100)::int8 AS "poids!"
             FROM calendrier_periode cp JOIN periode p ON p.id = cp.periode_id
            WHERE cp.calendrier_id = $1 AND cp.deleted_at IS NULL"#,
        calendrier
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        (
            r.code,
            Pose {
                debut: r.date_debut,
                fin: r.date_fin,
                poids: Centiemes::depuis_centiemes(r.poids),
                cloturee: r.cloturee,
            },
        )
    })
    .collect();
    let poids = sqlx::query!(
        r#"SELECT t.code, (p.poids * 100)::int8 AS "poids!"
             FROM ponderation p JOIN type_evaluation t ON t.id = p.type_evaluation_id
            WHERE p.calendrier_id = $1 AND p.deleted_at IS NULL"#,
        calendrier
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| (r.code, Centiemes::depuis_centiemes(r.poids)))
    .collect();
    Ok((poses, poids))
}

// --- Les gestes : le service, puis l'écran à jour -------------------------------------------

async fn relu(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    le: Date,
    fait: String,
) -> Result<EcranAnnees, Erreur> {
    let mut e = ecran_annees(pool, ctx, annee, le).await?;
    e.fait = Some(fait);
    Ok(e)
}

async fn nom(pool: &PgPool, ctx: &Contexte, annee: AnneeScolaireId) -> Result<String, Erreur> {
    sqlx::query_scalar!(
        "SELECT a.code FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
          WHERE s.id = $1 AND s.ecole_id = $2",
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_optional(pool)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "année scolaire",
    })
}

pub async fn ouvrir(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeAnnee,
    le: Date,
) -> Result<EcranAnnees, Erreur> {
    let o = ouvrir_annee(pool, ctx, d).await?;
    let mut repris = Vec::new();
    if o.programme_reconduit > 0 {
        repris.push(pluriel(
            o.programme_reconduit as i64,
            "matière au programme",
            "matières au programme",
        ));
    }
    if o.tarifs_reconduits > 0 {
        repris.push(pluriel(o.tarifs_reconduits as i64, "tarif", "tarifs"));
    }
    if o.politiques_reconduites > 0 {
        repris.push(pluriel(
            o.politiques_reconduites as i64,
            "règle d'impayé",
            "règles d'impayé",
        ));
    }
    if o.alertes_reconduites > 0 {
        repris.push(pluriel(
            o.alertes_reconduites as i64,
            "alerte de conduite",
            "alertes de conduite",
        ));
    }
    if o.messages_reconduits > 0 {
        repris.push(pluriel(
            o.messages_reconduits as i64,
            "message automatique",
            "messages automatiques",
        ));
    }
    let suite = if repris.is_empty() {
        String::new()
    } else {
        format!(" Repris : {}.", enumerer(&repris))
    };
    relu(
        pool,
        ctx,
        Some(o.id),
        le,
        format!(
            "{} est ouverte.{suite} Poser maintenant le calendrier de chaque cycle.",
            d.annee
        ),
    )
    .await
}

pub async fn annuler(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    version: i64,
    le: Date,
) -> Result<EcranAnnees, Erreur> {
    let n = nom(pool, ctx, annee).await?;
    annuler_ouverture(pool, ctx, annee, version).await?;
    relu(
        pool,
        ctx,
        None,
        le,
        format!("L'ouverture de {n} est annulée."),
    )
    .await
}

pub async fn regler_dates(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    version: i64,
    p: &ParametresAnnee,
    le: Date,
) -> Result<EcranAnnees, Erreur> {
    parametrer_annee(pool, ctx, annee, version, p).await?;
    relu(
        pool,
        ctx,
        Some(annee),
        le,
        "Dates et jours enregistrés.".into(),
    )
    .await
}

pub async fn regler_appel(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    version: i64,
    r: &ReglagesAssiduite,
    le: Date,
) -> Result<EcranAnnees, Erreur> {
    let e = regler_assiduite(pool, ctx, annee, version, r).await?;
    let suite = e.mode_appel_depuis.map_or(String::new(), |d| {
        format!(" L'appel change à partir du {}.", date_fr(d))
    });
    relu(
        pool,
        ctx,
        Some(annee),
        le,
        format!("Appel et absences enregistrés.{suite}"),
    )
    .await
}

pub async fn demarrer(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    version: i64,
    le: Date,
) -> Result<EcranAnnees, Erreur> {
    demarrer_annee(pool, ctx, annee, version).await?;
    let n = nom(pool, ctx, annee).await?;
    relu(
        pool,
        ctx,
        Some(annee),
        le,
        format!("{n} est l'année en cours."),
    )
    .await
}

pub async fn cloturer(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    version: i64,
    le: Date,
) -> Result<EcranAnnees, Erreur> {
    cloturer_annee(pool, ctx, annee, version).await?;
    let n = nom(pool, ctx, annee).await?;
    // La suite naturelle : l'année qui se prépare, sinon l'année clôturée reste montrée.
    let mut e = relu(pool, ctx, None, le, String::new()).await?;
    e.fait = Some(match &e.choisie {
        Some(s) if s.annee != annee => {
            format!("{n} est clôturée. {} peut maintenant démarrer.", s.libelle)
        }
        _ => format!("{n} est clôturée. Il reste à ouvrir l'année suivante."),
    });
    Ok(e)
}

pub async fn regler_cycle(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    d: &ReglageCalendrier,
    le: Date,
) -> Result<EcranAnnees, Erreur> {
    regler_calendrier(pool, ctx, annee, d).await?;
    let mut e = relu(pool, ctx, Some(annee), le, String::new()).await?;
    let nom = e
        .choisie
        .iter()
        .flat_map(|a| &a.cycles)
        .find(|c| c.cycle == d.cycle)
        .map_or(String::new(), |c| c.libelle.clone());
    e.fait = Some(format!("{nom} : calendrier enregistré."));
    Ok(e)
}

pub async fn retirer_cycle(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    calendrier: CalendrierId,
    version: i64,
    le: Date,
) -> Result<EcranAnnees, Erreur> {
    supprimer_calendrier(pool, ctx, calendrier, version).await?;
    relu(pool, ctx, Some(annee), le, "Calendrier retiré.".into()).await
}
