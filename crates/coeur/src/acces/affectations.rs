//! Affectations et ajustements de permissions (SERVICES.md, tranche 6a ; D47, D81, D145).

use domaine::droits::{Cible, peut_affecter, peut_ajuster};
use domaine::id::{AffectationId, UtilisateurId};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::droits;
use super::trace::{Action, TableTracee, photo, tracer};
use crate::Erreur;
use crate::contexte::Contexte;
use crate::rejouer;

/// Ce que l'on donne ou retire : un rôle national ou une fonction de l'école, par son code.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Deserialize, serde::Serialize)]
pub enum CibleAffectation {
    Role(String),
    Fonction(String),
}

impl CibleAffectation {
    pub(crate) fn pour_le_domaine(&self) -> Cible<'_> {
        match self {
            CibleAffectation::Role(r) => Cible::Role(r),
            CibleAffectation::Fonction(f) => Cible::Fonction(f),
        }
    }
}

/// L'identifiant de la cible dans la base : `(role_id, fonction_id)`.
async fn resoudre(
    cx: &mut PgConnection,
    ctx: &Contexte,
    cible: &CibleAffectation,
) -> Result<(Option<Uuid>, Option<Uuid>), Erreur> {
    match cible {
        CibleAffectation::Role(code) => {
            let id: Option<Uuid> = sqlx::query_scalar!(
                "SELECT id FROM role WHERE code = $1 AND actif AND deleted_at IS NULL",
                code
            )
            .fetch_optional(&mut *cx)
            .await?;
            id.map(|i| (Some(i), None))
                .ok_or(Erreur::Introuvable { entite: "rôle" })
        }
        CibleAffectation::Fonction(code) => {
            let id: Option<Uuid> = sqlx::query_scalar!("SELECT id FROM fonction WHERE ecole_id = $1 AND code = $2 AND actif AND deleted_at IS NULL", ctx.ecole_id.0, code)
            .fetch_optional(&mut *cx)
            .await?;
            id.map(|i| (None, Some(i)))
                .ok_or(Erreur::Introuvable { entite: "fonction" })
        }
    }
}

/// L'affectation existante (active ou non), verrouillée.
async fn existante(
    cx: &mut PgConnection,
    ctx: &Contexte,
    utilisateur: Uuid,
    (role_id, fonction_id): (Option<Uuid>, Option<Uuid>),
) -> Result<Option<(Uuid, bool)>, Erreur> {
    Ok(sqlx::query!(
        "SELECT id, actif FROM affectation
          WHERE utilisateur_id = $1 AND ecole_id = $2
            AND role_id IS NOT DISTINCT FROM $3 AND fonction_id IS NOT DISTINCT FROM $4
            AND deleted_at IS NULL
          FOR UPDATE",
        utilisateur,
        ctx.ecole_id.0,
        role_id,
        fonction_id
    )
    .map(|r| (r.id, r.actif))
    .fetch_optional(&mut *cx)
    .await?)
}

/// Étape interne, sans contrôle de droits : à appeler après les garde-fous, dans la
/// transaction du service. Réactive une affectation retirée plutôt que d'en créer une
/// seconde (référence) ; une affectation déjà active est laissée telle quelle.
pub(crate) async fn affecter_dans(
    cx: &mut PgConnection,
    ctx: &Contexte,
    utilisateur: Uuid,
    cible: &CibleAffectation,
) -> Result<AffectationId, Erreur> {
    let ids = resoudre(cx, ctx, cible).await?;
    match existante(cx, ctx, utilisateur, ids).await? {
        Some((id, true)) => Ok(AffectationId(id)),
        Some((id, false)) => {
            let avant = photo(cx, TableTracee::Affectation, id).await?;
            sqlx::query!("UPDATE affectation SET actif = true, modifie_par = $2, appareil_id = $3 WHERE id = $1", id, ctx.utilisateur_id.0, ctx.appareil_id.0)
                .execute(&mut *cx)
                .await?;
            tracer(
                cx,
                ctx,
                TableTracee::Affectation,
                id,
                Action::Modification,
                avant,
            )
            .await?;
            Ok(AffectationId(id))
        }
        None => {
            let id = Uuid::now_v7();
            sqlx::query!("INSERT INTO affectation (id, utilisateur_id, ecole_id, role_id, fonction_id, date_debut, modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, current_date, $6, $7)", id, utilisateur, ctx.ecole_id.0, ids.0, ids.1, ctx.utilisateur_id.0, ctx.appareil_id.0)
            .execute(&mut *cx)
            .await?;
            tracer(
                cx,
                ctx,
                TableTracee::Affectation,
                id,
                Action::Creation,
                None,
            )
            .await?;
            Ok(AffectationId(id))
        }
    }
}

