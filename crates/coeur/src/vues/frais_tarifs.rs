//! « Frais et tarifs » (B39, D-098) : ce que l'école fait payer et combien, les réductions, les
//! modes de paiement, ce qui arrive en cas d'impayé. Rien n'est imposé (D-032, point 1).

use std::collections::{BTreeMap, HashMap};

use domaine::enums::{CategorieFrais, Consequence, ModeReduction, StatutAnnee};
use domaine::finances::{Echeance, Modele};
use domaine::id::{AnneeScolaireId, PolitiqueId, TarifId, TypeFraisId, TypeReductionId};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::classes::{AnneeChoix, Renvoi, enumerer, pluriel};
use super::frais_eleve::categorie;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, gnf};
use crate::assiduite::date_fr;
use crate::contexte::Contexte;
use crate::finances::compte::frais_manquants;
use crate::finances::eleves::rattraper_frais;
use crate::finances::impayes::retirer_politique;
use crate::finances::reglages::{self, FicheFrais, FicheReduction, FicheRegle, Montant, Pour};
use crate::finances::{accepter_modes, retirer_tarif};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Onglet {
    #[default]
    Frais,
    Reductions,
    Modes,
    Impayes,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VueFrais {
    /// Vide : l'année de travail.
    pub annee: Option<AnneeScolaireId>,
    pub onglet: Option<Onglet>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct OngletVu {
    pub onglet: Onglet,
    pub libelle: &'static str,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TarifLigne {
    pub tarif: TarifId,
    pub version: i64,
    /// « Toute l'école », « Primaire », « 10e année ».
    pub pour: String,
    pub cycle: Option<String>,
    pub niveau: Option<String>,
    pub montant: String,
    pub valeur: i64,
    /// « En 3 fois : 31/10/2026, 31/01/2027 et 30/04/2027 ».
    pub dates: String,
    pub sans_date: bool,
    pub echeances: Vec<Echeance>,
    /// « 32 élèves l'ont déjà : ils gardent leur montant et leurs dates. »
    pub deja: Option<String>,
    pub peut_retirer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PourChoix {
    pub libelle: String,
    pub cycle: Option<String>,
    pub niveau: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FraisVu {
    pub frais: TypeFraisId,
    pub version: i64,
    pub libelle: String,
    pub categorie: CategorieFrais,
    pub obligatoire: bool,
    /// « Pour tous les élèves », « Pour les nouveaux élèves », « Sur demande ».
    pub qui: String,
    pub tarifs: Vec<TarifLigne>,
    /// « Aucun montant : personne ne le doit encore. »
    pub alerte: Option<String>,
    /// « Rien n'est demandé en Maternelle. »
    pub a_savoir: Option<String>,
    /// Ce qui n'a pas encore son montant.
    pub libres: Vec<PourChoix>,
    pub retirer: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Retire {
    pub frais: TypeFraisId,
    pub version: i64,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Genre {
    pub categorie: CategorieFrais,
    pub libelle: &'static str,
    /// Le nom proposé ; vide pour « Autre ».
    pub nom: &'static str,
    pub obligatoire: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ModeleDates {
    pub libelle: &'static str,
    /// Renvoyé tel quel pour la proposition ; vide : aucune date.
    pub modele: Option<Modele>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Geste {
    pub phrase: String,
    pub bouton: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ReductionVue {
    pub reduction: TypeReductionId,
    pub version: i64,
    pub libelle: String,
    pub detail: String,
    pub mode: ModeReduction,
    pub valeur: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ModeVu {
    pub code: String,
    pub libelle: String,
    pub detail: &'static str,
    pub accepte: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RegleVue {
    pub regle: PolitiqueId,
    pub version: i64,
    pub titre: &'static str,
    pub detail: String,
    pub consequence: Consequence,
    pub jours: i32,
    pub minimum: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ConsequenceChoix {
    pub consequence: Consequence,
    pub titre: &'static str,
    pub aide: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranFrais {
    pub titre: &'static str,
    pub resume: String,
    pub annee: Option<AnneeScolaireId>,
    /// Seulement s'il y en a plusieurs.
    pub annees: Vec<AnneeChoix>,
    /// Sans année, on déclare ses frais mais on ne les chiffre pas.
    pub sans_annee: Option<Renvoi>,
    pub ferme: Option<&'static str>,
    pub onglets: Vec<OngletVu>,
    pub onglet: Onglet,
    /// Montants et règles d'impayé : une année ouverte.
    pub peut_chiffrer: bool,
    pub frais: Vec<FraisVu>,
    pub retires: Vec<Retire>,
    pub genres: Vec<Genre>,
    pub modeles: Vec<ModeleDates>,
    pub manquants: Option<Geste>,
    pub reductions: Vec<ReductionVue>,
    pub modes: Vec<ModeVu>,
    pub sans_regle: Option<&'static str>,
    pub regles: Vec<RegleVue>,
    pub consequences: Vec<ConsequenceChoix>,
    pub fait: Option<String>,
}

const GENRES: [CategorieFrais; 10] = [
    CategorieFrais::Scolarite,
    CategorieFrais::Inscription,
    CategorieFrais::Reinscription,
    CategorieFrais::Tenue,
    CategorieFrais::Cantine,
    CategorieFrais::Transport,
    CategorieFrais::Fournitures,
    CategorieFrais::Examen,
    CategorieFrais::Activite,
    CategorieFrais::Autre,
];

fn genres() -> Vec<Genre> {
    GENRES
        .into_iter()
        .map(|c| Genre {
            categorie: c,
            libelle: categorie(c),
            nom: if c == CategorieFrais::Autre {
                ""
            } else {
                categorie(c)
            },
            // La cantine, le transport et les activités se prennent si on veut (D60).
            obligatoire: !matches!(
                c,
                CategorieFrais::Cantine | CategorieFrais::Transport | CategorieFrais::Activite
            ),
        })
        .collect()
}

fn consequence_fr(c: Consequence) -> (&'static str, &'static str) {
    match c {
        Consequence::Alerte => (
            "Signaler l'élève",
            "Il apparaît dans la liste des impayés. Rien n'est bloqué.",
        ),
        Consequence::BloquerDelivranceBulletin => (
            "Retenir le bulletin",
            "Le bulletin est fait, mais ne se remet pas à la famille.",
        ),
        Consequence::BloquerReinscription => (
            "Bloquer la réinscription",
            "L'élève ne se réinscrit pas l'année suivante tant qu'il doit.",
        ),
        Consequence::SignalerExclusion => (
            "Demander à la direction de décider",
            "L'élève est signalé pour une exclusion. L'application n'exclut jamais d'elle-même.",
        ),
    }
}

fn dates_fr(e: &[Echeance]) -> String {
    match e {
        [] => "Aucune date : à payer avant la fin de l'année".into(),
        [un] => format!("En une fois, avant le {}", date_fr(un.date_limite)),
        [premiere, .., derniere] if e.len() > 4 => format!(
            "En {} fois, du {} au {}",
            e.len(),
            date_fr(premiere.date_limite),
            date_fr(derniere.date_limite)
        ),
        _ => format!(
            "En {} fois : {}",
            e.len(),
            enumerer(&e.iter().map(|x| date_fr(x.date_limite)).collect::<Vec<_>>())
        ),
    }
}

/// Un niveau que l'école propose, et son cycle.
struct Niveau {
    code: String,
    libelle: String,
    cycle: String,
    cycle_libelle: String,
}

async fn lire_niveaux(cx: &mut PgConnection, ctx: &Contexte) -> Result<Vec<Niveau>, Erreur> {
    Ok(sqlx::query_as!(
        Niveau,
        "SELECT n.code, n.libelle, y.code AS cycle, y.libelle AS cycle_libelle
           FROM ecole_cycle ec
           JOIN cycle y ON y.id = ec.cycle_id
           JOIN niveau n ON n.cycle_id = y.id AND n.actif AND n.deleted_at IS NULL
          WHERE ec.ecole_id = $1 AND ec.deleted_at IS NULL
          ORDER BY y.ordre, n.ordre",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?)
}

/// Les cycles, dans l'ordre : code et libellé.
fn cycles(niveaux: &[Niveau]) -> Vec<(&str, &str)> {
    let mut v: Vec<(&str, &str)> = Vec::new();
    for n in niveaux {
        if v.last().is_none_or(|c| c.0 != n.cycle) {
            v.push((&n.cycle, &n.cycle_libelle));
        }
    }
    v
}

/// Ce qui peut encore recevoir un montant : l'école, ses cycles, ses niveaux.
fn libres(niveaux: &[Niveau], tarifs: &[TarifLigne]) -> Vec<PourChoix> {
    let mut v = Vec::new();
    let mut proposer = |libelle: &str, cycle: Option<&str>, niveau: Option<&str>| {
        if !tarifs
            .iter()
            .any(|t| t.cycle.as_deref() == cycle && t.niveau.as_deref() == niveau)
        {
            v.push(PourChoix {
                libelle: libelle.to_owned(),
                cycle: cycle.map(Into::into),
                niveau: niveau.map(Into::into),
            });
        }
    };
    proposer("Toute l'école", None, None);
    for (code, libelle) in cycles(niveaux) {
        proposer(libelle, Some(code), None);
    }
    for n in niveaux {
        proposer(&n.libelle, None, Some(&n.code));
    }
    v
}

/// Les niveaux qu'aucun montant ne couvre, par cycle entier quand on peut.
fn non_couverts(niveaux: &[Niveau], tarifs: &[TarifLigne]) -> Vec<String> {
    let couvert = |n: &Niveau| {
        tarifs.iter().any(|t| match (&t.cycle, &t.niveau) {
            (None, None) => true,
            (Some(c), _) => *c == n.cycle,
            (_, Some(x)) => *x == n.code,
        })
    };
    let mut v = Vec::new();
    for (code, libelle) in cycles(niveaux) {
        let du_cycle: Vec<&Niveau> = niveaux.iter().filter(|n| n.cycle == code).collect();
        let sans: Vec<&&Niveau> = du_cycle.iter().filter(|n| !couvert(n)).collect();
        if sans.len() == du_cycle.len() {
            v.push(libelle.to_owned());
        } else {
            v.extend(sans.iter().map(|n| n.libelle.clone()));
        }
    }
    v
}

/// Les tarifs de l'année, par type de frais, de l'école au niveau.
async fn lire_tarifs(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
) -> Result<HashMap<Uuid, Vec<TarifLigne>>, Erreur> {
    let mut dates: HashMap<Uuid, Vec<Echeance>> = HashMap::new();
    for e in sqlx::query!(
        "SELECT tarif_id, libelle, date_limite, montant FROM echeance_tarif
          WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND deleted_at IS NULL
          ORDER BY date_limite",
        ctx.ecole_id.0,
        annee
    )
    .fetch_all(&mut *cx)
    .await?
    {
        dates.entry(e.tarif_id).or_default().push(Echeance {
            libelle: e.libelle,
            date_limite: e.date_limite,
            montant: e.montant,
        });
    }
    let mut v: HashMap<Uuid, Vec<TarifLigne>> = HashMap::new();
    for t in sqlx::query!(
        r#"SELECT t.id, t.version, t.type_frais_id, t.montant, c.code AS "cycle?",
                  n.code AS "niveau?", coalesce(n.libelle, c.libelle) AS pour,
                  coalesce(d.eleves, 0) AS "eleves!"
             FROM tarif t
             LEFT JOIN cycle c ON c.id = t.cycle_id
             LEFT JOIN niveau n ON n.id = t.niveau_id
             LEFT JOIN cycle nc ON nc.id = n.cycle_id
             LEFT JOIN (SELECT tarif_id, count(*) AS eleves FROM frais_du
                         WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND statut = 'actif'
                           AND deleted_at IS NULL GROUP BY tarif_id) d ON d.tarif_id = t.id
            WHERE t.ecole_id = $1 AND t.annee_scolaire_id = $2 AND t.deleted_at IS NULL
            ORDER BY (t.niveau_id IS NOT NULL), (t.cycle_id IS NOT NULL),
                     coalesce(c.ordre, nc.ordre), n.ordre, t.id"#,
        ctx.ecole_id.0,
        annee
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let echeances = dates.remove(&t.id).unwrap_or_default();
        v.entry(t.type_frais_id).or_default().push(TarifLigne {
            tarif: TarifId(t.id),
            version: t.version,
            pour: t.pour.unwrap_or_else(|| "Toute l'école".into()),
            cycle: t.cycle,
            niveau: t.niveau,
            montant: gnf(t.montant),
            valeur: t.montant,
            dates: dates_fr(&echeances),
            sans_date: echeances.is_empty(),
            echeances,
            deja: (t.eleves > 0).then(|| {
                if t.eleves == 1 {
                    "1 élève l'a déjà : il garde son montant et ses dates.".into()
                } else {
                    format!(
                        "{} l'ont déjà : ils gardent leur montant et leurs dates.",
                        pluriel(t.eleves, "élève", "élèves")
                    )
                }
            }),
            peut_retirer: t.eleves == 0,
        });
    }
    Ok(v)
}

async fn lire_frais(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Option<Uuid>,
    e: &mut EcranFrais,
) -> Result<(), Erreur> {
    let niveaux = lire_niveaux(cx, ctx).await?;
    let mut tarifs = match annee {
        Some(a) => lire_tarifs(cx, ctx, a).await?,
        None => HashMap::new(),
    };
    let doivent: HashMap<Uuid, i64> = sqlx::query!(
        r#"SELECT type_frais_id, count(*) AS "n!" FROM frais_du
            WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND statut = 'actif'
              AND deleted_at IS NULL GROUP BY type_frais_id"#,
        ctx.ecole_id.0,
        annee
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| (r.type_frais_id, r.n))
    .collect();
    // La réinscription, une fois chiffrée, sépare les nouveaux des anciens (D-098).
    let types = sqlx::query!(
        "SELECT id, version, libelle, categorie, obligatoire, actif FROM type_frais
          WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY libelle, id",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let reinscription = types.iter().any(|t| {
        t.actif
            && t.obligatoire
            && t.categorie == CategorieFrais::Reinscription.as_str()
            && tarifs.contains_key(&t.id)
    });
    let avant = match annee {
        Some(a) => sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM inscription i
                               JOIN annee_scolaire s ON s.id = i.annee_scolaire_id
                              WHERE i.ecole_id = $1 AND i.deleted_at IS NULL AND s.date_debut
                                  < (SELECT date_debut FROM annee_scolaire WHERE id = $2)) AS "x!""#,
            ctx.ecole_id.0,
            a
        )
        .fetch_one(&mut *cx)
        .await?,
        None => true,
    };
    for t in types {
        if !t.actif {
            e.retires.push(Retire {
                frais: TypeFraisId(t.id),
                version: t.version,
                libelle: t.libelle,
            });
            continue;
        }
        let genre: CategorieFrais = t.categorie.parse()?;
        let lignes = tarifs.remove(&t.id).unwrap_or_default();
        let sans = non_couverts(&niveaux, &lignes);
        let qui = match (t.obligatoire, genre) {
            (false, _) => "Sur demande : on l'ajoute à l'élève qui le prend",
            (true, CategorieFrais::Reinscription) => {
                "Pour les élèves déjà inscrits ici une année passée"
            }
            (true, CategorieFrais::Inscription) if reinscription => "Pour les nouveaux élèves",
            _ => "Pour tous les élèves",
        };
        let n = doivent.get(&t.id).copied().unwrap_or(0);
        e.frais.push(FraisVu {
            frais: TypeFraisId(t.id),
            version: t.version,
            categorie: genre,
            obligatoire: t.obligatoire,
            qui: qui.into(),
            alerte: (annee.is_some() && lignes.is_empty())
                .then(|| "Aucun montant : personne ne le doit encore.".into()),
            a_savoir: if t.obligatoire && genre == CategorieFrais::Reinscription && !avant {
                Some(
                    "Première année dans l'application : elle ne connaît pas encore les anciens élèves. \
                     Ajouter ce frais à chacun dans « Frais d'un élève »."
                        .into(),
                )
            } else if !lignes.is_empty() && !sans.is_empty() {
                Some(format!("Pas demandé ici : {}.", enumerer(&sans)))
            } else {
                None
            },
            libres: libres(&niveaux, &lignes),
            tarifs: lignes,
            retirer: match n {
                0 => format!("Retirer « {} » ? On pourra le remettre.", t.libelle),
                n => format!(
                    "Retirer « {} » ? Il ne sera plus demandé à personne de nouveau. {} cette année : \
                     cela ne change pas, et reste à payer.",
                    t.libelle,
                    if n == 1 {
                        "1 élève le doit".to_owned()
                    } else {
                        format!("{} le doivent", pluriel(n, "élève", "élèves"))
                    }
                ),
            },
            libelle: t.libelle,
        });
    }
    e.frais
        .sort_by_key(|f| GENRES.iter().position(|g| *g == f.categorie));
    e.genres = genres();
    let periodes = match annee {
        Some(a) => sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM calendrier_periode cp
                                JOIN calendrier k ON k.id = cp.calendrier_id AND k.deleted_at IS NULL
                               WHERE k.annee_scolaire_id = $1 AND cp.deleted_at IS NULL) AS "x!""#,
            a
        )
        .fetch_one(&mut *cx)
        .await?,
        None => false,
    };
    e.modeles = modeles(periodes);
    Ok(())
}

/// De quoi partir (D62) ; toutes les dates se changent ensuite.
fn modeles(periodes: bool) -> Vec<ModeleDates> {
    let m = |libelle, modele| ModeleDates { libelle, modele };
    let mut v = vec![
        m("En une fois", Some(Modele::Unique { date: None })),
        m("En 2 fois", Some(Modele::Tranches { nombre: 2 })),
        m("En 3 fois", Some(Modele::Tranches { nombre: 3 })),
    ];
    if periodes {
        // 15 jours après le début de la période, l'exemple de la référence (D62).
        v.push(m(
            "À chaque période",
            Some(Modele::ParPeriode {
                jours_apres_debut: 15,
            }),
        ));
    }
    v.push(m("Chaque mois", Some(Modele::Mensuel { jour: 5 })));
    v.push(m("Sans date", None));
    v
}

async fn lire_regles(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
) -> Result<Vec<RegleVue>, Erreur> {
    let mut v = Vec::new();
    for r in sqlx::query!(
        r#"SELECT p.id, p.version, p.consequence, t.libelle AS "frais?", t.actif AS "frais_actif?",
                  p.jours_apres_echeance, p.montant_minimum
             FROM politique_impaye p LEFT JOIN type_frais t ON t.id = p.type_frais_id
            WHERE p.ecole_id = $1 AND p.annee_scolaire_id = $2 AND p.actif AND p.deleted_at IS NULL
            ORDER BY p.consequence, t.libelle NULLS FIRST, p.id"#,
        ctx.ecole_id.0,
        annee
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let consequence: Consequence = r.consequence.parse()?;
        let mut detail = vec![match r.jours_apres_echeance {
            0 => "Dès le premier jour de retard".to_owned(),
            n => format!("Après {} de retard", pluriel(n.into(), "jour", "jours")),
        }];
        detail.push(match (&r.frais, r.frais_actif) {
            (None, _) => "tous les frais".into(),
            (Some(f), Some(false)) => format!("{f} (retiré)"),
            (Some(f), _) => f.clone(),
        });
        if let Some(m) = r.montant_minimum {
            detail.push(format!("à partir de {}", gnf(m)));
        }
        v.push(RegleVue {
            regle: PolitiqueId(r.id),
            version: r.version,
            titre: consequence_fr(consequence).0,
            detail: detail.join(" · "),
            consequence,
            jours: r.jours_apres_echeance,
            minimum: r.montant_minimum,
        });
    }
    Ok(v)
}

async fn lire_reductions(
    cx: &mut PgConnection,
    ctx: &Contexte,
) -> Result<Vec<ReductionVue>, Erreur> {
    let mut v = Vec::new();
    for r in sqlx::query!(
        "SELECT id, version, libelle, mode, valeur_defaut FROM type_reduction
          WHERE ecole_id = $1 AND actif AND deleted_at IS NULL ORDER BY libelle, id",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        let mode: ModeReduction = r.mode.parse()?;
        v.push(ReductionVue {
            reduction: TypeReductionId(r.id),
            version: r.version,
            libelle: r.libelle,
            detail: match (mode, r.valeur_defaut) {
                (ModeReduction::Pourcentage, Some(x)) => format!("{x} % du frais"),
                (ModeReduction::Montant, Some(x)) => format!("{} en moins", gnf(x)),
                (ModeReduction::Pourcentage, None) => {
                    "Le pourcentage se décide pour chaque élève".into()
                }
                (ModeReduction::Montant, None) => "Le montant se décide pour chaque élève".into(),
            },
            mode,
            valeur: r.valeur_defaut,
        });
    }
    Ok(v)
}

pub async fn ecran_frais(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueFrais,
) -> Result<EcranFrais, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    d.exiger(reglages::PARAMETRER)?;
    let annees = sqlx::query!(
        "SELECT s.id, a.code, s.statut FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
          WHERE s.ecole_id = $1 AND s.deleted_at IS NULL ORDER BY s.date_debut DESC",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let id = match vue.annee {
        Some(a) => Some(a.0),
        None => annee_de_travail(&mut cx, ctx.ecole_id)
            .await?
            .map(|a| a.0.0)
            .or(annees.first().map(|a| a.id)),
    };
    let annee = annees.iter().find(|a| Some(a.id) == id);
    if annee.is_none() && vue.annee.is_some() {
        return Err(Erreur::Introuvable {
            entite: "année scolaire",
        });
    }
    let onglet = vue.onglet.unwrap_or_default();
    let ouverte = annee.is_some_and(|a| a.statut != StatutAnnee::Cloturee.as_str());
    let mut e = EcranFrais {
        titre: "Frais et tarifs",
        resume: annee.map_or_else(|| "Aucune année ouverte".into(), |a| a.code.clone()),
        annee: annee.map(|a| a.id.into()),
        annees: if annees.len() > 1 {
            annees
                .iter()
                .map(|a| AnneeChoix {
                    annee: a.id.into(),
                    libelle: a.code.clone(),
                })
                .collect()
        } else {
            Vec::new()
        },
        sans_annee: annee.is_none().then(|| Renvoi {
            phrase:
                "Les montants et les règles d'impayé appartiennent à une année : l'ouvrir d'abord."
                    .into(),
            ecran: "reglages.annee",
            bouton: "Ouvrir l'année",
        }),
        ferme: (annee.is_some() && !ouverte)
            .then_some("Année clôturée : ses montants et ses règles ne changent plus."),
        onglets: Vec::new(),
        onglet,
        peut_chiffrer: ouverte,
        frais: Vec::new(),
        retires: Vec::new(),
        genres: Vec::new(),
        modeles: Vec::new(),
        manquants: None,
        reductions: Vec::new(),
        modes: Vec::new(),
        sans_regle: None,
        regles: Vec::new(),
        consequences: Vec::new(),
        fait: None,
    };
    let annee = annee.map(|a| a.id);
    lire_frais(&mut cx, ctx, annee, &mut e).await?;
    e.reductions = lire_reductions(&mut cx, ctx).await?;
    e.modes = sqlx::query!(
        r#"SELECT m.code, m.libelle, m.reference_obligatoire,
                  e.id IS NOT NULL AS "accepte!"
             FROM mode_paiement m
             LEFT JOIN ecole_mode_paiement e ON e.mode_paiement_id = m.id AND e.ecole_id = $1
                                            AND e.deleted_at IS NULL
            WHERE m.deleted_at IS NULL AND (m.actif OR e.id IS NOT NULL)
            ORDER BY (m.code = 'AUTRE'), m.reference_obligatoire, m.libelle"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|m| ModeVu {
        code: m.code,
        libelle: m.libelle,
        detail: if m.reference_obligatoire {
            "Le numéro de la transaction est demandé à la caisse"
        } else {
            "Rien d'autre à noter"
        },
        accepte: m.accepte,
    })
    .collect();
    if let Some(a) = annee {
        e.regles = lire_regles(&mut cx, ctx, a).await?;
    }
    e.sans_regle = (annee.is_some() && e.regles.is_empty())
        .then_some("Aucune règle : un retard de paiement ne bloque rien.");
    e.consequences = Consequence::TOUTES
        .iter()
        .map(|c| {
            let (titre, aide) = consequence_fr(*c);
            ConsequenceChoix {
                consequence: *c,
                titre,
                aide,
            }
        })
        .collect();
    drop(cx);
    if let Some(a) = annee
        && ouverte
        && onglet == Onglet::Frais
        && d.exiger("frais.gerer").is_ok()
    {
        e.manquants = manquants(pool, ctx, a, &e.frais).await?;
    }
    let sans = e.frais.iter().filter(|f| f.alerte.is_some()).count() as i64;
    let acceptes = e.modes.iter().filter(|m| m.accepte).count() as i64;
    let carte = |o, libelle, detail, bon| OngletVu {
        onglet: o,
        libelle,
        detail,
        ton: if bon { "bon" } else { "attention" },
        actif: o == onglet,
    };
    e.onglets = vec![
        carte(
            Onglet::Frais,
            "Frais demandés",
            match (e.frais.len() as i64, sans) {
                (0, _) => "Aucun frais".into(),
                (n, 0) => pluriel(n, "frais", "frais"),
                (_, s) => format!("{} sans montant", pluriel(s, "frais", "frais")),
            },
            sans == 0 && !e.frais.is_empty(),
        ),
        carte(
            Onglet::Reductions,
            "Réductions",
            match e.reductions.len() as i64 {
                0 => "Aucune réduction".into(),
                n => pluriel(n, "réduction", "réductions"),
            },
            true,
        ),
        carte(
            Onglet::Modes,
            "Modes de paiement",
            match acceptes {
                0 => "Aucun mode accepté".into(),
                n => pluriel(n, "mode accepté", "modes acceptés"),
            },
            acceptes > 0,
        ),
        carte(
            Onglet::Impayes,
            "En cas d'impayé",
            match e.regles.len() as i64 {
                0 => "Rien n'est bloqué".into(),
                n => pluriel(n, "règle", "règles"),
            },
            true,
        ),
    ];
    Ok(e)
}

/// Un frais demandé à tous mais chiffré après les inscriptions (D-032, point 3).
async fn manquants(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Uuid,
    frais: &[FraisVu],
) -> Result<Option<Geste>, Erreur> {
    if frais.iter().all(|f| !f.obligatoire || f.tarifs.is_empty()) {
        return Ok(None);
    }
    let v = frais_manquants(pool, ctx, annee.into()).await?;
    let mut par_type: BTreeMap<&str, i64> = BTreeMap::new();
    for m in &v {
        *par_type.entry(m.libelle.as_str()).or_default() += 1;
    }
    if par_type.is_empty() {
        return Ok(None);
    }
    let quoi: Vec<String> = par_type
        .iter()
        .map(|(l, n)| format!("{l} ({})", pluriel(*n, "élève", "élèves")))
        .collect();
    Ok(Some(Geste {
        phrase: format!(
            "Des élèves déjà inscrits n'ont pas encore reçu ces frais : {}.",
            enumerer(&quoi)
        ),
        bouton: if v.len() == 1 {
            "Ajouter ce frais".into()
        } else {
            format!(
                "Ajouter ces {} frais",
                crate::accueil::nombre(v.len() as i64)
            )
        },
    }))
}

async fn relu(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueFrais,
    fait: String,
) -> Result<EcranFrais, Erreur> {
    let mut e = ecran_frais(pool, ctx, vue).await?;
    e.fait = Some(fait);
    Ok(e)
}

fn sur(annee: Option<AnneeScolaireId>, onglet: Onglet) -> VueFrais {
    VueFrais {
        annee,
        onglet: Some(onglet),
    }
}

// --- Les gestes de l'écran -------------------------------------------------------------------------

/// Ajoute un frais ; `existant` : le modifie.
pub async fn enregistrer(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    existant: Option<(TypeFraisId, i64)>,
    f: &FicheFrais,
) -> Result<EcranFrais, Erreur> {
    let nom = f.libelle.trim();
    let fait = match existant {
        Some((id, version)) => {
            reglages::modifier_frais(pool, ctx, id, version, f).await?;
            format!("{nom} : modification enregistrée.")
        }
        None if reglages::ajouter_frais(pool, ctx, f).await?.remis => {
            format!("{nom} avait été retiré : il est remis.")
        }
        None => format!("{nom} est ajouté. Il reste à fixer son montant."),
    };
    relu(pool, ctx, &sur(annee, Onglet::Frais), fait).await
}

pub async fn activer(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    frais: TypeFraisId,
    version: i64,
    actif: bool,
) -> Result<EcranFrais, Erreur> {
    let nom = reglages::activer_frais(pool, ctx, frais, version, actif).await?;
    let fait = if actif {
        format!("{nom} est remis.")
    } else {
        format!("{nom} est retiré.")
    };
    relu(pool, ctx, &sur(annee, Onglet::Frais), fait).await
}

pub async fn poser(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    frais: TypeFraisId,
    pour: &[Pour],
    m: &Montant,
) -> Result<EcranFrais, Erreur> {
    reglages::poser_montants(pool, ctx, annee, frais, pour, m).await?;
    let fait = format!("{} : montant enregistré.", gnf(m.montant));
    relu(pool, ctx, &sur(Some(annee), Onglet::Frais), fait).await
}

pub async fn changer(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    tarif: TarifId,
    version: i64,
    m: &Montant,
) -> Result<EcranFrais, Erreur> {
    reglages::changer_montant(pool, ctx, tarif, version, m).await?;
    let fait = format!("{} : montant enregistré.", gnf(m.montant));
    relu(pool, ctx, &sur(Some(annee), Onglet::Frais), fait).await
}

pub async fn retirer_montant(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    tarif: TarifId,
    version: i64,
) -> Result<EcranFrais, Erreur> {
    retirer_tarif(pool, ctx, tarif, version).await?;
    relu(
        pool,
        ctx,
        &sur(Some(annee), Onglet::Frais),
        "Montant retiré.".into(),
    )
    .await
}

pub async fn rattraper(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<EcranFrais, Erreur> {
    let n = rattraper_frais(pool, ctx, annee).await? as i64;
    let fait = match n {
        0 => "Aucun frais à ajouter.".into(),
        n => pluriel(n, "frais ajouté.", "frais ajoutés."),
    };
    relu(pool, ctx, &sur(Some(annee), Onglet::Frais), fait).await
}

pub async fn reduction(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    existante: Option<(TypeReductionId, i64)>,
    f: &FicheReduction,
) -> Result<EcranFrais, Erreur> {
    let r = reglages::enregistrer_reduction(pool, ctx, existante, f).await?;
    let nom = f.libelle.trim();
    let fait = if r.remis {
        format!("La réduction « {nom} » est remise.")
    } else {
        format!("La réduction « {nom} » est enregistrée.")
    };
    relu(pool, ctx, &sur(annee, Onglet::Reductions), fait).await
}

pub async fn retirer_reduction(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    r: TypeReductionId,
    version: i64,
) -> Result<EcranFrais, Erreur> {
    reglages::retirer_reduction(pool, ctx, r, version).await?;
    relu(
        pool,
        ctx,
        &sur(annee, Onglet::Reductions),
        "Réduction retirée ; celles déjà accordées restent.".into(),
    )
    .await
}

pub async fn modes(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    codes: &[String],
) -> Result<EcranFrais, Erreur> {
    accepter_modes(pool, ctx, codes).await?;
    relu(
        pool,
        ctx,
        &sur(annee, Onglet::Modes),
        "Modes de paiement enregistrés.".into(),
    )
    .await
}

pub async fn regle(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    consequence: Consequence,
    frais: Option<TypeFraisId>,
    f: &FicheRegle,
) -> Result<EcranFrais, Erreur> {
    reglages::ajouter_regle(pool, ctx, annee, consequence, frais, f).await?;
    relu(
        pool,
        ctx,
        &sur(Some(annee), Onglet::Impayes),
        "Règle ajoutée. Elle s'applique tout de suite.".into(),
    )
    .await
}

pub async fn changer_regle(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    regle: PolitiqueId,
    version: i64,
    f: &FicheRegle,
) -> Result<EcranFrais, Erreur> {
    reglages::changer_regle(pool, ctx, regle, version, f).await?;
    relu(
        pool,
        ctx,
        &sur(Some(annee), Onglet::Impayes),
        "Règle enregistrée.".into(),
    )
    .await
}

pub async fn retirer_regle(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    regle: PolitiqueId,
    version: i64,
) -> Result<EcranFrais, Erreur> {
    retirer_politique(pool, ctx, regle, version).await?;
    relu(
        pool,
        ctx,
        &sur(Some(annee), Onglet::Impayes),
        "Règle retirée : ce qu'elle bloquait ne l'est plus.".into(),
    )
    .await
}
