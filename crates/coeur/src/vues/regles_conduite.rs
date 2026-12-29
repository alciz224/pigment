//! « Règles de conduite » (B40, D-099) : les fautes qu'on note, les sanctions qu'on peut prononcer,
//! quand prévenir la direction, la note de conduite. L'application signale ; elle ne sanctionne
//! jamais d'elle-même (D112).

use std::collections::HashMap;

use domaine::discipline::{CONSULTER, Niveau, PARAMETRER};
use domaine::enums::{
    CategorieFaute, EvaluationPendantExclusion, GraviteFaute, NatureSanction, PorteeSeuil,
    StatutAnnee,
};
use domaine::id::{AnneeScolaireId, TypeFauteId, TypeSanctionId};
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use super::classes::{AnneeChoix, Renvoi, enumerer, pluriel};
use super::incidents::gravite;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::annee_de_travail;
use crate::contexte::Contexte;
use crate::discipline::conduite::{ReglesDiscipline, reglages_discipline, regler_discipline};
use crate::discipline::reglages::{self, FicheFaute, FicheSanction};
use crate::discipline::seuils::{
    DemandeSeuil, alertes_discipline, categorie_lisible, changer_seuil, poser_seuil, retirer_seuil,
    seuils,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Onglet {
    #[default]
    Fautes,
    Sanctions,
    Alertes,
    Note,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VueRegles {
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
pub struct FauteVue {
    pub faute: TypeFauteId,
    pub version: i64,
    pub libelle: String,
    pub categorie: CategorieFaute,
    pub genre: &'static str,
    pub gravite: GraviteFaute,
    pub gravite_dite: &'static str,
    pub ton: &'static str,
    /// « Notée 12 fois cette année ».
    pub notee: Option<String>,
    /// Ce qu'une modification change : dit seulement si elle est déjà notée.
    pub a_savoir: Option<String>,
    pub retirer: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SanctionVue {
    pub sanction: TypeSanctionId,
    pub version: i64,
    pub libelle: String,
    pub nature: NatureSanction,
    /// « Exclusion temporaire · 3 jours de cours au plus », sans redire le nom.
    pub detail: String,
    pub niveau: &'static str,
    pub ton: &'static str,
    pub visible: bool,
    pub visibilite: &'static str,
    pub duree: Option<i16>,
    /// Déjà prononcée : son genre ne change plus.
    pub nature_figee: Option<&'static str>,
    pub a_savoir: Option<String>,
    pub retirer: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Retire {
    pub id: Uuid,
    pub version: i64,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Choix<T> {
    pub valeur: T,
    pub libelle: &'static str,
    pub aide: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NatureChoix {
    pub nature: NatureSanction,
    pub libelle: &'static str,
    pub aide: String,
    /// Le choix proposé pour ce que voit la famille (D120).
    pub visible: bool,
    pub duree: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Geste {
    pub phrase: &'static str,
    pub bouton: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AlerteVue {
    pub alerte: Uuid,
    pub version: i64,
    /// « Violence », « Bagarre », « Toutes les fautes ».
    pub fautes: String,
    /// « Dès la 2e fois dans la période ».
    pub detail: String,
    pub nombre: i16,
    pub portee: PorteeSeuil,
    /// « 3 élèves y sont aujourd'hui ».
    pub aujourdhui: Option<String>,
    pub a_savoir: Option<&'static str>,
}

/// Ce qu'une alerte compte ; ni faute ni genre : toutes les fautes.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cible {
    pub faute: Option<TypeFauteId>,
    pub categorie: Option<CategorieFaute>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CibleChoix {
    pub libelle: String,
    pub cible: Cible,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GroupeCibles {
    pub titre: &'static str,
    pub cibles: Vec<CibleChoix>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModeNote {
    Aucune,
    Affichee,
    Comptee,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NoteVue {
    pub version: i64,
    pub mode: ModeNote,
    pub coefficient: String,
    pub exclusion: EvaluationPendantExclusion,
    pub sanctions_bulletin: bool,
    pub modes: Vec<Choix<ModeNote>>,
    pub exclusions: Vec<Choix<EvaluationPendantExclusion>>,
    pub bulletin: Vec<Choix<bool>>,
    /// Les bulletins déjà faits gardent ce qu'ils disent.
    pub a_savoir: Option<String>,
    /// Ce qui arrive aux notes déjà saisies si on choisit « Pas de note de conduite ».
    pub si_aucune: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FicheNote {
    pub mode: ModeNote,
    /// Lu seulement quand la note compte dans la moyenne.
    pub coefficient: String,
    pub exclusion: EvaluationPendantExclusion,
    pub sanctions_bulletin: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranRegles {
    pub titre: &'static str,
    pub resume: String,
    pub annee: Option<AnneeScolaireId>,
    /// Seulement s'il y en a plusieurs.
    pub annees: Vec<AnneeChoix>,
    /// Sans année : les fautes et les sanctions se déclarent, le reste attend.
    pub sans_annee: Option<Renvoi>,
    pub ferme: Option<&'static str>,
    pub onglets: Vec<OngletVu>,
    pub onglet: Onglet,
    /// Alertes et note de conduite : une année ouverte.
    pub peut_regler: bool,
    /// Ce que l'application ne fait jamais seule.
    pub principe: Option<&'static str>,
    pub proposes: Option<Geste>,
    pub fautes: Vec<FauteVue>,
    pub fautes_retirees: Vec<Retire>,
    pub categories: Vec<Choix<CategorieFaute>>,
    pub gravites: Vec<Choix<GraviteFaute>>,
    pub sanctions: Vec<SanctionVue>,
    pub sanctions_retirees: Vec<Retire>,
    pub natures: Vec<NatureChoix>,
    pub visibilites: Vec<Choix<bool>>,
    pub sans_alerte: Option<&'static str>,
    pub alertes: Vec<AlerteVue>,
    pub cibles: Vec<GroupeCibles>,
    pub portees: Vec<Choix<PorteeSeuil>>,
    pub note: Option<NoteVue>,
    pub fait: Option<String>,
}

const CATEGORIES: [CategorieFaute; 7] = [
    CategorieFaute::Comportement,
    CategorieFaute::Violence,
    CategorieFaute::Absence,
    CategorieFaute::Retard,
    CategorieFaute::Tricherie,
    CategorieFaute::Degradation,
    CategorieFaute::Autre,
];

const NATURES: [NatureSanction; 8] = [
    NatureSanction::AvertissementOral,
    NatureSanction::AvertissementEcrit,
    NatureSanction::Retenue,
    NatureSanction::TravailEducatif,
    NatureSanction::ExclusionCours,
    NatureSanction::Blame,
    NatureSanction::ExclusionTemporaire,
    NatureSanction::ExclusionDefinitive,
];

fn nature_dite(n: NatureSanction) -> (&'static str, &'static str) {
    match n {
        NatureSanction::AvertissementOral => ("Avertissement oral", "Dit à l'élève, noté ici."),
        NatureSanction::AvertissementEcrit => ("Avertissement écrit", "Remis par écrit."),
        NatureSanction::Retenue => ("Retenue", "L'élève reste après les cours."),
        NatureSanction::TravailEducatif => {
            ("Travail éducatif", "Un travail utile, jamais humiliant.")
        }
        NatureSanction::ExclusionCours => (
            "Exclusion de cours",
            "L'élève quitte le cours, pas l'école.",
        ),
        NatureSanction::Blame => (
            "Blâme",
            "Une faute grave, écrite au dossier. Le tuteur est informé avant.",
        ),
        NatureSanction::ExclusionTemporaire => (
            "Exclusion temporaire",
            "Quelques jours hors de l'école. Le tuteur est informé avant.",
        ),
        NatureSanction::ExclusionDefinitive => (
            "Exclusion définitive",
            "L'élève quitte l'école, après un conseil de discipline.",
        ),
    }
}

fn niveau_dit(n: Niveau) -> (&'static str, &'static str) {
    match n {
        Niveau::Mineure => ("Mineure", "neutre"),
        Niveau::Majeure => ("Majeure", "attention"),
        Niveau::Definitive => ("Définitive", "alerte"),
    }
}

fn fois(n: i64) -> String {
    format!("{} fois", crate::accueil::nombre(n))
}

/// D116 : les fonctions qui peuvent prononcer chaque niveau, par la permission du niveau.
async fn qui_prononce(cx: &mut PgConnection) -> Result<HashMap<String, Vec<String>>, Erreur> {
    let mut v: HashMap<String, Vec<String>> = HashMap::new();
    for r in sqlx::query!(
        "SELECT p.code, r.libelle
           FROM role_permission rp
           JOIN permission p ON p.id = rp.permission_id
           JOIN role r ON r.id = rp.role_id AND r.actif AND r.deleted_at IS NULL
          WHERE rp.deleted_at IS NULL AND p.code = ANY($1) ORDER BY r.libelle",
        &[
            Niveau::Mineure.permission().to_owned(),
            Niveau::Majeure.permission().to_owned(),
            Niveau::Definitive.permission().to_owned(),
        ]
    )
    .fetch_all(&mut *cx)
    .await?
    {
        v.entry(r.code).or_default().push(r.libelle.to_lowercase());
    }
    Ok(v)
}

async fn lire_fautes(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Option<Uuid>,
    e: &mut EcranRegles,
) -> Result<(), Erreur> {
    let alertes: HashMap<Uuid, i64> = sqlx::query!(
        r#"SELECT type_faute_id AS "t!", count(*) AS "n!" FROM seuil_alerte_discipline
            WHERE ecole_id = $1 AND annee_scolaire_id = $2 AND type_faute_id IS NOT NULL
              AND actif AND deleted_at IS NULL GROUP BY 1"#,
        ctx.ecole_id.0,
        annee
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| (r.t, r.n))
    .collect();
    for t in sqlx::query!(
        r#"SELECT t.id, t.version, t.libelle, t.categorie, t.gravite, t.actif,
                  coalesce(i.toutes, 0) AS "toutes!", coalesce(i.annee, 0) AS "annee!"
             FROM type_faute t
             LEFT JOIN (SELECT type_faute_id, count(*) AS toutes,
                               count(*) FILTER (WHERE annee_scolaire_id = $2) AS annee
                          FROM incident WHERE ecole_id = $1 AND deleted_at IS NULL
                         GROUP BY type_faute_id) i ON i.type_faute_id = t.id
            WHERE t.ecole_id = $1 AND t.deleted_at IS NULL ORDER BY t.libelle, t.id"#,
        ctx.ecole_id.0,
        annee
    )
    .fetch_all(&mut *cx)
    .await?
    {
        if !t.actif {
            e.fautes_retirees.push(Retire {
                id: t.id,
                version: t.version,
                libelle: t.libelle,
            });
            continue;
        }
        let categorie: CategorieFaute = t.categorie.parse()?;
        let g: GraviteFaute = t.gravite.parse()?;
        let (gravite_dite, ton) = gravite(g);
        let mut retirer = format!(
            "Retirer « {} » ? On ne pourra plus la choisir. On pourra la remettre.",
            t.libelle
        );
        if t.toutes > 0 {
            retirer.push_str(" Les incidents déjà notés restent.");
        }
        match alertes.get(&t.id) {
            None => {}
            Some(1) => retirer.push_str(" L'alerte qui la compte ne servira plus."),
            Some(_) => retirer.push_str(" Les alertes qui la comptent ne serviront plus."),
        }
        e.fautes.push(FauteVue {
            faute: TypeFauteId(t.id),
            version: t.version,
            categorie,
            genre: categorie_lisible(categorie),
            gravite: g,
            gravite_dite,
            ton,
            notee: (t.annee > 0).then(|| format!("notée {} cette année", fois(t.annee))),
            a_savoir: (t.toutes > 0).then(|| {
                format!(
                    "Déjà notée {} : ces incidents prendront le nouveau nom et la nouvelle gravité.",
                    fois(t.toutes)
                )
            }),
            retirer,
            libelle: t.libelle,
        });
    }
    let rang = |c: CategorieFaute| CATEGORIES.iter().position(|x| *x == c);
    e.fautes.sort_by_key(|f| rang(f.categorie));
    Ok(())
}

async fn lire_sanctions(
    cx: &mut PgConnection,
    ctx: &Contexte,
    e: &mut EcranRegles,
) -> Result<(), Erreur> {
    for t in sqlx::query!(
        r#"SELECT t.id, t.version, t.libelle, t.nature, t.duree_max_jours, t.visible_portail,
                  t.actif, coalesce(s.n, 0) AS "prononcees!"
             FROM type_sanction t
             LEFT JOIN (SELECT type_sanction_id, count(*) AS n FROM sanction
                         WHERE ecole_id = $1 AND deleted_at IS NULL
                         GROUP BY type_sanction_id) s ON s.type_sanction_id = t.id
            WHERE t.ecole_id = $1 AND t.deleted_at IS NULL ORDER BY t.libelle, t.id"#,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        if !t.actif {
            e.sanctions_retirees.push(Retire {
                id: t.id,
                version: t.version,
                libelle: t.libelle,
            });
            continue;
        }
        let nature: NatureSanction = t.nature.parse()?;
        let (niveau, ton) = niveau_dit(nature.niveau());
        let mut detail = Vec::new();
        if nature_dite(nature).0 != t.libelle {
            detail.push(nature_dite(nature).0.to_owned());
        }
        if let Some(n) = t.duree_max_jours {
            detail.push(format!(
                "{} au plus",
                pluriel(i64::from(n), "jour de cours", "jours de cours")
            ));
        }
        let deja = t.prononcees > 0;
        e.sanctions.push(SanctionVue {
            sanction: TypeSanctionId(t.id),
            version: t.version,
            nature,
            detail: detail.join(" · "),
            niveau,
            ton,
            visible: t.visible_portail,
            visibilite: if t.visible_portail {
                "La famille la voit"
            } else {
                "Reste à l'école"
            },
            duree: t.duree_max_jours,
            nature_figee: deja
                .then_some("Déjà prononcée : ce que c'est ne change plus. Pour autre chose, ajouter une sanction."),
            a_savoir: deja.then(|| {
                format!(
                    "Déjà prononcée {}. Ce que la famille voit de celles-là ne change pas.",
                    fois(t.prononcees)
                )
            }),
            retirer: format!(
                "Retirer « {} » ? On ne pourra plus la prononcer. On pourra la remettre.{}",
                t.libelle,
                if deja {
                    " Celles déjà prononcées restent."
                } else {
                    ""
                }
            ),
            libelle: t.libelle,
        });
    }
    let rang = |n: NatureSanction| NATURES.iter().position(|x| *x == n);
    e.sanctions.sort_by_key(|s| rang(s.nature));
    let qui = qui_prononce(cx).await?;
    e.natures = NATURES
        .into_iter()
        .map(|n| {
            let (libelle, aide) = nature_dite(n);
            let niveau = n.niveau();
            NatureChoix {
                nature: n,
                libelle,
                aide: match qui.get(niveau.permission()) {
                    Some(r) => format!("{aide} Prononcée par : {}.", enumerer(r)),
                    None => aide.to_owned(),
                },
                visible: n.visible_par_defaut(),
                duree: n == NatureSanction::ExclusionTemporaire,
            }
        })
        .collect();
    Ok(())
}

/// Ce qu'une alerte peut compter : tout, un genre, une faute précise.
fn cibles(fautes: &[FauteVue]) -> Vec<GroupeCibles> {
    let mut v = vec![GroupeCibles {
        titre: "Un genre de faute",
        cibles: std::iter::once(CibleChoix {
            libelle: "Toutes les fautes".into(),
            cible: Cible::default(),
        })
        .chain(
            CATEGORIES
                .into_iter()
                .filter(|c| fautes.iter().any(|f| f.categorie == *c))
                .map(|c| CibleChoix {
                    libelle: categorie_lisible(c).into(),
                    cible: Cible {
                        faute: None,
                        categorie: Some(c),
                    },
                }),
        )
        .collect(),
    }];
    if !fautes.is_empty() {
        v.push(GroupeCibles {
            titre: "Une faute précise",
            cibles: fautes
                .iter()
                .map(|f| CibleChoix {
                    libelle: f.libelle.clone(),
                    cible: Cible {
                        faute: Some(f.faute),
                        categorie: None,
                    },
                })
                .collect(),
        });
    }
    v
}

fn quand(nombre: i16, portee: PorteeSeuil) -> String {
    let duree = match portee {
        PorteeSeuil::Periode => "dans la période",
        PorteeSeuil::Annee => "dans l'année",
    };
    match nombre {
        1 => format!("Dès la 1re fois {duree}"),
        n => format!("Dès la {n}e fois {duree}"),
    }
}

async fn lire_note(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
    version: i64,
    r: &ReglesDiscipline,
) -> Result<NoteVue, Erreur> {
    let n = sqlx::query!(
        r#"SELECT (SELECT count(*) FROM bulletin WHERE ecole_id = $1 AND annee_scolaire_id = $2
                      AND deleted_at IS NULL) AS "bulletins!",
                  (SELECT count(*) FROM note_conduite WHERE ecole_id = $1 AND annee_scolaire_id = $2
                      AND deleted_at IS NULL) AS "notes!""#,
        ctx.ecole_id.0,
        annee
    )
    .fetch_one(&mut *cx)
    .await?;
    let mode = match (r.note_conduite_active, r.note_conduite_compte_moyenne) {
        (false, _) => ModeNote::Aucune,
        (true, false) => ModeNote::Affichee,
        (true, true) => ModeNote::Comptee,
    };
    Ok(NoteVue {
        version,
        mode,
        coefficient: r.coefficient_conduite.clone().unwrap_or_else(|| "1".into()),
        exclusion: r.evaluation_pendant_exclusion,
        sanctions_bulletin: r.afficher_sanctions_bulletin,
        modes: vec![
            Choix {
                valeur: ModeNote::Aucune,
                libelle: "Pas de note de conduite",
                aide: "Le bulletin n'en parle pas.".into(),
            },
            Choix {
                valeur: ModeNote::Affichee,
                libelle: "Écrite sur le bulletin",
                aide: "Elle se lit, mais ne change pas la moyenne.".into(),
            },
            Choix {
                valeur: ModeNote::Comptee,
                libelle: "Comptée dans la moyenne",
                aide: "Comme une matière, avec son coefficient.".into(),
            },
        ],
        exclusions: vec![
            Choix {
                valeur: EvaluationPendantExclusion::Exclue,
                libelle: "Ne compte pas",
                aide: "Comme une absence justifiée : la moyenne se fait sans elle.".into(),
            },
            Choix {
                valeur: EvaluationPendantExclusion::Absent,
                libelle: "Compte comme une absence",
                aide: "L'élève est noté absent, comme s'il n'était pas venu.".into(),
            },
        ],
        bulletin: vec![
            Choix {
                valeur: false,
                libelle: "Non",
                aide: "Le bulletin ne parle pas des sanctions.".into(),
            },
            Choix {
                valeur: true,
                libelle: "Oui",
                aide: "Seulement celles que la famille peut voir.".into(),
            },
        ],
        a_savoir: (n.bulletins > 0).then(|| {
            if n.bulletins == 1 {
                "1 bulletin est déjà fait cette année : il ne change pas.".into()
            } else {
                format!(
                    "{} sont déjà faits cette année : ils ne changent pas.",
                    pluriel(n.bulletins, "bulletin", "bulletins")
                )
            }
        }),
        si_aucune: (n.notes > 0).then(|| {
            if n.notes == 1 {
                "1 note de conduite est déjà saisie : elle est gardée, mais ne se verra plus."
                    .into()
            } else {
                format!(
                    "{} sont déjà saisies : elles sont gardées, mais ne se verront plus.",
                    pluriel(n.notes, "note de conduite", "notes de conduite")
                )
            }
        }),
    })
}

/// L'écran « Règles de conduite » au jour `le`. `discipline.parametrer`.
pub async fn ecran_regles(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueRegles,
    le: Date,
) -> Result<EcranRegles, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    d.exiger(PARAMETRER)?;
    let annees = sqlx::query!(
        "SELECT s.id, a.code, s.statut, s.date_debut, s.date_fin
           FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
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
    let mut e = EcranRegles {
        titre: "Règles de conduite",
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
                "Les alertes et la note de conduite appartiennent à une année : l'ouvrir d'abord."
                    .into(),
            ecran: "reglages.annee",
            bouton: "Ouvrir l'année",
        }),
        ferme: (annee.is_some() && !ouverte)
            .then_some("Année clôturée : ses alertes et sa note de conduite ne changent plus."),
        onglets: Vec::new(),
        onglet,
        peut_regler: ouverte,
        principe: match onglet {
            Onglet::Alertes => {
                Some("L'application signale l'élève. Elle ne le sanctionne jamais d'elle-même.")
            }
            _ => None,
        },
        proposes: None,
        fautes: Vec::new(),
        fautes_retirees: Vec::new(),
        categories: CATEGORIES
            .into_iter()
            .map(|c| Choix {
                valeur: c,
                libelle: categorie_lisible(c),
                aide: String::new(),
            })
            .collect(),
        gravites: [
            GraviteFaute::Legere,
            GraviteFaute::Moyenne,
            GraviteFaute::Grave,
        ]
        .into_iter()
        .map(|g| Choix {
            valeur: g,
            libelle: gravite(g).0,
            aide: String::new(),
        })
        .collect(),
        sanctions: Vec::new(),
        sanctions_retirees: Vec::new(),
        natures: Vec::new(),
        visibilites: vec![
            Choix {
                valeur: true,
                libelle: "La famille la voit",
                aide: "Sur le portail, et sur le bulletin si l'école le choisit.".into(),
            },
            Choix {
                valeur: false,
                libelle: "Reste à l'école",
                aide: "Seule l'école la connaît.".into(),
            },
        ],
        sans_alerte: None,
        alertes: Vec::new(),
        cibles: Vec::new(),
        portees: vec![
            Choix {
                valeur: PorteeSeuil::Periode,
                libelle: "Dans la période",
                aide: "Le compte repart de zéro à chaque trimestre ou semestre.".into(),
            },
            Choix {
                valeur: PorteeSeuil::Annee,
                libelle: "Dans l'année",
                aide: "Le compte dure toute l'année.".into(),
            },
        ],
        note: None,
        fait: None,
    };
    lire_fautes(&mut cx, ctx, annee.map(|a| a.id), &mut e).await?;
    lire_sanctions(&mut cx, ctx, &mut e).await?;
    e.cibles = cibles(&e.fautes);
    drop(cx);
    if let Some(a) = annee {
        // Combien d'élèves y sont aujourd'hui : seulement sur l'onglet, et pendant l'année.
        let voit = onglet == Onglet::Alertes
            && d.exiger(CONSULTER).is_ok()
            && (a.date_debut..=a.date_fin).contains(&le);
        let mut combien: HashMap<Uuid, i64> = HashMap::new();
        if voit {
            for x in alertes_discipline(pool, ctx, a.id.into(), Some(le)).await? {
                *combien.entry(x.seuil.id).or_default() += 1;
            }
        }
        for s in seuils(pool, ctx, a.id.into()).await? {
            e.alertes.push(AlerteVue {
                alerte: s.id,
                version: s.version,
                detail: quand(s.nombre, s.portee),
                nombre: s.nombre,
                portee: s.portee,
                aujourdhui: voit.then(|| match combien.get(&s.id).copied().unwrap_or(0) {
                    0 => "Aucun élève aujourd'hui".into(),
                    1 => "1 élève y est aujourd'hui".into(),
                    n => format!("{} y sont aujourd'hui", pluriel(n, "élève", "élèves")),
                }),
                a_savoir: s
                    .retiree
                    .then_some("Cette faute a été retirée : l'alerte ne sert plus."),
                fautes: s.fautes,
            });
        }
        let r = reglages_discipline(pool, ctx, a.id.into()).await?;
        let mut cx = pool.acquire().await?;
        e.note = Some(lire_note(&mut cx, ctx, a.id, r.version, &r.regles).await?);
    }
    e.sans_alerte = (annee.is_some() && e.alertes.is_empty())
        .then_some("Aucune alerte : la direction suit les incidents à la main.");
    e.proposes = match onglet {
        Onglet::Fautes if e.fautes.is_empty() => Some(Geste {
            phrase: "Commencer avec une liste courante : retards répétés, absence non justifiée, bagarre… Tout se change ensuite.",
            bouton: "Prendre la liste proposée",
        }),
        Onglet::Sanctions if e.sanctions.is_empty() => Some(Geste {
            phrase: "Commencer avec une liste courante : avertissement, retenue, blâme, exclusion… Tout se change ensuite.",
            bouton: "Prendre la liste proposée",
        }),
        _ => None,
    };
    e.onglets = onglets(&e);
    Ok(e)
}

fn onglets(e: &EcranRegles) -> Vec<OngletVu> {
    let carte = |o, libelle, detail, bon| OngletVu {
        onglet: o,
        libelle,
        detail,
        ton: if bon { "bon" } else { "attention" },
        actif: o == e.onglet,
    };
    vec![
        carte(
            Onglet::Fautes,
            "Fautes",
            match e.fautes.len() as i64 {
                0 => "Aucune faute".into(),
                n => pluriel(n, "faute", "fautes"),
            },
            !e.fautes.is_empty(),
        ),
        carte(
            Onglet::Sanctions,
            "Sanctions",
            match e.sanctions.len() as i64 {
                0 => "Aucune sanction".into(),
                n => pluriel(n, "sanction", "sanctions"),
            },
            !e.sanctions.is_empty(),
        ),
        carte(
            Onglet::Alertes,
            "Prévenir la direction",
            match e.alertes.len() as i64 {
                0 => "Aucune alerte".into(),
                n => pluriel(n, "alerte", "alertes"),
            },
            true,
        ),
        carte(
            Onglet::Note,
            "Note de conduite",
            match &e.note {
                None => "Avec l'année".into(),
                Some(n) => match n.mode {
                    ModeNote::Aucune => "Non utilisée".into(),
                    ModeNote::Affichee => "Hors de la moyenne".into(),
                    ModeNote::Comptee => format!("Coefficient {}", n.coefficient),
                },
            },
            true,
        ),
    ]
}

// --- Les gestes de l'écran -------------------------------------------------------------------------

async fn relu(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    onglet: Onglet,
    le: Date,
    fait: String,
) -> Result<EcranRegles, Erreur> {
    let vue = VueRegles {
        annee,
        onglet: Some(onglet),
    };
    let mut e = ecran_regles(pool, ctx, &vue, le).await?;
    e.fait = Some(fait);
    Ok(e)
}

/// Une phrase pour ce qui vient d'être ajouté, remis ou modifié.
fn dit(nom: &str, remis: Option<bool>) -> String {
    match remis {
        None => format!("« {nom} » : modification enregistrée."),
        Some(true) => format!("« {nom} » avait été retiré : c'est remis."),
        Some(false) => format!("« {nom} » est dans la liste."),
    }
}

fn active(nom: &str, actif: bool) -> String {
    if actif {
        format!("« {nom} » est de nouveau dans la liste.")
    } else {
        format!("« {nom} » n'est plus dans la liste.")
    }
}

/// Ajoute une faute ; `existante` : la modifie.
pub async fn enregistrer_faute(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    existante: Option<(TypeFauteId, i64)>,
    f: &FicheFaute,
    le: Date,
) -> Result<EcranRegles, Erreur> {
    let remis = match existante {
        Some((id, version)) => {
            reglages::modifier_faute(pool, ctx, id, version, f).await?;
            None
        }
        None => Some(reglages::ajouter_faute(pool, ctx, f).await?.remis),
    };
    let fait = dit(f.libelle.trim(), remis);
    relu(pool, ctx, annee, Onglet::Fautes, le, fait).await
}

pub async fn activer_faute(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    faute: TypeFauteId,
    version: i64,
    actif: bool,
    le: Date,
) -> Result<EcranRegles, Erreur> {
    let nom = reglages::activer_faute(pool, ctx, faute, version, actif).await?;
    relu(pool, ctx, annee, Onglet::Fautes, le, active(&nom, actif)).await
}

/// Ajoute une sanction ; `existante` : la modifie.
pub async fn enregistrer_sanction(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    existante: Option<(TypeSanctionId, i64)>,
    f: &FicheSanction,
    le: Date,
) -> Result<EcranRegles, Erreur> {
    let remis = match existante {
        Some((id, version)) => {
            reglages::modifier_sanction(pool, ctx, id, version, f).await?;
            None
        }
        None => Some(reglages::ajouter_sanction(pool, ctx, f).await?.remis),
    };
    let fait = dit(f.libelle.trim(), remis);
    relu(pool, ctx, annee, Onglet::Sanctions, le, fait).await
}

pub async fn activer_sanction(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    sanction: TypeSanctionId,
    version: i64,
    actif: bool,
    le: Date,
) -> Result<EcranRegles, Erreur> {
    let nom = reglages::activer_sanction(pool, ctx, sanction, version, actif).await?;
    relu(pool, ctx, annee, Onglet::Sanctions, le, active(&nom, actif)).await
}

/// Prend la liste proposée de l'onglet ouvert.
pub async fn prendre(
    pool: &PgPool,
    ctx: &Contexte,
    annee: Option<AnneeScolaireId>,
    onglet: Onglet,
    le: Date,
) -> Result<EcranRegles, Erreur> {
    let sanctions = onglet == Onglet::Sanctions;
    let onglet = if sanctions {
        Onglet::Sanctions
    } else {
        Onglet::Fautes
    };
    let fait = match reglages::prendre_proposes(pool, ctx, sanctions).await? {
        0 => "L'école a déjà sa liste : rien n'a changé.".into(),
        n if sanctions => format!(
            "{} dans la liste.",
            pluriel(n as i64, "sanction", "sanctions")
        ),
        n => format!("{} dans la liste.", pluriel(n as i64, "faute", "fautes")),
    };
    relu(pool, ctx, annee, onglet, le, fait).await
}

/// Un nombre de fois, tel que tapé.
fn nombre_lu(n: i64) -> Result<i16, Erreur> {
    match n {
        1..=100 => Ok(n as i16),
        _ => Err(Erreur::validation(
            "NOMBRE_HORS_LIMITES",
            "Le nombre de fois va de 1 à 100.",
        )),
    }
}

pub async fn ajouter_alerte(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    cible: &Cible,
    nombre: i64,
    portee: PorteeSeuil,
    le: Date,
) -> Result<EcranRegles, Erreur> {
    let nombre = nombre_lu(nombre)?;
    let type_faute = match cible.faute {
        None => None,
        Some(f) => Some(
            sqlx::query_scalar!(
                "SELECT code FROM type_faute
                  WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
                f.0,
                ctx.ecole_id.0
            )
            .fetch_optional(pool)
            .await?
            .ok_or(Erreur::Introuvable { entite: "faute" })?,
        ),
    };
    let d = DemandeSeuil {
        annee,
        type_faute,
        categorie: cible.categorie,
        nombre,
        portee,
    };
    poser_seuil(pool, ctx, &d).await?;
    let fait = "Alerte ajoutée : la direction verra l'élève dans « Incidents ».".into();
    relu(pool, ctx, Some(annee), Onglet::Alertes, le, fait).await
}

#[allow(clippy::too_many_arguments)]
pub async fn changer_alerte(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    alerte: Uuid,
    version: i64,
    nombre: i64,
    portee: PorteeSeuil,
    le: Date,
) -> Result<EcranRegles, Erreur> {
    changer_seuil(pool, ctx, alerte, version, nombre_lu(nombre)?, portee).await?;
    let fait = "Alerte modifiée.".into();
    relu(pool, ctx, Some(annee), Onglet::Alertes, le, fait).await
}

pub async fn retirer_alerte(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    alerte: Uuid,
    version: i64,
    le: Date,
) -> Result<EcranRegles, Erreur> {
    retirer_seuil(pool, ctx, alerte, version).await?;
    let fait = "Alerte retirée.".into();
    relu(pool, ctx, Some(annee), Onglet::Alertes, le, fait).await
}

/// La note de conduite, les évaluations manquées, le bulletin (D118, D120, D122).
pub async fn regler_note(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    version: i64,
    f: &FicheNote,
    le: Date,
) -> Result<EcranRegles, Erreur> {
    let compte = f.mode == ModeNote::Comptee;
    let r = ReglesDiscipline {
        note_conduite_active: f.mode != ModeNote::Aucune,
        note_conduite_compte_moyenne: compte,
        coefficient_conduite: compte.then(|| f.coefficient.clone()),
        evaluation_pendant_exclusion: f.exclusion,
        afficher_sanctions_bulletin: f.sanctions_bulletin,
    };
    regler_discipline(pool, ctx, annee, version, &r).await?;
    let fait = "Réglages enregistrés.".into();
    relu(pool, ctx, Some(annee), Onglet::Note, le, fait).await
}
