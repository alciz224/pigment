//! Réinscription guidée par les décisions de fin d'année (D34, D25 ; SERVICES.md « Sous-étape
//! E3 »). Chaque réinscription passe par `inscrire` (élève connu : même matricule, tutelles
//! reconduites), dans sa propre transaction : une ligne refusée n'empêche pas les autres.

use std::collections::BTreeSet;

use domaine::enums::DecisionFinAnnee;
use domaine::id::{AnneeScolaireId, EleveId, InscriptionId};
use sqlx::PgPool;
use uuid::Uuid;

use super::eleves::{DemandeInscription, EleveAInscrire, Inscrit, inscrire};
use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;

/// Un élève de l'année précédente et ce que sa décision propose.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Reinscription {
    /// L'inscription de l'année précédente.
    pub inscription: InscriptionId,
    pub eleve: EleveId,
    pub nom: String,
    pub prenom: String,
    pub classe: Option<String>,
    pub decision: Option<DecisionFinAnnee>,
    /// Niveau et série proposés (codes) : ceux de la décision.
    pub niveau: Option<String>,
    pub serie: Option<String>,
    pub redoublant: bool,
    pub deja_reinscrit: bool,
    /// D143 : la dette d'une année précédente bloque sa réinscription (message), si l'école
    /// l'a décidé. Calculé seulement pour qui n'est pas encore réinscrit.
    pub blocage: Option<String>,
}

struct Ligne {
    r: Reinscription,
}

/// L'année d'avant, par ses dates.
async fn precedente(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Option<Uuid>, Erreur> {
    let a = sqlx::query!(
        "SELECT annee_id, date_debut FROM annee_scolaire WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
        annee.0,
        ctx.ecole_id.0
    )
    .fetch_optional(pool)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "année scolaire",
    })?;
    Ok(sqlx::query_scalar!(
        "SELECT id FROM annee_scolaire WHERE ecole_id = $1 AND date_fin < $2 AND deleted_at IS NULL
          ORDER BY date_fin DESC LIMIT 1",
        ctx.ecole_id.0,
        a.date_debut
    )
    .fetch_optional(pool)
    .await?)
}

