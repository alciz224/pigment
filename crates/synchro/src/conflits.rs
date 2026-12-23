//! Les conflits école ↔ cloud gardés dans `conflit_sync` (D38 ; D-024 point 5 ; D-052).
//!
//! Un conflit **en attente** est une ligne reçue qui n'est pas passée : table sensible dont la
//! copie reçue ne dépasse pas celle d'ici (`version`), ou ligne bloquée par une unicité qu'un
//! lot suivant peut lever (`unicite`). On le tranche ici :
//! - **prendre la copie reçue** : elle est recopiée telle quelle (même version, mêmes dates,
//!   mode réplique comme à la réception), et les deux bouts ont alors la même ligne ;
//! - **garder la copie d'ici** : la reçue est écartée ; la prochaine modification faite par
//!   l'école propriétaire passera de toute façon (version plus haute).
//!
//! Une copie plus récente arrivée entre-temps lève le conflit seule (réception).

use domaine::id::UtilisateurId;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use coeur::Erreur;
use coeur::contexte::Contexte;

use crate::catalogue::Catalogue;

/// Une colonne dont les deux copies diffèrent.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Difference {
    pub colonne: String,
    pub ici: serde_json::Value,
    pub recue: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConflitSync {
    pub id: Uuid,
    /// L'école qui envoyait (au cloud), ou rien (le cloud, à l'école).
    pub partenaire: Option<Uuid>,
    pub table: String,
    pub ligne: Uuid,
    pub motif: String,
    pub version_recue: Option<i64>,
    pub version_ici: Option<i64>,
    pub message: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub recu_le: OffsetDateTime,
    pub differences: Vec<Difference>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChoixSync {
    PrendreRecue,
    GarderIci,
}

fn differences(ici: &serde_json::Value, recue: &serde_json::Value) -> Vec<Difference> {
    let Some(recue) = recue.as_object() else {
        return Vec::new();
    };
    recue
        .iter()
        .filter(|(k, _)| {
            !matches!(
                k.as_str(),
                "created_at" | "updated_at" | "version" | "modifie_par" | "appareil_id"
            )
        })
        .filter_map(|(k, v)| {
            let local = ici.get(k).cloned().unwrap_or(serde_json::Value::Null);
            (&local != v).then(|| Difference {
                colonne: k.clone(),
                ici: local,
                recue: v.clone(),
            })
        })
        .collect()
}

/// Les conflits en attente, les plus anciens d'abord ; `partenaire` : ceux d'une école (au
/// cloud), ou `Uuid::nil()` pour ceux venus du cloud (à l'école).
pub async fn conflits_en_attente(
    pool: &PgPool,
    partenaire: Option<Uuid>,
) -> Result<Vec<ConflitSync>, Erreur> {
    let lignes = sqlx::query!(
        "SELECT id, partenaire_id, table_nom, ligne_id, motif, version_envoyee, version_locale,
                donnees_envoyees, donnees_locales, message, created_at
           FROM conflit_sync
          WHERE statut = 'en_attente' AND deleted_at IS NULL
            AND ($1::uuid IS NULL OR partenaire_id = $1)
          ORDER BY created_at, id",
        partenaire
    )
    .fetch_all(pool)
    .await?;
    Ok(lignes
        .into_iter()
        .map(|c| {
            let ici = c.donnees_locales.unwrap_or(serde_json::Value::Null);
            ConflitSync {
                id: c.id,
                partenaire: (!c.partenaire_id.is_nil()).then_some(c.partenaire_id),
                differences: differences(&ici, &c.donnees_envoyees),
                table: c.table_nom,
                ligne: c.ligne_id,
                motif: c.motif,
                version_recue: c.version_envoyee,
                version_ici: c.version_locale,
                message: c.message,
                recu_le: c.created_at,
            }
        })
        .collect())
}

fn deja_tranche() -> Erreur {
    Erreur::metier(
        "CONFLIT_DEJA_TRANCHE",
        "Ce conflit n'est plus en attente : il a déjà été tranché, ou levé par une copie plus récente.",
    )
}

/// Tranche un conflit en attente. `auteur` : qui tranche (rien pour une commande
/// d'exploitation du cloud). Le conflit est verrouillé : deux décisions simultanées ne passent
/// pas toutes les deux.
pub async fn trancher(
    pool: &PgPool,
    id: Uuid,
    choix: ChoixSync,
    auteur: Option<UtilisateurId>,
) -> Result<(), Erreur> {
    let mut tx = pool.begin().await?;
    let c = sqlx::query!(
        "SELECT table_nom, ligne_id, motif, statut, version_locale, donnees_envoyees
           FROM conflit_sync WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
        id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "conflit de synchronisation",
    })?;
    if c.statut != "en_attente" {
        return Err(deja_tranche());
    }
    let statut = match choix {
        ChoixSync::GarderIci => "garde_locale",
        ChoixSync::PrendreRecue => {
            if c.motif != "version" {
                return Err(Erreur::metier(
                    "CONFLIT_D_UNICITE",
                    "Une autre ligne tient la même place : la copie reçue passera seule quand elle sera libérée (ou garder la copie d'ici).",
                ));
            }
            sqlx::query("SET LOCAL session_replication_role = replica")
                .execute(&mut *tx)
                .await?;
            let catalogue = Catalogue::lire(&mut tx).await?;
            let table = c.table_nom.as_str();
            let colonnes = catalogue
                .colonnes
                .get(table)
                .ok_or(Erreur::Introuvable { entite: "table" })?;
            let objet = c.donnees_envoyees.as_object().cloned().unwrap_or_default();
            let cs = colonnes
                .iter()
                .filter(|k| *k != "id" && objet.contains_key(k.as_str()))
                .map(|k| format!("\"{k}\""))
                .collect::<Vec<_>>()
                .join(", ");
            // La ligne d'ici n'a pas bougé depuis le conflit.
            let ici: Option<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT version FROM \"{table}\" WHERE id = $1 FOR UPDATE"
            )))
            .bind(c.ligne_id)
            .fetch_optional(&mut *tx)
            .await?;
            if ici != c.version_locale {
                return Err(Erreur::modifiee_entre_temps());
            }
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE \"{table}\" SET ({cs}) = (SELECT {cs} FROM jsonb_populate_record(NULL::\"{table}\", $1)) WHERE id = $2"
            )))
            .bind(&c.donnees_envoyees)
            .bind(c.ligne_id)
            .execute(&mut *tx)
            .await?;
            sqlx::query("SET LOCAL session_replication_role = origin")
                .execute(&mut *tx)
                .await?;
            "garde_envoyee"
        }
    };
    sqlx::query!(
        "UPDATE conflit_sync SET statut = $2, resolu_par = $3, resolu_le = now(), updated_at = now()
          WHERE id = $1",
        id,
        statut,
        auteur.map(|a| a.0)
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// À l'école : les conflits venus du cloud — `conflit.resoudre`.
pub async fn conflits_de_l_ecole(
    pool: &PgPool,
    ctx: &Contexte,
) -> Result<Vec<ConflitSync>, Erreur> {
    let mut cx = pool.acquire().await?;
    coeur::acces::droits::de(&mut cx, ctx)
        .await?
        .exiger("conflit.resoudre")?;
    drop(cx);
    conflits_en_attente(pool, Some(Uuid::nil())).await
}

/// À l'école : trancher un conflit venu du cloud — `conflit.resoudre`.
pub async fn trancher_a_l_ecole(
    pool: &PgPool,
    ctx: &Contexte,
    id: Uuid,
    choix: ChoixSync,
) -> Result<(), Erreur> {
    let mut cx = pool.acquire().await?;
    coeur::acces::droits::de(&mut cx, ctx)
        .await?
        .exiger("conflit.resoudre")?;
    let partenaire =
        sqlx::query_scalar!("SELECT partenaire_id FROM conflit_sync WHERE id = $1", id)
            .fetch_optional(&mut *cx)
            .await?;
    drop(cx);
    if partenaire != Some(Uuid::nil()) {
        return Err(Erreur::Introuvable {
            entite: "conflit de synchronisation",
        });
    }
    trancher(pool, id, choix, Some(ctx.utilisateur_id)).await
}
