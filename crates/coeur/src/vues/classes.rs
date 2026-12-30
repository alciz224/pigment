//! « Classes et programme » (B32, D-091) : les classes de l'année, leur salle et leur titulaire,
//! puis la feuille de chaque niveau, avec toutes les matières du catalogue (D164).

use std::collections::{BTreeMap, HashSet};

use crate::annee::classes::nom_ecrit;
use domaine::annee::{Centiemes, nom_de_classe_propose};
use domaine::enums::{StatutAnnee, TypeSalle};
use domaine::id::{AnneeScolaireId, ClasseId, EnseignantId, SalleId};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::jauge::{Jauge, places};
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::annee::classes::{
    DemandeClasse, ModificationClasse, creer_classes, modifier_classe, retirer_classe,
};
use crate::annee::programme::{FeuilleProgramme, LigneVue, enregistrer_programme};
use crate::contexte::Contexte;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Onglet {
    #[default]
    Classes,
    Programme,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VueClasses {
    /// Vide : l'année de travail.
    pub annee: Option<AnneeScolaireId>,
    pub onglet: Option<Onglet>,
    /// La feuille montrée ; vide : le premier niveau qui a des classes sans programme, sinon le
    /// premier.
    pub niveau: Option<String>,
    pub serie: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AnneeChoix {
    pub annee: AnneeScolaireId,
    pub libelle: String,
}

/// Une phrase et l'écran où agir ; sans écran, la phrase seule.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Renvoi {
    pub phrase: String,
    pub ecran: &'static str,
    pub bouton: &'static str,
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
pub struct ClasseLigne {
    pub classe: ClasseId,
    pub version: i64,
    pub nom: String,
    /// « 32 élèves · Salle 4 · titulaire Camara Mariama ».
    pub detail: String,
    /// « 3 matières sans enseignant ».
    pub alerte: Option<String>,
    pub salle: Option<SalleId>,
    pub titulaire: Option<EnseignantId>,
    /// Confiée à un maître : pourquoi le titulaire ne change pas ici (D-080).
    pub titulaire_fixe: Option<&'static str>,
    pub peut_retirer: bool,
    /// Les places de sa salle, si elles sont connues.
    pub places: Option<Jauge>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NiveauVu {
    pub libelle: String,
    pub detail: String,
    pub classes: Vec<ClasseLigne>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CycleVu {
    pub libelle: String,
    pub niveaux: Vec<NiveauVu>,
}

/// Un niveau (et sa série) où ouvrir des classes, avec les prochains noms libres (D177).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NiveauAOuvrir {
    pub niveau: String,
    pub serie: Option<String>,
    pub libelle: String,
    pub noms: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Reprise {
    pub phrase: String,
    pub bouton: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SalleChoix {
    pub salle: SalleId,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TitulaireChoix {
    pub enseignant: EnseignantId,
    pub libelle: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NiveauChoix {
    pub niveau: String,
    pub libelle: String,
    pub detail: String,
    pub ton: &'static str,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SerieChoix {
    pub serie: Option<String>,
    pub libelle: String,
    pub actif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MatiereFeuille {
    pub matiere: String,
    pub libelle: String,
    /// Vide : pas enseignée.
    pub coefficient: String,
    pub heures: String,
    pub type_salle: Option<TypeSalle>,
    pub vu: Option<LigneVue>,
    /// Feuille d'une série : ce que dit la feuille commune (« 4 pour toutes les séries »).
    pub commun: Option<String>,
    /// Enseignée : pourquoi elle ne se retire pas.
    pub enseignee: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ValeurModele {
    pub matiere: String,
    pub coefficient: String,
    pub heures: String,
    pub type_salle: Option<TypeSalle>,
}

/// Le programme d'un autre niveau, pour partir de lui.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Modele {
    pub libelle: String,
    pub lignes: Vec<ValeurModele>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TypeSalleChoix {
    pub type_salle: TypeSalle,
    pub libelle: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FeuilleVue {
    pub niveau: String,
    pub serie: Option<String>,
    pub titre: String,
    /// « 8 matières · coefficients 20 · 28 h par semaine ».
    pub resume: String,
    pub niveaux: Vec<NiveauChoix>,
    pub series: Vec<SerieChoix>,
    pub lignes: Vec<MatiereFeuille>,
    pub a_savoir: Vec<String>,
    /// Seulement quand la feuille est vide.
    pub modeles: Vec<Modele>,
    pub types_salle: Vec<TypeSalleChoix>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EcranClasses {
    pub titre: &'static str,
    pub resume: String,
    pub annee: Option<AnneeScolaireId>,
    /// Seulement s'il y en a plusieurs.
    pub annees: Vec<AnneeChoix>,
    /// Rien à faire ici avant autre chose.
    pub vide: Option<Renvoi>,
    /// Année clôturée : on lit, on ne change plus.
    pub ferme: Option<&'static str>,
    pub onglets: Vec<OngletVu>,
    pub onglet: Onglet,
    pub peut_modifier: bool,
    pub cycles: Vec<CycleVu>,
    pub ouvrir: Vec<NiveauAOuvrir>,
    pub reprendre: Option<Reprise>,
    pub salles: Vec<SalleChoix>,
    pub titulaires: Vec<TitulaireChoix>,
    pub renvois: Vec<Renvoi>,
    pub feuille: Option<FeuilleVue>,
    pub fait: Option<String>,
}

pub(crate) fn pluriel(n: i64, un: &str, plusieurs: &str) -> String {
    format!("{} {}", nombre(n), if n > 1 { plusieurs } else { un })
}

pub(crate) fn enumerer(noms: &[String]) -> String {
    match noms {
        [] => String::new(),
        [un] => un.clone(),
        [debut @ .., dernier] => format!("{} et {dernier}", debut.join(", ")),
    }
}

pub(crate) fn salle_fr(t: TypeSalle) -> &'static str {
    match t {
        TypeSalle::Ordinaire => "Salle de classe",
        TypeSalle::Informatique => "Salle informatique",
        TypeSalle::Laboratoire => "Laboratoire",
        TypeSalle::Sport => "Terrain de sport",
        TypeSalle::Bibliotheque => "Bibliothèque",
        TypeSalle::Autre => "Autre salle",
    }
}

pub(crate) const TYPES_SALLE: [TypeSalle; 6] = [
    TypeSalle::Ordinaire,
    TypeSalle::Informatique,
    TypeSalle::Laboratoire,
    TypeSalle::Sport,
    TypeSalle::Bibliotheque,
    TypeSalle::Autre,
];

/// Combien de classes on propose de créer d'un coup.
const NOMS_PROPOSES: usize = 6;

/// Un niveau que l'école propose cette année.
struct Niveau {
    id: Uuid,
    code: String,
    libelle: String,
    cycle: String,
    calendrier: bool,
    /// Code et libellé.
    series: Vec<(Uuid, String, String)>,
}

struct Classe {
    id: Uuid,
    version: i64,
    nom: String,
    niveau: Uuid,
    serie: Option<Uuid>,
    salle: Option<Uuid>,
    salle_nom: Option<String>,
    capacite: Option<i16>,
    titulaire: Option<Uuid>,
    titulaire_nom: Option<String>,
    maitre_unique: bool,
    eleves: i64,
    sans_enseignant: i64,
    utilisee: bool,
}

struct Ligne {
    id: Uuid,
    version: i64,
    niveau: Uuid,
    serie: Option<Uuid>,
    matiere: String,
    coefficient: Centiemes,
    heures: Centiemes,
    type_salle: Option<TypeSalle>,
    classes: Vec<String>,
}

pub async fn ecran_classes(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueClasses,
) -> Result<EcranClasses, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let peut_classes = d.exiger("classe.gerer").is_ok();
    let peut_programme = d.exiger("programme.gerer").is_ok();
    if !peut_programme {
        d.exiger("classe.gerer")?;
    }
    let annees = sqlx::query!(
        "SELECT s.id, a.code, s.statut, s.date_debut
           FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
          WHERE s.ecole_id = $1 AND s.deleted_at IS NULL ORDER BY s.date_debut DESC",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let onglet = match vue.onglet.unwrap_or_default() {
        Onglet::Classes if !peut_classes => Onglet::Programme,
        Onglet::Programme if !peut_programme => Onglet::Classes,
        o => o,
    };
    let mut e = EcranClasses {
        titre: "Classes et programme",
        resume: String::new(),
        annee: None,
        annees: Vec::new(),
        vide: None,
        ferme: None,
        onglets: Vec::new(),
        onglet,
        peut_modifier: false,
        cycles: Vec::new(),
        ouvrir: Vec::new(),
        reprendre: None,
        salles: Vec::new(),
        titulaires: Vec::new(),
        renvois: Vec::new(),
        feuille: None,
        fait: None,
    };
    let travail = annee_de_travail(&mut cx, ctx.ecole_id)
        .await?
        .map(|a| a.0.0);
    let id = match vue.annee {
        Some(a) => Some(a.0),
        None => travail.or(annees.first().map(|a| a.id)),
    };
    let Some(annee) = annees.iter().find(|a| Some(a.id) == id) else {
        if vue.annee.is_some() {
            return Err(Erreur::Introuvable {
                entite: "année scolaire",
            });
        }
        e.resume = "Aucune année ouverte".into();
        e.vide = Some(Renvoi {
            phrase: "Les classes et le programme appartiennent à une année : l'ouvrir d'abord."
                .into(),
            ecran: "reglages.annee",
            bouton: "Ouvrir l'année",
        });
        return Ok(e);
    };
    e.annee = Some(annee.id.into());
    if annees.len() > 1 {
        e.annees = annees
            .iter()
            .map(|a| AnneeChoix {
                annee: a.id.into(),
                libelle: a.code.clone(),
            })
            .collect();
    }
    let ouverte = annee.statut != StatutAnnee::Cloturee.as_str();
    if !ouverte {
        e.ferme = Some("Année clôturée : ses classes et son programme ne changent plus.");
    }
    let niveaux = lire_niveaux(&mut cx, ctx, annee.id).await?;
    if niveaux.is_empty() {
        e.resume = annee.code.clone();
        e.vide = Some(Renvoi {
            phrase: "L'école n'a encore choisi aucun cycle (primaire, collège…).".into(),
            ecran: "reglages.ecole",
            bouton: "Choisir les cycles",
        });
        return Ok(e);
    }
    let classes = lire_classes(&mut cx, ctx, annee.id).await?;
    let lignes = lire_programme(&mut cx, ctx, annee.id).await?;
    let eleves: i64 = classes.iter().map(|c| c.eleves).sum();
    e.resume = format!(
        "{} · {} · {}",
        annee.code,
        pluriel(classes.len() as i64, "classe", "classes"),
        pluriel(eleves, "élève placé", "élèves placés")
    );
    e.peut_modifier = ouverte;

    // Les classes d'un niveau sans programme n'auront ni notes ni bulletins.
    let sans_programme: Vec<&Niveau> = niveaux
        .iter()
        .filter(|n| {
            classes
                .iter()
                .any(|c| c.niveau == n.id && !a_un_programme(&lignes, n.id, c.serie))
        })
        .collect();
    if peut_classes {
        e.onglets.push(OngletVu {
            onglet: Onglet::Classes,
            libelle: "Classes",
            detail: match classes.len() {
                0 => "Aucune classe".into(),
                n => pluriel(n as i64, "classe", "classes"),
            },
            ton: if classes.is_empty() {
                "attention"
            } else {
                "bon"
            },
            actif: onglet == Onglet::Classes,
        });
    }
    if peut_programme {
        e.onglets.push(OngletVu {
            onglet: Onglet::Programme,
            libelle: "Programme",
            detail: match (lignes.is_empty(), sans_programme.len()) {
                (true, _) => "Aucune matière".into(),
                (_, 0) => "Matières et coefficients".into(),
                (_, n) => pluriel(n as i64, "niveau à compléter", "niveaux à compléter"),
            },
            ton: if lignes.is_empty() || !sans_programme.is_empty() {
                "attention"
            } else {
                "bon"
            },
            actif: onglet == Onglet::Programme,
        });
    }
    match onglet {
        Onglet::Classes => {
            vue_classes(&mut e, &niveaux, &classes, ouverte);
            if ouverte {
                lire_choix(&mut cx, ctx, &classes, &mut e).await?;
                let a_reprendre = classes_d_avant(&mut cx, ctx, annee.id).await?;
                if let Some((code, liste)) = &a_reprendre
                    && !liste.is_empty()
                {
                    let noms: Vec<String> = liste.iter().map(|c| c.nom.clone()).collect();
                    let n = noms.len() as i64;
                    let suite = noms.len().saturating_sub(4) as i64;
                    let mut cites: Vec<String> = noms.into_iter().take(4).collect();
                    if suite > 0 {
                        cites.push(pluriel(suite, "autre", "autres"));
                    }
                    e.reprendre = Some(Reprise {
                        phrase: format!(
                            "{code} avait aussi {}. Elles reviennent avec leur salle ; le titulaire se choisit chaque année.",
                            enumerer(&cites)
                        ),
                        bouton: format!("Reprendre {}", pluriel(n, "classe", "classes")),
                    });
                }
            }
            let manque: i64 = classes.iter().map(|c| c.sans_enseignant).sum();
            if ouverte && manque > 0 {
                let phrase = format!(
                    "{} dans l'école.",
                    pluriel(
                        manque,
                        "matière sans enseignant",
                        "matières sans enseignant"
                    )
                );
                e.renvois.push(if Some(annee.id) == travail {
                    Renvoi {
                        phrase,
                        ecran: "edt.construire",
                        bouton: "Dire qui enseigne",
                    }
                } else {
                    Renvoi {
                        phrase: format!(
                            "{phrase} On dira qui enseigne quand {} sera l'année de travail.",
                            annee.code
                        ),
                        ecran: "",
                        bouton: "",
                    }
                });
            }
            let muets: BTreeMap<&str, ()> = niveaux
                .iter()
                .filter(|n| !n.calendrier)
                .map(|n| (n.cycle.as_str(), ()))
                .collect();
            if ouverte && !muets.is_empty() {
                let noms: Vec<String> = muets.keys().map(|c| (*c).to_owned()).collect();
                e.renvois.push(Renvoi {
                    phrase: format!(
                        "{} : pas encore de périodes, donc pas de classe à ouvrir.",
                        enumerer(&noms)
                    ),
                    ecran: "reglages.annee",
                    bouton: "Poser les périodes",
                });
            }
        }
        Onglet::Programme => {
            e.feuille = Some(
                vue_feuille(
                    &mut cx,
                    annee.id,
                    vue,
                    &niveaux,
                    &classes,
                    &lignes,
                    &sans_programme,
                )
                .await?,
            );
        }
    }
    Ok(e)
}

/// La ligne commune ou celle de la série donne une matière à cette classe.
fn a_un_programme(lignes: &[Ligne], niveau: Uuid, serie: Option<Uuid>) -> bool {
    lignes
        .iter()
        .any(|l| l.niveau == niveau && (l.serie.is_none() || l.serie == serie))
}

fn vue_classes(e: &mut EcranClasses, niveaux: &[Niveau], classes: &[Classe], ouverte: bool) {
    let pris: HashSet<String> = classes.iter().map(|c| c.nom.to_lowercase()).collect();
    for n in niveaux {
        let siennes: Vec<&Classe> = classes.iter().filter(|c| c.niveau == n.id).collect();
        if !siennes.is_empty() {
            let vu = NiveauVu {
                libelle: n.libelle.clone(),
                detail: format!(
                    "{} · {}",
                    pluriel(siennes.len() as i64, "classe", "classes"),
                    pluriel(siennes.iter().map(|c| c.eleves).sum(), "élève", "élèves")
                ),
                classes: siennes.into_iter().map(ligne_classe).collect(),
            };
            match e.cycles.last_mut().filter(|c| c.libelle == n.cycle) {
                Some(c) => c.niveaux.push(vu),
                None => e.cycles.push(CycleVu {
                    libelle: n.cycle.clone(),
                    niveaux: vec![vu],
                }),
            }
        }
        if !ouverte || !n.calendrier {
            continue;
        }
        let series: Vec<Option<&(Uuid, String, String)>> = if n.series.is_empty() {
            vec![None]
        } else {
            n.series.iter().map(Some).collect()
        };
        for s in series {
            let code = s.map(|s| s.1.as_str());
            e.ouvrir.push(NiveauAOuvrir {
                niveau: n.code.clone(),
                serie: s.map(|s| s.1.clone()),
                libelle: match s {
                    Some(s) => format!("{} {}", n.libelle, s.1),
                    None => n.libelle.clone(),
                },
                noms: ('A'..='Z')
                    .map(|l| nom_de_classe_propose(&n.libelle, code, &l.to_string()))
                    .filter(|nom| !pris.contains(&nom.to_lowercase()))
                    .take(NOMS_PROPOSES)
                    .collect(),
            });
        }
    }
}

fn ligne_classe(c: &Classe) -> ClasseLigne {
    let mut detail = vec![match c.eleves {
        0 => "Pas encore d'élève".to_owned(),
        n => pluriel(n, "élève", "élèves"),
    }];
    detail.extend(c.salle_nom.clone());
    detail.extend(c.titulaire_nom.as_ref().map(|t| {
        if c.maitre_unique {
            format!("maître {t}")
        } else {
            format!("titulaire {t}")
        }
    }));
    ClasseLigne {
        classe: c.id.into(),
        version: c.version,
        nom: c.nom.clone(),
        detail: detail.join(" · "),
        alerte: (c.sans_enseignant > 0).then(|| {
            pluriel(
                c.sans_enseignant,
                "matière sans enseignant",
                "matières sans enseignant",
            )
        }),
        salle: c.salle.map(Into::into),
        titulaire: c.titulaire.map(Into::into),
        titulaire_fixe: c.maitre_unique.then_some(
            "Classe confiée à un maître : il se change dans « Construire l'emploi du temps ».",
        ),
        peut_retirer: !c.utilisee,
        places: places(c.eleves, c.capacite),
    }
}

async fn lire_niveaux(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
) -> Result<Vec<Niveau>, Erreur> {
    let mut niveaux: Vec<Niveau> = sqlx::query!(
        r#"SELECT n.id, n.code, n.libelle, y.libelle AS cycle,
                  EXISTS (SELECT 1 FROM calendrier k WHERE k.annee_scolaire_id = $2
                             AND k.cycle_id = y.id AND k.deleted_at IS NULL) AS "calendrier!"
             FROM ecole_cycle ec
             JOIN cycle y ON y.id = ec.cycle_id
             JOIN niveau n ON n.cycle_id = y.id AND n.deleted_at IS NULL
            WHERE ec.ecole_id = $1
              -- Un niveau retiré du référentiel, ou un cycle que l'école ne propose plus, reste
              -- montré tant qu'il porte des classes.
              AND ((ec.deleted_at IS NULL AND n.actif)
                   OR EXISTS (SELECT 1 FROM classe c WHERE c.annee_scolaire_id = $2
                                 AND c.niveau_id = n.id AND c.deleted_at IS NULL))
            ORDER BY y.ordre, n.ordre"#,
        ctx.ecole_id.0,
        annee
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| Niveau {
        id: r.id,
        code: r.code,
        libelle: r.libelle,
        cycle: r.cycle,
        calendrier: r.calendrier,
        series: Vec::new(),
    })
    .collect();
    for r in sqlx::query!(
        "SELECT ns.niveau_id, s.id, s.code, s.libelle FROM niveau_serie ns JOIN serie s ON s.id = ns.serie_id
          WHERE ns.deleted_at IS NULL AND s.deleted_at IS NULL AND s.actif ORDER BY s.code"
    )
    .fetch_all(&mut *cx)
    .await?
    {
        if let Some(n) = niveaux.iter_mut().find(|n| n.id == r.niveau_id) {
            n.series.push((r.id, r.code, r.libelle));
        }
    }
    Ok(niveaux)
}

async fn lire_classes(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
) -> Result<Vec<Classe>, Erreur> {
    Ok(sqlx::query!(
        r#"WITH eleves AS (
               SELECT classe_id, count(*) FILTER (WHERE statut = 'inscrit') AS presents, count(*) AS tous
                 FROM inscription WHERE annee_scolaire_id = $2 AND deleted_at IS NULL GROUP BY classe_id
           ), sans AS (
               -- La ligne de la série l'emporte (D154).
               SELECT x.classe_id, count(*) AS n
                 FROM (SELECT DISTINCT ON (c.id, p.matiere_id) c.id AS classe_id, p.id AS programme_id
                         FROM classe c
                         JOIN programme p ON p.annee_scolaire_id = c.annee_scolaire_id
                                         AND p.niveau_id = c.niveau_id AND p.deleted_at IS NULL
                                         AND (p.serie_id IS NULL OR p.serie_id = c.serie_id)
                        WHERE c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
                        ORDER BY c.id, p.matiere_id, p.serie_id NULLS LAST) x
                WHERE NOT EXISTS (SELECT 1 FROM attribution a
                                    JOIN enseignant e ON e.id = a.enseignant_id AND e.actif
                                   WHERE a.classe_id = x.classe_id
                                     AND a.programme_id = x.programme_id AND a.deleted_at IS NULL)
                GROUP BY x.classe_id
           )
           SELECT c.id, c.version, c.nom, c.niveau_id, c.serie_id, c.salle_id, s.nom AS "salle?",
                  s.capacite AS "capacite?",
                  c.titulaire_id, t.nom || ' ' || t.prenom AS "titulaire?", c.maitre_unique,
                  coalesce(e.presents, 0) AS "eleves!", coalesce(m.n, 0) AS "sans!",
                  (coalesce(e.tous, 0) > 0
                   OR EXISTS (SELECT 1 FROM evaluation x WHERE x.classe_id = c.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM appel x WHERE x.classe_id = c.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM bulletin x WHERE x.classe_id = c.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM seance x WHERE x.classe_id = c.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM message x WHERE x.classe_id = c.id AND x.deleted_at IS NULL))
                      AS "utilisee!"
             FROM classe c
             LEFT JOIN eleves e ON e.classe_id = c.id
             LEFT JOIN sans m ON m.classe_id = c.id
             LEFT JOIN salle s ON s.id = c.salle_id
             LEFT JOIN enseignant t ON t.id = c.titulaire_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
            ORDER BY lower(c.nom)"#,
        ctx.ecole_id.0,
        annee
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| Classe {
        id: r.id,
        version: r.version,
        nom: r.nom,
        niveau: r.niveau_id,
        serie: r.serie_id,
        salle: r.salle_id,
        salle_nom: r.salle,
        capacite: r.capacite,
        titulaire: r.titulaire_id,
        titulaire_nom: r.titulaire,
        maitre_unique: r.maitre_unique,
        eleves: r.eleves,
        sans_enseignant: r.sans,
        utilisee: r.utilisee,
    })
    .collect())
}

async fn lire_programme(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
) -> Result<Vec<Ligne>, Erreur> {
    sqlx::query!(
        r#"SELECT p.id, p.version, p.niveau_id, p.serie_id, m.code,
                  (p.coefficient * 100)::int8 AS "coefficient!", (p.heures_semaine * 100)::int8 AS "heures!",
                  p.type_salle,
                  ARRAY(SELECT c.nom FROM attribution a JOIN classe c ON c.id = a.classe_id
                         WHERE a.programme_id = p.id AND a.deleted_at IS NULL ORDER BY c.nom) AS "classes!"
             FROM programme p JOIN matiere m ON m.id = p.matiere_id
            WHERE p.ecole_id = $1 AND p.annee_scolaire_id = $2 AND p.deleted_at IS NULL
            ORDER BY outil_cle_recherche(m.libelle)"#,
        ctx.ecole_id.0,
        annee
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| {
        Ok(Ligne {
            id: r.id,
            version: r.version,
            niveau: r.niveau_id,
            serie: r.serie_id,
            matiere: r.code,
            coefficient: Centiemes::depuis_centiemes(r.coefficient),
            heures: Centiemes::depuis_centiemes(r.heures),
            type_salle: r.type_salle.as_deref().map(str::parse).transpose()?,
            classes: r.classes,
        })
    })
    .collect()
}

/// Les salles (et qui y est déjà), les titulaires possibles.
async fn lire_choix(
    cx: &mut PgConnection,
    ctx: &Contexte,
    classes: &[Classe],
    e: &mut EcranClasses,
) -> Result<(), Erreur> {
    e.salles = sqlx::query!(
        "SELECT id, nom, capacite FROM salle WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY lower(nom)",
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|s| {
        let mut l = vec![s.nom];
        l.extend(s.capacite.map(|c| pluriel(i64::from(c), "place", "places")));
        // Deux classes dans une salle : possible (matin et après-midi), alors on le dit.
        let deja: Vec<String> = classes
            .iter()
            .filter(|c| c.salle == Some(s.id))
            .map(|c| c.nom.clone())
            .collect();
        if !deja.is_empty() {
            l.push(enumerer(&deja));
        }
        SalleChoix {
            salle: s.id.into(),
            libelle: l.join(" · "),
        }
    })
    .collect();
    let actuels: Vec<Uuid> = classes.iter().filter_map(|c| c.titulaire).collect();
    e.titulaires = sqlx::query!(
        r#"SELECT id, nom || ' ' || prenom AS "nom!", actif FROM enseignant
            WHERE ecole_id = $1 AND ((actif AND deleted_at IS NULL) OR id = ANY($2))
            ORDER BY nom, prenom, id"#,
        ctx.ecole_id.0,
        &actuels
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|t| {
        let deja: Vec<String> = classes
            .iter()
            .filter(|c| c.titulaire == Some(t.id))
            .map(|c| c.nom.clone())
            .collect();
        TitulaireChoix {
            enseignant: t.id.into(),
            libelle: match (t.actif, deja.is_empty()) {
                (false, _) => format!("{} · a quitté l'école", t.nom),
                (true, false) => format!("{} · {}", t.nom, enumerer(&deja)),
                (true, true) => t.nom,
            },
        }
    })
    .collect();
    Ok(())
}

struct ClasseDAvant {
    niveau: String,
    serie: Option<String>,
    nom: String,
    salle: Option<Uuid>,
}

/// Les classes de l'année d'avant qui n'existent pas dans celle-ci, là où elles peuvent s'ouvrir.
async fn classes_d_avant(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: Uuid,
) -> Result<Option<(String, Vec<ClasseDAvant>)>, Erreur> {
    let Some(avant) = sqlx::query!(
        "SELECT s.id, a.code FROM annee_scolaire s JOIN annee a ON a.id = s.annee_id
          WHERE s.ecole_id = $1 AND s.deleted_at IS NULL
            AND s.date_debut < (SELECT date_debut FROM annee_scolaire WHERE id = $2)
          ORDER BY s.date_debut DESC LIMIT 1",
        ctx.ecole_id.0,
        annee
    )
    .fetch_optional(&mut *cx)
    .await?
    else {
        return Ok(None);
    };
    let liste = sqlx::query!(
        r#"SELECT n.code AS niveau, s.code AS "serie?", c.nom, sa.id AS "salle?"
             FROM classe c
             JOIN niveau n ON n.id = c.niveau_id AND n.actif AND n.deleted_at IS NULL
             JOIN cycle y ON y.id = c.cycle_id
             JOIN ecole_cycle ec ON ec.ecole_id = c.ecole_id AND ec.cycle_id = c.cycle_id
                                AND ec.deleted_at IS NULL
             JOIN calendrier k ON k.annee_scolaire_id = $2 AND k.cycle_id = c.cycle_id
                              AND k.deleted_at IS NULL
             LEFT JOIN serie s ON s.id = c.serie_id
             LEFT JOIN salle sa ON sa.id = c.salle_id AND sa.deleted_at IS NULL
            WHERE c.annee_scolaire_id = $1 AND c.deleted_at IS NULL
              AND (s.id IS NULL OR (s.actif AND s.deleted_at IS NULL))
              AND NOT EXISTS (SELECT 1 FROM classe x WHERE x.annee_scolaire_id = $2
                                 AND lower(x.nom) = lower(c.nom) AND x.deleted_at IS NULL)
            ORDER BY y.ordre, n.ordre, lower(c.nom)"#,
        avant.id,
        annee
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| ClasseDAvant {
        niveau: r.niveau,
        serie: r.serie,
        nom: r.nom,
        salle: r.salle,
    })
    .collect();
    Ok(Some((avant.code, liste)))
}

async fn vue_feuille(
    cx: &mut PgConnection,
    annee: Uuid,
    vue: &VueClasses,
    niveaux: &[Niveau],
    classes: &[Classe],
    lignes: &[Ligne],
    sans_programme: &[&Niveau],
) -> Result<FeuilleVue, Erreur> {
    let n = match &vue.niveau {
        Some(code) => niveaux
            .iter()
            .find(|n| n.code == *code)
            .ok_or(Erreur::Introuvable { entite: "niveau" })?,
        None => sans_programme.first().copied().unwrap_or(
            niveaux
                .iter()
                .find(|n| classes.iter().any(|c| c.niveau == n.id))
                .unwrap_or(&niveaux[0]),
        ),
    };
    let serie = match vue.serie.as_deref().filter(|s| !s.is_empty()) {
        Some(code) => Some(
            n.series
                .iter()
                .find(|s| s.1 == code)
                .ok_or(Erreur::Introuvable { entite: "série" })?,
        ),
        None => None,
    };
    let serie_id = serie.map(|s| s.0);
    let matieres = sqlx::query!(
        "SELECT m.code, m.libelle FROM matiere m
          WHERE m.deleted_at IS NULL
            AND (m.actif OR EXISTS (SELECT 1 FROM programme p WHERE p.matiere_id = m.id
                                       AND p.annee_scolaire_id = $1 AND p.niveau_id = $2
                                       AND p.deleted_at IS NULL))
          ORDER BY outil_cle_recherche(m.libelle)",
        annee,
        n.id
    )
    .fetch_all(&mut *cx)
    .await?;
    let ici: Vec<&Ligne> = lignes.iter().filter(|l| l.niveau == n.id).collect();
    let propre = |code: &str| {
        ici.iter()
            .find(|l| l.serie == serie_id && l.matiere == code)
    };
    let commune = |code: &str| ici.iter().find(|l| l.serie.is_none() && l.matiere == code);
    let mut feuille: Vec<MatiereFeuille> = matieres
        .iter()
        .map(|m| {
            let l = propre(&m.code);
            let c = commune(&m.code).filter(|_| serie.is_some());
            MatiereFeuille {
                matiere: m.code.clone(),
                libelle: m.libelle.clone(),
                coefficient: l.map(|l| l.coefficient.to_string()).unwrap_or_default(),
                heures: l
                    .filter(|l| l.heures.en_centiemes() > 0)
                    .map(|l| l.heures.to_string())
                    .unwrap_or_default(),
                type_salle: l.and_then(|l| l.type_salle),
                vu: l.map(|l| LigneVue {
                    ligne: l.id.into(),
                    version: l.version,
                }),
                commun: c.map(|c| format!("{} pour toutes les séries", c.coefficient)),
                // La ligne d'une série rend ses enseignants à la ligne commune.
                enseignee: l.filter(|l| !l.classes.is_empty() && c.is_none()).map(|l| {
                    match l.classes.len() {
                        0..=4 => format!("Enseignée en {}", enumerer(&l.classes)),
                        n => format!("Enseignée dans {n} classes"),
                    }
                }),
            }
        })
        .collect();
    // Ce qui est enseigné d'abord ; l'ordre alphabétique est gardé dans chaque groupe.
    feuille.sort_by_key(|m| m.coefficient.is_empty() && m.commun.is_none());

    // Le programme que suivent les classes de cette feuille.
    let retenues: Vec<&&Ligne> = matieres
        .iter()
        .filter_map(|m| propre(&m.code).or_else(|| commune(&m.code)))
        .collect();
    let bulletins = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM bulletin b JOIN classe c ON c.id = b.classe_id
                           WHERE b.annee_scolaire_id = $1 AND c.niveau_id = $2
                             AND ($3::uuid IS NULL OR c.serie_id = $3)
                             AND b.statut = 'valide' AND b.deleted_at IS NULL) AS "oui!""#,
        annee,
        n.id,
        serie_id
    )
    .fetch_one(&mut *cx)
    .await?;
    let mut a_savoir = Vec::new();
    if bulletins {
        a_savoir.push(
            "Des bulletins sont déjà faits : ils gardent leurs coefficients. Un changement compte pour les prochains.".to_owned(),
        );
    }
    match serie {
        Some(s) => a_savoir.push(format!(
            "Remplir seulement ce qui change en {} : le reste suit la feuille de toutes les séries.",
            s.1
        )),
        None if !n.series.is_empty() => a_savoir.push(
            "Cette feuille vaut pour toutes les séries ; chacune peut avoir ses propres coefficients."
                .to_owned(),
        ),
        None => {}
    }
    let titre = match serie {
        Some(s) => format!("{} · {}", n.libelle, s.2),
        None => n.libelle.clone(),
    };
    Ok(FeuilleVue {
        niveau: n.code.clone(),
        serie: serie.map(|s| s.1.clone()),
        titre,
        resume: resume_programme(&retenues),
        niveaux: niveaux
            .iter()
            .map(|x| niveau_choix(x, classes, lignes, x.id == n.id))
            .collect(),
        series: if n.series.is_empty() {
            Vec::new()
        } else {
            std::iter::once(SerieChoix {
                serie: None,
                libelle: "Toutes les séries".into(),
                actif: serie.is_none(),
            })
            .chain(n.series.iter().map(|s| SerieChoix {
                serie: Some(s.1.clone()),
                libelle: s.1.clone(),
                actif: Some(s.0) == serie_id,
            }))
            .collect()
        },
        modeles: if feuille.iter().any(|m| m.vu.is_some()) || serie.is_some() {
            Vec::new()
        } else {
            modeles(niveaux, lignes, n.id)
        },
        lignes: feuille,
        a_savoir,
        types_salle: TYPES_SALLE
            .into_iter()
            .map(|t| TypeSalleChoix {
                type_salle: t,
                libelle: salle_fr(t),
            })
            .collect(),
    })
}

fn resume_programme(lignes: &[&&Ligne]) -> String {
    if lignes.is_empty() {
        return "Pas encore de programme : donner un coefficient aux matières enseignées.".into();
    }
    let total = |f: fn(&Ligne) -> Centiemes| {
        Centiemes::depuis_centiemes(lignes.iter().map(|l| f(l).en_centiemes()).sum())
    };
    let heures = total(|l| l.heures);
    let mut r = format!(
        "{} · coefficients : {} en tout",
        pluriel(lignes.len() as i64, "matière", "matières"),
        total(|l| l.coefficient)
    );
    if heures.en_centiemes() > 0 {
        r.push_str(&format!(" · {heures} h par semaine"));
    }
    r
}

fn niveau_choix(n: &Niveau, classes: &[Classe], lignes: &[Ligne], actif: bool) -> NiveauChoix {
    let siennes: Vec<&Classe> = classes.iter().filter(|c| c.niveau == n.id).collect();
    let matieres: HashSet<&str> = lignes
        .iter()
        .filter(|l| l.niveau == n.id)
        .map(|l| l.matiere.as_str())
        .collect();
    let manque = siennes
        .iter()
        .any(|c| !a_un_programme(lignes, n.id, c.serie));
    NiveauChoix {
        niveau: n.code.clone(),
        libelle: n.libelle.clone(),
        detail: match (matieres.len(), siennes.len()) {
            (0, 0) => "Aucune classe".into(),
            (0, _) => "À remplir".into(),
            _ if manque => "Une série à remplir".into(),
            (m, _) => pluriel(m as i64, "matière", "matières"),
        },
        ton: match (manque, matieres.is_empty()) {
            (true, _) => "attention",
            (false, true) => "neutre",
            (false, false) => "bon",
        },
        actif,
    }
}

fn modeles(niveaux: &[Niveau], lignes: &[Ligne], ici: Uuid) -> Vec<Modele> {
    niveaux
        .iter()
        .filter(|n| n.id != ici)
        .filter_map(|n| {
            let siennes: Vec<ValeurModele> = lignes
                .iter()
                .filter(|l| l.niveau == n.id && l.serie.is_none())
                .map(|l| ValeurModele {
                    matiere: l.matiere.clone(),
                    coefficient: l.coefficient.to_string(),
                    heures: if l.heures.en_centiemes() > 0 {
                        l.heures.to_string()
                    } else {
                        String::new()
                    },
                    type_salle: l.type_salle,
                })
                .collect();
            (!siennes.is_empty()).then(|| Modele {
                libelle: n.libelle.clone(),
                lignes: siennes,
            })
        })
        .collect()
}

// --- Actions : chacune rend l'écran relu --------------------------------------------------

async fn relu(
    pool: &PgPool,
    ctx: &Contexte,
    vue: &VueClasses,
    fait: String,
) -> Result<EcranClasses, Erreur> {
    let mut e = ecran_classes(pool, ctx, vue).await?;
    e.fait = Some(fait);
    Ok(e)
}

fn vue_de(annee: AnneeScolaireId) -> VueClasses {
    VueClasses {
        annee: Some(annee),
        ..VueClasses::default()
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemandeOuvrir {
    pub niveau: String,
    pub serie: Option<String>,
    pub noms: Vec<String>,
}

pub async fn creer(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    d: &DemandeOuvrir,
) -> Result<EcranClasses, Erreur> {
    let demandes: Vec<DemandeClasse> = d
        .noms
        .iter()
        .map(|nom| DemandeClasse {
            niveau: d.niveau.clone(),
            serie: d.serie.clone(),
            nom: nom.clone(),
            salle: None,
            titulaire: None,
        })
        .collect();
    creer_classes(pool, ctx, annee, &demandes).await?;
    let noms: Vec<String> = d
        .noms
        .iter()
        .map(|n| nom_ecrit(n.trim(), &d.niveau))
        .collect();
    let fait = if noms.len() > 1 {
        format!("{} sont ouvertes.", enumerer(&noms))
    } else {
        format!("{} est ouverte.", enumerer(&noms))
    };
    relu(pool, ctx, &vue_de(annee), fait).await
}

/// Ouvre les classes de l'année d'avant qui manquent, avec leur salle.
pub async fn reprendre(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<EcranClasses, Erreur> {
    let avant = {
        let mut cx = pool.acquire().await?;
        droits::de(&mut cx, ctx).await?.exiger("classe.gerer")?;
        classes_d_avant(&mut cx, ctx, annee.0).await?
    };
    let (code, liste) = avant.unwrap_or_default();
    let demandes: Vec<DemandeClasse> = liste
        .into_iter()
        .map(|c| DemandeClasse {
            niveau: c.niveau,
            serie: c.serie,
            nom: c.nom,
            salle: c.salle.map(Into::into),
            titulaire: None,
        })
        .collect();
    // Déjà reprises par quelqu'un d'autre : rien à refaire, l'écran le montre.
    let fait = if demandes.is_empty() {
        "Les classes de l'année d'avant sont déjà là.".into()
    } else {
        creer_classes(pool, ctx, annee, &demandes).await?;
        format!(
            "{} de {code}.",
            pluriel(demandes.len() as i64, "classe reprise", "classes reprises")
        )
    };
    relu(pool, ctx, &vue_de(annee), fait).await
}

pub async fn modifier(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    classe: ClasseId,
    version: i64,
    m: &ModificationClasse,
) -> Result<EcranClasses, Erreur> {
    modifier_classe(pool, ctx, classe, version, m).await?;
    relu(
        pool,
        ctx,
        &vue_de(annee),
        format!("{} est enregistrée.", m.nom.trim()),
    )
    .await
}

pub async fn retirer(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    classe: ClasseId,
    version: i64,
) -> Result<EcranClasses, Erreur> {
    retirer_classe(pool, ctx, classe, version).await?;
    relu(pool, ctx, &vue_de(annee), "Classe retirée.".into()).await
}

pub async fn enregistrer(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    d: &FeuilleProgramme,
) -> Result<EcranClasses, Erreur> {
    let f = enregistrer_programme(pool, ctx, annee, d).await?;
    let mut quoi = Vec::new();
    for (n, un, plusieurs) in [
        (f.ajoutees, "matière ajoutée", "matières ajoutées"),
        (f.modifiees, "matière modifiée", "matières modifiées"),
        (f.retirees, "matière retirée", "matières retirées"),
    ] {
        if n > 0 {
            quoi.push(pluriel(n as i64, un, plusieurs));
        }
    }
    let vue = VueClasses {
        annee: Some(annee),
        onglet: Some(Onglet::Programme),
        niveau: Some(d.niveau.clone()),
        serie: d.serie.clone(),
    };
    let mut e = relu(pool, ctx, &vue, String::new()).await?;
    let titre = e.feuille.as_ref().map_or("", |f| f.titre.as_str());
    e.fait = Some(if quoi.is_empty() {
        format!("{titre} : rien n'a changé.")
    } else {
        format!("{titre} : {}.", enumerer(&quoi))
    });
    Ok(e)
}