async fn lignes(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<Ligne>, Erreur> {
    let Some(avant) = precedente(pool, ctx, annee).await? else {
        return Ok(Vec::new());
    };
    let rows = sqlx::query!(
        r#"SELECT i.id, i.eleve_id, el.nom, el.prenom, c.nom AS "classe?", d.decision AS "decision?",
                  n.code AS "niveau?", s.code AS "serie?",
                  EXISTS (SELECT 1 FROM inscription x
                           WHERE x.annee_scolaire_id = $3 AND x.eleve_id = i.eleve_id
                             AND x.deleted_at IS NULL) AS "deja!"
             FROM inscription i
             JOIN eleve el ON el.id = i.eleve_id
             LEFT JOIN classe c ON c.id = i.classe_id
             LEFT JOIN decision_fin_annee d ON d.inscription_id = i.id AND d.deleted_at IS NULL
             LEFT JOIN niveau n ON n.id = d.niveau_suivant_id
             LEFT JOIN serie s ON s.id = d.serie_suivante_id
            WHERE i.annee_scolaire_id = $1 AND i.ecole_id = $2 AND i.statut = 'inscrit'
              AND i.deleted_at IS NULL
            ORDER BY c.nom, el.nom_recherche, el.prenom, i.id"#,
        avant,
        ctx.ecole_id.0,
        annee.0
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|r| {
            let decision: Option<DecisionFinAnnee> = r.decision.map(|d| d.parse()).transpose()?;
            Ok(Ligne {
                r: Reinscription {
                    inscription: r.id.into(),
                    eleve: r.eleve_id.into(),
                    nom: r.nom,
                    prenom: r.prenom,
                    classe: r.classe,
                    redoublant: decision == Some(DecisionFinAnnee::Redouble),
                    decision,
                    niveau: r.niveau,
                    serie: r.serie,
                    deja_reinscrit: r.deja,
                    blocage: None,
                },
            })
        })
        .collect()
}

/// Les élèves inscrits en fin d'année précédente dans l'école, avec leur décision.
pub async fn proposer_reinscriptions(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
) -> Result<Vec<Reinscription>, Erreur> {
    let mut tx = pool.begin().await?;
    droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
    tx.commit().await?;
    let mut v: Vec<Reinscription> = lignes(pool, ctx, annee)
        .await?
        .into_iter()
        .map(|l| l.r)
        .collect();
    let mut cx = pool.acquire().await?;
    for r in v.iter_mut().filter(|r| !r.deja_reinscrit) {
        r.blocage =
            crate::finances::impayes::reinscription_bloquee(&mut cx, ctx, r.eleve.0, annee.0)
                .await?;
    }
    Ok(v)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RefusReinscription {
    pub inscription: InscriptionId,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct BilanReinscription {
    /// (inscription précédente, nouvelle inscription)
    pub reinscrits: Vec<(InscriptionId, Inscrit)>,
    pub refus: Vec<RefusReinscription>,
}

fn refus(inscription: InscriptionId, code: &str, message: &str) -> RefusReinscription {
    RefusReinscription {
        inscription,
        code: code.to_owned(),
        message: message.to_owned(),
    }
}

/// Réinscrit dans `annee` les élèves des inscriptions précédentes données, au niveau de leur
/// décision. **Succès partiel.**
pub async fn reinscrire(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    precedentes: &[InscriptionId],
) -> Result<BilanReinscription, Erreur> {
    let mut tx = pool.begin().await?;
    crate::base::operation_de_masse(&mut tx).await?;
    droits::de(&mut tx, ctx).await?.exiger("eleve.gerer")?;
    tx.commit().await?;
    let toutes = lignes(pool, ctx, annee).await?;
    let mut bilan = BilanReinscription::default();
    let mut vues = BTreeSet::new();
    for p in precedentes {
        if !vues.insert(p.0) {
            bilan.refus.push(refus(
                *p,
                "DEMANDE_EN_DOUBLE",
                "Cet élève figure deux fois dans la demande.",
            ));
            continue;
        }
        let Some(l) = toutes.iter().find(|l| l.r.inscription == *p) else {
            bilan.refus.push(refus(
                *p,
                "INTROUVABLE",
                "Cet élève n'était pas inscrit dans l'école en fin d'année précédente.",
            ));
            continue;
        };
        let niveau = match (l.r.decision, &l.r.niveau) {
            (None, _) => {
                bilan.refus.push(refus(
                    *p,
                    "SANS_DECISION",
                    "Cet élève n'a pas de décision de fin d'année.",
                ));
                continue;
            }
            (Some(DecisionFinAnnee::EnAttenteExamen), _) => {
                bilan.refus.push(refus(
                    *p,
                    "EN_ATTENTE_EXAMEN",
                    "Cet élève attend le résultat de son examen : trancher sa décision d'abord.",
                ));
                continue;
            }
            (Some(_), None) => {
                bilan.refus.push(refus(
                    *p,
                    "FIN_DE_SCOLARITE",
                    "Cet élève a fini sa scolarité dans l'école.",
                ));
                continue;
            }
            (Some(_), Some(n)) => n.clone(),
        };
        let demande = DemandeInscription {
            annee,
            eleve: EleveAInscrire::Connu(l.r.eleve),
            niveau,
            serie: l.r.serie.clone(),
            date_entree: None,
            redoublant: l.r.redoublant,
        };
        match inscrire(pool, ctx, &demande).await {
            Ok(i) => bilan.reinscrits.push((*p, i)),
            Err(e @ (Erreur::Technique { .. } | Erreur::Interdit { .. })) => return Err(e),
            Err(e) => bilan
                .refus
                .push(refus(*p, e.code(), &e.message_utilisateur())),
        }
    }
    Ok(bilan)
}
