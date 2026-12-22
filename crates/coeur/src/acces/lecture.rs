//! Lectures de l'accès : personnel de l'école, appareils. Filtrées sur l'école du contexte.

use domaine::enums::TypeAppareil;
use domaine::id::{AppareilId, UtilisateurId};
use sqlx::PgPool;
use uuid::Uuid;

use super::droits;
use crate::Erreur;
use crate::contexte::Contexte;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MembreVue {
    pub utilisateur_id: UtilisateurId,
    pub nom: String,
    pub prenom: String,
    pub identifiant: String,
    pub compte_actif: bool,
    /// Le compte attend encore son activation (code d'activation remis, pas de mot de passe).
    pub a_activer: bool,
    /// Rôles nationaux et fonctions de l'école actifs, triés.
    pub roles: Vec<String>,
    pub fonctions: Vec<String>,
}

/// Les comptes qui ont au moins une affectation active dans l'école, par nom puis prénom.
pub async fn personnel(pool: &PgPool, ctx: &Contexte) -> Result<Vec<MembreVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx)
        .await?
        .exiger("utilisateur.affecter")?;
    #[allow(clippy::type_complexity)]
    let lignes: Vec<(Uuid, String, String, String, bool, bool, Vec<String>, Vec<String>)> = sqlx::query!("SELECT u.id, u.nom, u.prenom, u.identifiant::text AS \"identifiant!\", u.actif, u.mot_de_passe_hash IS NULL AS \"a_activer!\",
                coalesce(array_agg(DISTINCT r.code ORDER BY r.code) FILTER (WHERE r.code IS NOT NULL), '{}') AS \"roles!\",
                coalesce(array_agg(DISTINCT f.code ORDER BY f.code) FILTER (WHERE f.code IS NOT NULL), '{}') AS \"fonctions!\"
           FROM affectation a
           JOIN utilisateur u ON u.id = a.utilisateur_id AND u.deleted_at IS NULL
           LEFT JOIN role r ON r.id = a.role_id
           LEFT JOIN fonction f ON f.id = a.fonction_id AND f.actif AND f.deleted_at IS NULL
          WHERE a.ecole_id = $1 AND a.actif AND a.deleted_at IS NULL
            AND a.date_debut <= current_date AND (a.date_fin IS NULL OR a.date_fin > current_date)
          GROUP BY u.id
          ORDER BY lower(u.nom), lower(u.prenom), u.id", ctx.ecole_id.0).map(|r| (r.id, r.nom, r.prenom, r.identifiant, r.actif, r.a_activer, r.roles, r.fonctions))
    .fetch_all(&mut *cx)
    .await?;
    Ok(lignes
        .into_iter()
        .map(
            |(id, nom, prenom, identifiant, compte_actif, a_activer, roles, fonctions)| MembreVue {
                utilisateur_id: UtilisateurId(id),
                nom,
                prenom,
                identifiant,
                compte_actif,
                a_activer,
                roles,
                fonctions,
            },
        )
        .collect())
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AppareilVue {
    pub id: AppareilId,
    pub nom: String,
    pub code: String,
    pub type_appareil: TypeAppareil,
    /// Faux = révoqué.
    pub actif: bool,
}

/// Les appareils de l'école, révoqués compris, par code.
pub async fn appareils(pool: &PgPool, ctx: &Contexte) -> Result<Vec<AppareilVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    droits::de(&mut cx, ctx).await?.exiger("appareil.gerer")?;
    let lignes: Vec<(Uuid, String, String, String, bool)> = sqlx::query!("SELECT id, nom, code, type, actif FROM appareil WHERE ecole_id = $1 AND deleted_at IS NULL ORDER BY code", ctx.ecole_id.0).map(|r| (r.id, r.nom, r.code, r.r#type, r.actif))
    .fetch_all(&mut *cx)
    .await?;
    lignes
        .into_iter()
        .map(|(id, nom, code, genre, actif)| {
            Ok(AppareilVue {
                id: AppareilId(id),
                nom,
                code,
                type_appareil: genre.parse().map_err(Erreur::technique)?,
                actif,
            })
        })
        .collect()
}

/// **[AMÉLIORATION]** (D-041) Qui est connecté et ce qu'il peut faire : l'application du
/// bureau montre ou cache ses écrans d'après ces permissions (la vérification reste celle de
/// chaque service).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Moi {
    pub utilisateur_id: UtilisateurId,
    pub nom: String,
    pub prenom: String,
    pub identifiant: String,
    pub ecole: String,
    pub appareil: AppareilId,
    pub permissions: Vec<String>,
}

pub async fn moi(pool: &PgPool, ctx: &Contexte) -> Result<Moi, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let l = sqlx::query!(
        "SELECT u.nom, u.prenom, u.identifiant, e.nom AS ecole
           FROM utilisateur u, ecole e WHERE u.id = $1 AND e.id = $2",
        ctx.utilisateur_id.0,
        ctx.ecole_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    Ok(Moi {
        utilisateur_id: ctx.utilisateur_id,
        nom: l.nom,
        prenom: l.prenom,
        identifiant: l.identifiant,
        ecole: l.ecole,
        appareil: ctx.appareil_id,
        permissions: d.permissions().into_iter().collect(),
    })
}
