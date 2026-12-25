//! « Répartir dans les classes » (B8, D-066) : l'inscription et la répartition sont deux étapes
//! (D96, D97). L'écran montre, niveau par niveau, les élèves qui attendent une classe et les
//! classes ; le moteur propose une répartition selon les critères choisis (D-019, une
//! proposition n'écrit rien), décrit l'effet de chaque ajustement, puis la direction confirme.

use std::collections::BTreeMap;

use domaine::enums::Sexe;
use domaine::id::{AnneeScolaireId, ClasseId, InscriptionId};
use domaine::repartition::Critere;
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use super::liste::age;
use super::nom_affiche;
use crate::Erreur;
use crate::acces::droits;
use crate::accueil::{annee_de_travail, nombre};
use crate::annee::{niveau, serie};
use crate::contexte::Contexte;
use crate::scolarite::repartition::{DemandeProposition, placer_plusieurs, proposer_repartition};

fn eleves(n: i64) -> String {
    format!("{} {}", nombre(n), if n > 1 { "élèves" } else { "élève" })
}

/// Une classe d'un niveau, telle qu'elle est.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ClasseDuNiveau {
    pub classe: ClasseId,
    pub nom: String,
    /// « 3 élèves · 3 F, 0 G ».
    pub detail: String,
    /// « Salle de 40 places », s'il y a une salle avec une capacité.
    pub salle: Option<String>,
    pub pleine: bool,
}

/// Un niveau (et sa série) de l'année de travail.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NiveauARepartir {
    pub niveau: String,
    pub serie: Option<String>,
    /// « CM2 », « 11e année · Sciences expérimentales ».
    pub libelle: String,
    pub attente: i64,
    /// « 4 à placer » ou « tous placés ».
    pub detail: String,
    /// D146 : les élèves sans contact principal ne sont pas proposés.
    pub sans_contact: Option<String>,
    pub classes: Vec<ClasseDuNiveau>,
}

/// Un critère que la direction peut cocher, dans l'ordre de priorité qu'elle choisit (D-019).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CritereAChoisir {
    pub code: &'static str,
    pub libelle: &'static str,
    pub aide: &'static str,
    /// Le critère opposé : cocher l'un décoche l'autre.
    pub contraire: Option<&'static str>,
    /// Coché d'office (repris de la référence : l'équilibre filles-garçons).
    pub propose: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TableauRepartition {
    pub titre: String,
    /// « 4 élèves attendent une classe. » ou « Tous les inscrits ont une classe. ».
    pub resume: String,
    pub niveaux: Vec<NiveauARepartir>,
    pub criteres: Vec<CritereAChoisir>,
    /// « Les classes les moins remplies d'abord ; l'ordre alphabétique départage en dernier. »
    pub regle: String,
    pub bloque: Option<String>,
}

fn criteres() -> Vec<CritereAChoisir> {
    use Critere as C;
    let c = |k: C, libelle, aide, contraire: Option<C>| CritereAChoisir {
        code: k.as_str(),
        libelle,
        aide,
        contraire: contraire.map(C::as_str),
        propose: k == C::FillesGarcons,
    };
    vec![
        c(
            C::FillesGarcons,
            "Filles et garçons équilibrés",
            "Autant de filles que de garçons dans chaque classe.",
            None,
        ),
        c(
            C::Redoublants,
            "Redoublants répartis",
            "Les redoublants ne se retrouvent pas tous dans la même classe.",
            None,
        ),
        c(
            C::AgeMelanger,
            "Âges mélangés",
            "Les années de naissance se partagent entre les classes.",
            Some(C::AgeRegrouper),
        ),
        c(
            C::AgeRegrouper,
            "Même âge ensemble",
            "Les élèves nés la même année dans la même classe.",
            Some(C::AgeMelanger),
        ),
        c(
            C::AncienneClasseMelanger,
            "Anciens camarades répartis",
            "Les élèves d'une même classe de l'an passé se partagent.",
            Some(C::AncienneClasseGarder),
        ),
        c(
            C::AncienneClasseGarder,
            "Anciens camarades ensemble",
            "Les élèves d'une même classe de l'an passé restent ensemble.",
            Some(C::AncienneClasseMelanger),
        ),
        c(
            C::FratrieSeparer,
            "Frères et sœurs séparés",
            "Un tuteur en commun : des classes différentes.",
            Some(C::FratrieRegrouper),
        ),
        c(
            C::FratrieRegrouper,
            "Frères et sœurs ensemble",
            "Un tuteur en commun : la même classe.",
            Some(C::FratrieSeparer),
        ),
        c(
            C::NiveauMelanger,
            "Forts et faibles mélangés",
            "D'après la moyenne de l'an passé.",
            Some(C::NiveauRegrouper),
        ),
        c(
            C::NiveauRegrouper,
            "Classes de niveau",
            "Les élèves d'un même groupe de niveau ensemble.",
            Some(C::NiveauMelanger),
        ),
    ]
}

