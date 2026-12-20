//! Lectures de la structure de l'école. Filtrées sur l'école du contexte ; `ecole_id`
//! n'apparaît dans aucune réponse.

use domaine::enums::{Sexe, TypeSalle};
use domaine::id::{EnseignantId, SalleId};
use sqlx::PgPool;
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;

fn valeur<T: std::str::FromStr>(texte: &str) -> Result<T, Erreur>
where
    T::Err: std::error::Error + Send + Sync + 'static,
{
    texte.parse().map_err(Erreur::technique)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SalleVue {
    pub id: SalleId,
    pub nom: String,
    pub capacite: Option<i16>,
    pub type_salle: TypeSalle,
    pub partageable: bool,
    /// À renvoyer avec une modification (verrou optimiste).
    pub version: i64,
}

/// Les salles de l'école, par nom.
pub async fn salles(pool: &PgPool, ctx: &Contexte) -> Result<Vec<SalleVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger("classe.gerer")?;
    let lignes: Vec<(Uuid, String, Option<i16>, String, bool, i64)> = sqlx::query!(
        "SELECT id, nom, capacite, type, partageable, version FROM salle
          WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY lower(nom)",
        ctx.ecole_id.0
    )
    .map(|r| (r.id, r.nom, r.capacite, r.r#type, r.partageable, r.version))
    .fetch_all(&mut *cx)
    .await?;
    lignes
        .into_iter()
        .map(|(id, nom, capacite, type_salle, partageable, version)| {
            Ok(SalleVue {
                id: SalleId(id),
                nom,
                capacite,
                type_salle: valeur(&type_salle)?,
                partageable,
                version,
            })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EnseignantVue {
    pub id: EnseignantId,
    pub nom: String,
    pub prenom: String,
    pub matricule: Option<String>,
    pub sexe: Option<Sexe>,
    pub telephone: Option<String>,
    pub actif: bool,
    pub a_un_compte: bool,
    pub version: i64,
}

/// Les enseignants de l'école, anciens compris, par nom puis prénom.
pub async fn enseignants(pool: &PgPool, ctx: &Contexte) -> Result<Vec<EnseignantVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger("enseignant.gerer")?;
    #[allow(clippy::type_complexity)]
    let lignes: Vec<(Uuid, String, String, Option<String>, Option<String>, Option<String>, bool, bool, i64)> = sqlx::query!("SELECT id, nom, prenom, matricule, sexe, telephone, actif, utilisateur_id IS NOT NULL AS \"a_un_compte!\", version
           FROM enseignant WHERE ecole_id = $1 AND deleted_at IS NULL
          ORDER BY lower(nom), lower(prenom)", ctx.ecole_id.0).map(|r| (r.id, r.nom, r.prenom, r.matricule, r.sexe, r.telephone, r.actif, r.a_un_compte, r.version))
    .fetch_all(&mut *cx)
    .await?;
    lignes
        .into_iter()
        .map(
            |(id, nom, prenom, matricule, sexe, telephone, actif, a_un_compte, version)| {
                Ok(EnseignantVue {
                    id: EnseignantId(id),
                    nom,
                    prenom,
                    matricule,
                    sexe: sexe.as_deref().map(valeur).transpose()?,
                    telephone,
                    actif,
                    a_un_compte,
                    version,
                })
            },
        )
        .collect()
}