async fn compte_existe(cx: &mut PgConnection, utilisateur: UtilisateurId) -> Result<(), Erreur> {
    let existe: bool = sqlx::query_scalar!("SELECT EXISTS (SELECT 1 FROM utilisateur WHERE id = $1 AND deleted_at IS NULL) AS \"existe!\"", utilisateur.0)
    .fetch_one(&mut *cx)
    .await?;
    if existe {
        Ok(())
    } else {
        Err(Erreur::Introuvable { entite: "compte" })
    }
}

/// Donne un rôle ou une fonction à quelqu'un qui a déjà un compte.
pub async fn affecter(
    pool: &PgPool,
    ctx: &Contexte,
    utilisateur: UtilisateurId,
    cible: &CibleAffectation,
) -> Result<AffectationId, Erreur> {
    rejouer!(async { affecter_une_fois(pool, ctx, utilisateur, cible).await }).await
}

async fn affecter_une_fois(
    pool: &PgPool,
    ctx: &Contexte,
    utilisateur: UtilisateurId,
    cible: &CibleAffectation,
) -> Result<AffectationId, Erreur> {
    let mut tx = pool.begin().await?;
    droits::verrouiller(&mut tx, ctx.ecole_id).await?;
    let d = droits::de(&mut tx, ctx).await?;
    peut_affecter(
        &d.catalogue,
        &d.situation,
        utilisateur == ctx.utilisateur_id,
        cible.pour_le_domaine(),
    )?;
    compte_existe(&mut tx, utilisateur).await?;
    let id = affecter_dans(&mut tx, ctx, utilisateur.0, cible).await?;
    tx.commit().await?;
    Ok(id)
}

/// Retire un rôle ou une fonction : l'affectation est désactivée, jamais effacée.
pub async fn retirer_affectation(
    pool: &PgPool,
    ctx: &Contexte,
    utilisateur: UtilisateurId,
    cible: &CibleAffectation,
) -> Result<(), Erreur> {
    rejouer!(async { retirer_affectation_une_fois(pool, ctx, utilisateur, cible).await }).await
}

async fn retirer_affectation_une_fois(
    pool: &PgPool,
    ctx: &Contexte,
    utilisateur: UtilisateurId,
    cible: &CibleAffectation,
) -> Result<(), Erreur> {
    let mut tx = pool.begin().await?;
    droits::verrouiller(&mut tx, ctx.ecole_id).await?;
    let d = droits::de(&mut tx, ctx).await?;
    peut_affecter(
        &d.catalogue,
        &d.situation,
        utilisateur == ctx.utilisateur_id,
        cible.pour_le_domaine(),
    )?;
    retirer_dans(&mut tx, ctx, utilisateur.0, cible).await?;
    tx.commit().await?;
    Ok(())
}

