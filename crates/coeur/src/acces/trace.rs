//! `historique_droit` (D81) : chaque changement de droits laisse une trace non modifiable,
//! écrite dans la même transaction que le changement.

use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::Erreur;
use crate::contexte::Contexte;

/// Les tables tracées. Fermé : le nom de table entre dans du SQL.
#[derive(Debug, Clone, Copy)]
pub enum TableTracee {
    Affectation,
    AjustementPermission,
    Fonction,
    FonctionPermission,
}

impl TableTracee {
    fn nom(self) -> &'static str {
        match self {
            TableTracee::Affectation => "affectation",
            TableTracee::AjustementPermission => "ajustement_permission",
            TableTracee::Fonction => "fonction",
            TableTracee::FonctionPermission => "fonction_permission",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Action {
    Creation,
    Modification,
    Suppression,
}

impl Action {
    fn nom(self) -> &'static str {
        match self {
            Action::Creation => "creation",
            Action::Modification => "modification",
            Action::Suppression => "suppression",
        }
    }
}

/// La ligne telle qu'elle est maintenant, en JSON.
pub async fn photo(
    cx: &mut PgConnection,
    table: TableTracee,
    ligne: Uuid,
) -> Result<Option<Value>, Erreur> {
    let sql = format!("SELECT to_jsonb(t) FROM {} t WHERE id = $1", table.nom());
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(ligne)
        .fetch_optional(&mut *cx)
        .await?)
}

/// Écrit la trace : `avant` est la photo prise avant le changement, `apres` est relue ici.
pub async fn tracer(
    cx: &mut PgConnection,
    ctx: &Contexte,
    table: TableTracee,
    ligne: Uuid,
    action: Action,
    avant: Option<Value>,
) -> Result<(), Erreur> {
    let apres = photo(cx, table, ligne).await?;
    sqlx::query(
        "INSERT INTO historique_droit
            (id, ecole_id, table_nom, ligne_id, action, avant, apres, auteur_id, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8, $9)",
    )
    .bind(Uuid::now_v7())
    .bind(ctx.ecole_id.0)
    .bind(table.nom())
    .bind(ligne)
    .bind(action.nom())
    .bind(avant)
    .bind(apres)
    .bind(ctx.utilisateur_id.0)
    .bind(ctx.appareil_id.0)
    .execute(&mut *cx)
    .await?;
    Ok(())
}
