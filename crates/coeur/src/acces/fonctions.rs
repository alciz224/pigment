//! Fonctions créées par l'école en plus des rôles nationaux (SERVICES.md, tranche 6b ;
//! D82, D83, D81). Toute écriture est un changement de droits : verrou de l'école, trace.

use std::collections::BTreeSet;

use domaine::ErreurValeur;
use domaine::droits::{
    permissions_attribuables, permissions_du_modele, peut_configurer_fonction,
    verifier_code_fonction,
};
use domaine::enums::Portail;
use domaine::id::FonctionId;
use domaine::valeurs::Texte;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::droits;
use super::trace::{Action, TableTracee, photo, tracer};
use crate::Erreur;
use crate::contexte::Contexte;
use crate::transaction::rejouer;

#[derive(Debug, Clone)]
pub struct DemandeFonction {
    pub code: String,
    pub libelle: String,
    /// `administration`, `enseignant` ou `comptabilite` (référence § 10).
    pub portail: Portail,
    /// Permissions choisies par l'école.
    pub permissions: Vec<String>,
    /// Rôle national dont on copie les permissions effectives dans l'école, sans lien ensuite.
    pub modele: Option<String>,
}

const PORTAILS_DE_FONCTION: [Portail; 3] = [
    Portail::Administration,
    Portail::Enseignant,
    Portail::Comptabilite,
];

async fn ajouter_permission(
    cx: &mut PgConnection,
    ctx: &Contexte,
    fonction: Uuid,
    code: &str,
) -> Result<(), Erreur> {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO fonction_permission (id, ecole_id, fonction_id, permission_id, modifie_par, appareil_id)
         SELECT $1, $2, $3, p.id, $5, $6 FROM permission p WHERE p.code = $4 AND p.actif AND p.deleted_at IS NULL",
    )
    .bind(id)
    .bind(ctx.ecole_id.0)
    .bind(fonction)
    .bind(code)
    .bind(ctx.utilisateur_id.0)
    .bind(ctx.appareil_id.0)
    .execute(&mut *cx)
    .await?;
    tracer(
        cx,
        ctx,
        TableTracee::FonctionPermission,
        id,
        Action::Creation,
        None,
    )
    .await
}

pub async fn creer_fonction(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeFonction,
) -> Result<FonctionId, Erreur> {
    let code = Texte::nouveau("code de la fonction", &d.code)?;
    let libelle = Texte::nouveau("libellé de la fonction", &d.libelle)?;
    if !PORTAILS_DE_FONCTION.contains(&d.portail) {
        return Err(ErreurValeur::NonAutorisee {
            champ: "portail",
            valeur: d.portail.as_str().into(),
        }
        .into());
    }
    rejouer(async || {
        let mut tx = pool.begin().await?;
        droits::verrouiller(&mut tx, ctx.ecole_id).await?;
        let dr = droits::de(&mut tx, ctx).await?;
        peut_configurer_fonction(&dr.catalogue, &dr.situation, None)?;
        verifier_code_fonction(&dr.catalogue, code.as_str())?;
        let mut permissions =
            permissions_attribuables(&dr.catalogue, d.permissions.iter().map(String::as_str))?;
        if let Some(modele) = &d.modele {
            permissions.extend(permissions_du_modele(
                &dr.catalogue,
                &dr.situation.ajustements,
                modele,
            )?);
        }
        let id = FonctionId::nouveau();
        sqlx::query(
            "INSERT INTO fonction (id, ecole_id, code, libelle, portail, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id.0)
        .bind(ctx.ecole_id.0)
        .bind(code.as_str())
        .bind(libelle.as_str())
        .bind(d.portail.as_str())
        .bind(ctx.utilisateur_id.0)
        .bind(ctx.appareil_id.0)
        .execute(&mut *tx)
        .await?;
        tracer(
            &mut tx,
            ctx,
            TableTracee::Fonction,
            id.0,
            Action::Creation,
            None,
        )
        .await?;
        for p in &permissions {
            ajouter_permission(&mut tx, ctx, id.0, p).await?;
        }
        tx.commit().await?;
        Ok(id)
    })
    .await
}

/// La fonction active de l'école portant ce code, verrouillée.
async fn fonction_active(
    cx: &mut PgConnection,
    ctx: &Contexte,
    code: &str,
) -> Result<Uuid, Erreur> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM fonction WHERE ecole_id = $1 AND code = $2 AND actif AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(ctx.ecole_id.0)
    .bind(code)
    .fetch_optional(&mut *cx)
    .await?;
    id.ok_or(Erreur::Introuvable { entite: "fonction" })
}