/// Étape interne, sans contrôle de droits : le pendant de `affecter_dans`.
pub(crate) async fn retirer_dans(
    cx: &mut PgConnection,
    ctx: &Contexte,
    utilisateur: Uuid,
    cible: &CibleAffectation,
) -> Result<(), Erreur> {
    let ids = resoudre(cx, ctx, cible).await?;
    let Some((id, true)) = existante(cx, ctx, utilisateur, ids).await? else {
        return Err(Erreur::metier(
            "AFFECTATION_ABSENTE",
            "Cette personne n'a pas cette fonction dans l'école.",
        ));
    };
    exiger_sans_fiche_enseignant(cx, id).await?;
    let avant = photo(cx, TableTracee::Affectation, id).await?;
    sqlx::query!(
        "UPDATE affectation SET actif = false, modifie_par = $2, appareil_id = $3 WHERE id = $1",
        id,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    tracer(
        cx,
        ctx,
        TableTracee::Affectation,
        id,
        Action::Modification,
        avant,
    )
    .await?;
    Ok(())
}

async fn ids_ajustement(
    cx: &mut PgConnection,
    role: &str,
    permission: &str,
) -> Result<(Uuid, Uuid), Erreur> {
    let ids: Option<(Uuid, Uuid)> = sqlx::query!(
        "SELECT r.id AS role_id, p.id AS permission_id FROM role r, permission p
          WHERE r.code = $1 AND p.code = $2
            AND r.actif AND r.deleted_at IS NULL AND p.actif AND p.deleted_at IS NULL",
        role,
        permission
    )
    .map(|r| (r.role_id, r.permission_id))
    .fetch_optional(&mut *cx)
    .await?;
    ids.ok_or(Erreur::Introuvable {
        entite: "rôle ou permission",
    })
}

async fn ajustement_existant(
    cx: &mut PgConnection,
    ctx: &Contexte,
    (role, permission): (Uuid, Uuid),
) -> Result<Option<(Uuid, bool)>, Erreur> {
    Ok(sqlx::query!(
        "SELECT id, accordee FROM ajustement_permission
          WHERE ecole_id = $1 AND role_id = $2 AND permission_id = $3 AND deleted_at IS NULL
          FOR UPDATE",
        ctx.ecole_id.0,
        role,
        permission
    )
    .map(|r| (r.id, r.accordee))
    .fetch_optional(&mut *cx)
    .await?)
}

/// Accorde (`accordee`) ou retire une permission à un rôle, dans cette école seulement.
pub async fn ajuster_permission(
    pool: &PgPool,
    ctx: &Contexte,
    role: &str,
    permission: &str,
    accordee: bool,
) -> Result<(), Erreur> {
    rejouer!(async { ajuster_permission_une_fois(pool, ctx, role, permission, accordee).await })
        .await
}

async fn ajuster_permission_une_fois(
    pool: &PgPool,
    ctx: &Contexte,
    role: &str,
    permission: &str,
    accordee: bool,
) -> Result<(), Erreur> {
    let mut tx = pool.begin().await?;
    droits::verrouiller(&mut tx, ctx.ecole_id).await?;
    let d = droits::de(&mut tx, ctx).await?;
    peut_ajuster(&d.catalogue, &d.situation, role, permission)?;
    regler_ajustement(&mut tx, ctx, role, permission, Some(accordee)).await?;
    tx.commit().await?;
    Ok(())
}

/// Pose l'écart de l'école sur ce droit, ou l'ôte (`None` : retour au réglage du pays). Le verrou
/// des droits et les garde-fous sont à la charge de l'appelant.
pub(super) async fn regler_ajustement(
    tx: &mut PgConnection,
    ctx: &Contexte,
    role: &str,
    permission: &str,
    ecart: Option<bool>,
) -> Result<(), Erreur> {
    let Some(accordee) = ecart else {
        return oter_ajustement(tx, ctx, role, permission).await.map(|_| ());
    };
    let ids = ids_ajustement(tx, role, permission).await?;
    match ajustement_existant(tx, ctx, ids).await? {
        Some((_, deja)) if deja == accordee => {}
        Some((id, _)) => {
            let avant = photo(tx, TableTracee::AjustementPermission, id).await?;
            sqlx::query!("UPDATE ajustement_permission SET accordee = $2, modifie_par = $3, appareil_id = $4 WHERE id = $1", id, accordee, ctx.utilisateur_id.0, ctx.appareil_id.0)
                .execute(&mut *tx)
                .await?;
            tracer(
                tx,
                ctx,
                TableTracee::AjustementPermission,
                id,
                Action::Modification,
                avant,
            )
            .await?;
        }
        None => {
            let id = Uuid::now_v7();
            sqlx::query!("INSERT INTO ajustement_permission (id, ecole_id, role_id, permission_id, accordee, modifie_par, appareil_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7)", id, ctx.ecole_id.0, ids.0, ids.1, accordee, ctx.utilisateur_id.0, ctx.appareil_id.0)
            .execute(&mut *tx)
            .await?;
            tracer(
                tx,
                ctx,
                TableTracee::AjustementPermission,
                id,
                Action::Creation,
                None,
            )
            .await?;
        }
    }
    Ok(())
}

/// Supprime logiquement l'écart ; faux s'il n'y en avait pas.
async fn oter_ajustement(
    tx: &mut PgConnection,
    ctx: &Contexte,
    role: &str,
    permission: &str,
) -> Result<bool, Erreur> {
    let ids = ids_ajustement(tx, role, permission).await?;
    let Some((id, _)) = ajustement_existant(tx, ctx, ids).await? else {
        return Ok(false);
    };
    let avant = photo(tx, TableTracee::AjustementPermission, id).await?;
    sqlx::query!("UPDATE ajustement_permission SET deleted_at = now(), modifie_par = $2, appareil_id = $3 WHERE id = $1", id, ctx.utilisateur_id.0, ctx.appareil_id.0)
        .execute(&mut *tx)
        .await?;
    tracer(
        tx,
        ctx,
        TableTracee::AjustementPermission,
        id,
        Action::Suppression,
        avant,
    )
    .await?;
    Ok(true)
}

/// Revient au droit par défaut national : l'ajustement est supprimé logiquement.
pub async fn annuler_ajustement(
    pool: &PgPool,
    ctx: &Contexte,
    role: &str,
    permission: &str,
) -> Result<(), Erreur> {
    rejouer!(async { annuler_ajustement_une_fois(pool, ctx, role, permission).await }).await
}

async fn annuler_ajustement_une_fois(
    pool: &PgPool,
    ctx: &Contexte,
    role: &str,
    permission: &str,
) -> Result<(), Erreur> {
    let mut tx = pool.begin().await?;
    droits::verrouiller(&mut tx, ctx.ecole_id).await?;
    let d = droits::de(&mut tx, ctx).await?;
    peut_ajuster(&d.catalogue, &d.situation, role, permission)?;
    if !oter_ajustement(&mut tx, ctx, role, permission).await? {
        return Err(Erreur::metier(
            "AJUSTEMENT_ABSENT",
            "Ce rôle n'a pas d'ajustement pour cette permission.",
        ));
    }
    tx.commit().await?;
    Ok(())
}

/// **[VALIDÉE le 2026-12-20]** Le rôle `enseignant` ne se retire pas à un compte lié à une fiche
/// enseignant active : il se connecterait sans voir ses classes (règle de la référence
/// `verifier_enseignant`, appliquée dans l'autre sens). L'affectation est déjà verrouillée
/// (`existante`, `FOR UPDATE`) : une liaison simultanée de la fiche attend, puis voit le rôle
/// retiré, ou l'inverse.
async fn exiger_sans_fiche_enseignant(
    cx: &mut PgConnection,
    affectation: Uuid,
) -> Result<(), Erreur> {
    let liee = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM affectation a
                            JOIN role r ON r.id = a.role_id AND r.code = 'enseignant'
                            JOIN enseignant e ON e.utilisateur_id = a.utilisateur_id AND e.ecole_id = a.ecole_id
                           WHERE a.id = $1 AND e.actif AND e.deleted_at IS NULL) AS "existe!""#,
        affectation
    )
    .fetch_one(&mut *cx)
    .await?;
    if liee {
        return Err(Erreur::metier(
            "ROLE_ENSEIGNANT_LIE",
            "Ce compte est lié à une fiche enseignant active : retirer d'abord la fiche ou la délier du compte, sinon il se connecterait sans voir ses classes.",
        ));
    }
    Ok(())
}