struct ClasseLue {
    id: Uuid,
    nom: String,
    niveau_id: Uuid,
    serie_id: Option<Uuid>,
    filles: i64,
    garcons: i64,
    capacite: Option<i16>,
}

async fn classes_de(
    cx: &mut PgConnection,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<ClasseLue>, Erreur> {
    Ok(sqlx::query_as!(
        ClasseLue,
        r#"SELECT c.id, c.nom, c.niveau_id, c.serie_id AS "serie_id?", s.capacite AS "capacite?",
                  count(i.id) FILTER (WHERE e.sexe = 'F') AS "filles!",
                  count(i.id) FILTER (WHERE e.sexe = 'M') AS "garcons!"
             FROM classe c
             LEFT JOIN salle s ON s.id = c.salle_id
             LEFT JOIN inscription i ON i.classe_id = c.id AND i.statut = 'inscrit'
                                    AND i.deleted_at IS NULL
             LEFT JOIN eleve e ON e.id = i.eleve_id
            WHERE c.ecole_id = $1 AND c.annee_scolaire_id = $2 AND c.deleted_at IS NULL
            GROUP BY c.id, c.nom, c.niveau_id, c.serie_id, s.capacite
            ORDER BY lower(c.nom), c.id"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?)
}

fn detail_classe(filles: i64, garcons: i64) -> String {
    format!(
        "{} · {} F, {} G",
        eleves(filles + garcons),
        nombre(filles),
        nombre(garcons)
    )
}

fn salle(capacite: Option<i16>) -> Option<String> {
    capacite.map(|c| format!("Salle de {} places", nombre(i64::from(c))))
}

/// Le tableau de la répartition de l'année de travail. `repartition.gerer`.
pub async fn tableau(pool: &PgPool, ctx: &Contexte) -> Result<TableauRepartition, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx)
        .await?
        .exiger("repartition.gerer")?;
    let regle =
        "Les classes les moins remplies d'abord ; l'ordre alphabétique départage en dernier."
            .to_owned();
    let Some((annee, libelle, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        return Ok(TableauRepartition {
            titre: "Répartir dans les classes".into(),
            resume: String::new(),
            niveaux: Vec::new(),
            criteres: criteres(),
            regle,
            bloque: Some("Ouvrir l'année scolaire avant de répartir les élèves.".into()),
        });
    };
    let groupes = sqlx::query!(
        r#"SELECT n.id, n.code, n.libelle, s.id AS "serie_id?", s.code AS "serie?",
                  s.libelle AS "serie_libelle?",
                  count(*) FILTER (WHERE i.classe_id IS NULL) AS "attente!",
                  count(*) FILTER (WHERE i.classe_id IS NULL AND NOT EXISTS (
                      SELECT 1 FROM tutelle t WHERE t.inscription_id = i.id
                         AND t.contact_principal AND t.deleted_at IS NULL)) AS "sans_contact!"
             FROM inscription i
             JOIN niveau n ON n.id = i.niveau_id
             JOIN cycle cy ON cy.id = n.cycle_id
             LEFT JOIN serie s ON s.id = i.serie_id
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL
            GROUP BY n.id, n.code, n.libelle, s.id, s.code, s.libelle, cy.ordre, n.ordre
            ORDER BY cy.ordre, n.ordre, s.code"#,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(&mut *cx)
    .await?;
    let classes = classes_de(&mut cx, ctx, annee).await?;
    let attente: i64 = groupes.iter().map(|g| g.attente).sum();
    let niveaux = groupes
        .into_iter()
        .map(|g| {
            let classes: Vec<ClasseDuNiveau> = classes
                .iter()
                .filter(|c| c.niveau_id == g.id && c.serie_id == g.serie_id)
                .map(|c| ClasseDuNiveau {
                    classe: ClasseId(c.id),
                    nom: c.nom.clone(),
                    detail: detail_classe(c.filles, c.garcons),
                    salle: salle(c.capacite),
                    pleine: c
                        .capacite
                        .is_some_and(|m| c.filles + c.garcons >= i64::from(m)),
                })
                .collect();
            NiveauARepartir {
                libelle: match &g.serie_libelle {
                    Some(s) => format!("{} · {s}", g.libelle),
                    None => g.libelle,
                },
                niveau: g.code,
                serie: g.serie,
                attente: g.attente,
                detail: match (g.attente, classes.is_empty()) {
                    (0, _) => "tous placés".into(),
                    (_, true) => format!("{} à placer · aucune classe", nombre(g.attente)),
                    (n, false) => format!("{} à placer", nombre(n)),
                },
                sans_contact: (g.sans_contact > 0).then(|| {
                    format!(
                        "{} sans contact principal : le désigner sur la fiche avant de placer.",
                        eleves(g.sans_contact)
                    )
                }),
                classes,
            }
        })
        .collect();
    Ok(TableauRepartition {
        titre: format!("Répartir dans les classes · {libelle}"),
        resume: match attente {
            0 => "Tous les inscrits ont une classe.".into(),
            1 => "1 élève attend une classe.".into(),
            n => format!("{} élèves attendent une classe.", nombre(n)),
        },
        niveaux,
        criteres: criteres(),
        regle,
        bloque: None,
    })
}

// --- L'aperçu : proposer, puis décrire chaque ajustement ---------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandeApercu {
    pub niveau: String,
    pub serie: Option<String>,
    /// Par ordre de priorité.
    #[serde(default)]
    pub criteres: Vec<Critere>,
    pub effectif_max: Option<usize>,
    /// Vide : le moteur propose. Donné : le moteur décrit ces choix (ajustés à la main).
    pub affectations: Option<Vec<(InscriptionId, Option<ClasseId>)>>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LigneProposee {
    pub inscription: InscriptionId,
    pub nom_affiche: String,
    /// « Fille · 11 ans · redouble ».
    pub detail: String,
    /// Vide : sans classe pour l'instant.
    pub classe: Option<ClasseId>,
    /// Pourquoi le moteur ne l'a pas placé, s'il ne l'a pas fait.
    pub raison: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ClasseApercu {
    pub classe: ClasseId,
    pub nom: String,
    /// « Aujourd'hui : 3 élèves ».
    pub avant: String,
    /// « Après : 5 élèves · 4 F, 1 G ».
    pub apres: String,
    /// « +2 ».
    pub ajout: String,
    /// D97 : signalé, jamais refusé.
    pub depasse: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Apercu {
    pub resume: String,
    pub lignes: Vec<LigneProposee>,
    pub classes: Vec<ClasseApercu>,
    /// « BAH Fatou : pas de contact principal… ».
    pub a_part: Vec<String>,
    /// Le nombre d'élèves qui seront placés en confirmant.
    pub a_placer: usize,
}

fn raison(code: &str) -> String {
    match code {
        "PLUS_DE_PLACE" => "Plus de place : les classes ont atteint l'effectif maximum.",
        "SEPARATION_IMPOSSIBLE" => {
            "Aucune classe possible sans le rapprocher d'un élève à séparer."
        }
        "CHOIX_CONTRADICTOIRES" => "Des choix imposés se contredisent.",
        "CONTACT_PRINCIPAL_MANQUANT" => {
            "Pas de contact principal : le désigner sur sa fiche avant de placer."
        }
        _ => "Non placé.",
    }
    .to_owned()
}

/// Propose une répartition des élèves sans classe d'un niveau (D-019), ou décrit celle que la
/// direction a ajustée. N'écrit rien. `repartition.gerer`.
pub async fn apercu(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeApercu,
    le: Date,
) -> Result<Apercu, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx)
        .await?
        .exiger("repartition.gerer")?;
    let Some((annee, _, _)) = annee_de_travail(&mut cx, ctx.ecole_id).await? else {
        return Err(Erreur::metier(
            "ANNEE_A_OUVRIR",
            "Ouvrir l'année scolaire avant de répartir les élèves.",
        ));
    };
    let niv = niveau(&mut cx, &d.niveau).await?;
    let serie_id = serie(&mut cx, niv.id, d.serie.as_deref(), true).await?;
    let attente = sqlx::query!(
        r#"SELECT i.id, e.nom, e.prenom, e.sexe, e.date_naissance, i.redoublant,
                  EXISTS (SELECT 1 FROM tutelle t WHERE t.inscription_id = i.id
                             AND t.contact_principal AND t.deleted_at IS NULL) AS "contact!"
             FROM inscription i JOIN eleve e ON e.id = i.eleve_id
            WHERE i.ecole_id = $1 AND i.annee_scolaire_id = $2 AND i.niveau_id = $3
              AND i.serie_id IS NOT DISTINCT FROM $4 AND i.statut = 'inscrit'
              AND i.classe_id IS NULL AND i.deleted_at IS NULL
            ORDER BY e.nom_recherche, e.prenom, i.id"#,
        ctx.ecole_id.0,
        annee.0,
        niv.id,
        serie_id
    )
    .fetch_all(&mut *cx)
    .await?;
    let classes: Vec<ClasseLue> = classes_de(&mut cx, ctx, annee)
        .await?
        .into_iter()
        .filter(|c| c.niveau_id == niv.id && c.serie_id == serie_id)
        .collect();
    drop(cx);

    // Le choix de chaque élève : celui de la direction, ou la proposition du moteur.
    let mut choix: BTreeMap<Uuid, Option<Uuid>> = BTreeMap::new();
    let mut raisons: BTreeMap<Uuid, String> = BTreeMap::new();
    match &d.affectations {
        Some(a) => {
            for (i, c) in a {
                if classes.iter().any(|k| Some(k.id) == c.map(|c| c.0)) || c.is_none() {
                    choix.insert(i.0, c.map(|c| c.0));
                }
            }
        }
        None if !classes.is_empty() => {
            let p = proposer_repartition(
                pool,
                ctx,
                &DemandeProposition {
                    annee,
                    niveau: d.niveau.clone(),
                    serie: d.serie.clone(),
                    classes: Vec::new(),
                    criteres: d.criteres.clone(),
                    contraintes: Vec::new(),
                    effectif_max: d.effectif_max,
                },
            )
            .await?;
            for (i, c) in p.affectations {
                choix.insert(i.0, Some(c.0));
            }
            for n in p.non_places {
                raisons.insert(n.inscription.0, raison(n.code));
            }
        }
        None => {}
    }

    let mut lignes = Vec::new();
    let mut a_part = Vec::new();
    let mut ajouts: BTreeMap<Uuid, (i64, i64)> = BTreeMap::new();
    for e in attente {
        let nom = nom_affiche(&e.nom, &e.prenom, None);
        if !e.contact {
            a_part.push(format!("{nom} : {}", raison("CONTACT_PRINCIPAL_MANQUANT")));
            continue;
        }
        let fille = e.sexe == Sexe::Feminin.as_str();
        let mut detail = vec![if fille { "Fille" } else { "Garçon" }.to_owned()];
        if let Some(n) = e.date_naissance {
            detail.push(format!("{} ans", age(n, le)));
        }
        if e.redoublant {
            detail.push(if fille { "redoublante" } else { "redoublant" }.into());
        }
        let classe = choix.get(&e.id).copied().flatten();
        if let Some(c) = classe {
            let a = ajouts.entry(c).or_default();
            if fille {
                a.0 += 1;
            } else {
                a.1 += 1;
            }
        }
        lignes.push(LigneProposee {
            inscription: e.id.into(),
            nom_affiche: nom,
            detail: detail.join(" · "),
            classe: classe.map(ClasseId),
            raison: if classe.is_none() {
                raisons.remove(&e.id)
            } else {
                None
            },
        });
    }
    let a_placer = lignes.iter().filter(|l| l.classe.is_some()).count();
    let classes_apercu: Vec<ClasseApercu> = classes
        .iter()
        .map(|c| {
            let (f, g) = ajouts.get(&c.id).copied().unwrap_or_default();
            let total = c.filles + c.garcons + f + g;
            ClasseApercu {
                classe: ClasseId(c.id),
                nom: c.nom.clone(),
                avant: format!("Aujourd'hui : {}", eleves(c.filles + c.garcons)),
                apres: format!("Après : {}", detail_classe(c.filles + f, c.garcons + g)),
                ajout: format!("+{}", nombre(f + g)),
                depasse: c.capacite.filter(|m| total > i64::from(*m)).map(|m| {
                    format!(
                        "Plus d'élèves que de places ({}) : c'est permis, à surveiller.",
                        nombre(i64::from(m))
                    )
                }),
            }
        })
        .collect();
    let utilisees = classes_apercu.iter().filter(|c| c.ajout != "+0").count();
    let resume = if lignes.is_empty() && a_part.is_empty() {
        "Aucun élève n'attend de classe à ce niveau.".into()
    } else if classes.is_empty() {
        "Aucune classe à ce niveau : créer les classes d'abord.".into()
    } else {
        format!(
            "{} dans {} : ajuster si besoin, puis confirmer.",
            match a_placer {
                0 => "Aucun élève placé".to_owned(),
                1 => "1 élève placé".to_owned(),
                n => format!("{} élèves placés", nombre(n as i64)),
            },
            match utilisees {
                0 | 1 => format!("{} classe", utilisees),
                n => format!("{n} classes"),
            }
        )
    };
    Ok(Apercu {
        resume,
        lignes,
        classes: classes_apercu,
        a_part,
        a_placer,
    })
}

// --- Confirmer ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RepartitionFaite {
    /// « 4 élèves placés. ».
    pub titre: String,
    /// « CM2 A : 2 élèves de plus ».
    pub details: Vec<String>,
    /// « BAH Fatou : Cette classe est d'un autre niveau que l'élève. ».
    pub refus: Vec<String>,
    /// Salle trop petite : signalé, pas refusé (D97).
    pub avertissements: Vec<String>,
}

/// Place les élèves comme la direction l'a confirmé (succès partiel : chaque refus est dit).
/// `repartition.gerer`.
pub async fn confirmer(
    pool: &PgPool,
    ctx: &Contexte,
    affectations: &[(InscriptionId, ClasseId)],
) -> Result<RepartitionFaite, Erreur> {
    let bilan = placer_plusieurs(pool, ctx, affectations).await?;
    let ids: Vec<Uuid> = affectations.iter().map(|(i, _)| i.0).collect();
    let lus = sqlx::query!(
        r#"SELECT i.id, e.nom, e.prenom, i.suffixe_homonyme, c.nom AS "classe?"
             FROM inscription i JOIN eleve e ON e.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
            WHERE i.ecole_id = $1 AND i.id = ANY($2)"#,
        ctx.ecole_id.0,
        &ids
    )
    .fetch_all(pool)
    .await?;
    let nom_de = |i: InscriptionId| {
        lus.iter()
            .find(|l| l.id == i.0)
            .map(|l| nom_affiche(&l.nom, &l.prenom, l.suffixe_homonyme))
            .unwrap_or_default()
    };
    let mut par_classe: BTreeMap<String, i64> = BTreeMap::new();
    for p in &bilan.places {
        if let Some(c) = lus
            .iter()
            .find(|l| l.id == p.0)
            .and_then(|l| l.classe.clone())
        {
            *par_classe.entry(c).or_default() += 1;
        }
    }
    let n = bilan.places.len() as i64;
    Ok(RepartitionFaite {
        titre: match n {
            0 => "Aucun élève placé.".into(),
            1 => "1 élève placé.".into(),
            n => format!("{} élèves placés.", nombre(n)),
        },
        details: par_classe
            .into_iter()
            .map(|(c, k)| format!("{c} : {} de plus", eleves(k)))
            .collect(),
        refus: bilan
            .refus
            .iter()
            .map(|r| format!("{} : {}", nom_de(r.inscription), r.message))
            .collect(),
        avertissements: bilan
            .avertissements
            .into_iter()
            .map(|a| a.message)
            .collect(),
    })
}