/// Remplace les permissions de la fonction par celles demandées : ajoute ce qui manque, retire
/// ce qui est en trop (suppression logique), chaque pas tracé. Renvoie (ajoutées, retirées).
pub async fn definir_permissions_fonction(
    pool: &PgPool,
    ctx: &Contexte,
    code: &str,
    permissions: &[String],
) -> Result<(usize, usize), Erreur> {
    rejouer(async || {
        let mut tx = pool.begin().await?;
        droits::verrouiller(&mut tx, ctx.ecole_id).await?;
        let dr = droits::de(&mut tx, ctx).await?;
        peut_configurer_fonction(&dr.catalogue, &dr.situation, Some(code))?;
        let voulues = permissions_attribuables(&dr.catalogue, permissions.iter().map(String::as_str))?;
        let fonction = fonction_active(&mut tx, ctx, code).await?;
        let actuelles: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT fp.id, p.code FROM fonction_permission fp JOIN permission p ON p.id = fp.permission_id
              WHERE fp.fonction_id = $1 AND fp.deleted_at IS NULL",
        )
        .bind(fonction)
        .fetch_all(&mut *tx)
        .await?;
        let deja: BTreeSet<&str> = actuelles.iter().map(|(_, c)| c.as_str()).collect();
        let mut ajoutees = 0;
        for p in voulues.iter().filter(|p| !deja.contains(p.as_str())) {
            ajouter_permission(&mut tx, ctx, fonction, p).await?;
            ajoutees += 1;
        }
        let mut retirees = 0;
        for (lien, _) in actuelles.iter().filter(|(_, p)| !voulues.contains(p)) {
            let avant = photo(&mut tx, TableTracee::FonctionPermission, *lien).await?;
            sqlx::query("UPDATE fonction_permission SET deleted_at = now(), modifie_par = $2, appareil_id = $3 WHERE id = $1")
                .bind(lien)
                .bind(ctx.utilisateur_id.0)
                .bind(ctx.appareil_id.0)
                .execute(&mut *tx)
                .await?;
            tracer(&mut tx, ctx, TableTracee::FonctionPermission, *lien, Action::Suppression, avant).await?;
            retirees += 1;
        }
        tx.commit().await?;
        Ok((ajoutees, retirees))
    })
    .await
}

/// La fonction ne s'attribue plus et ne donne plus aucun droit ; les affectations passées
/// restent dans l'historique.
pub async fn desactiver_fonction(pool: &PgPool, ctx: &Contexte, code: &str) -> Result<(), Erreur> {
    rejouer(async || {
        let mut tx = pool.begin().await?;
        droits::verrouiller(&mut tx, ctx.ecole_id).await?;
        let dr = droits::de(&mut tx, ctx).await?;
        peut_configurer_fonction(&dr.catalogue, &dr.situation, Some(code))?;
        let fonction = fonction_active(&mut tx, ctx, code).await?;
        let avant = photo(&mut tx, TableTracee::Fonction, fonction).await?;
        sqlx::query(
            "UPDATE fonction SET actif = false, modifie_par = $2, appareil_id = $3 WHERE id = $1",
        )
        .bind(fonction)
        .bind(ctx.utilisateur_id.0)
        .bind(ctx.appareil_id.0)
        .execute(&mut *tx)
        .await?;
        tracer(
            &mut tx,
            ctx,
            TableTracee::Fonction,
            fonction,
            Action::Modification,
            avant,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}
