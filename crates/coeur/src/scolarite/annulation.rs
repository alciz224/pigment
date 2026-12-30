//! Défaire une inscription faite par erreur (D-089, D-108) : elle disparaît avec ses frais et
//! ses tutelles, comme si elle n'avait pas été faite ; tout reste au journal. Dès qu'un paiement
//! ou un fait de l'année s'y rattache, on ne la défait plus : c'est alors un départ.

use std::collections::BTreeMap;

use sqlx::PgConnection;
use uuid::Uuid;

use crate::Erreur;
use crate::contexte::Contexte;

/// Ce qui empêche de défaire une inscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Retenue {
    /// Des frais sont déjà payés : annuler d'abord le reçu.
    Payee,
    /// Des notes, des absences ou un dossier cette année.
    Commencee,
}

/// Verrouille les frais des inscriptions, dans l'ordre de la caisse : un encaissement attend, ou
/// passe avant.
pub(crate) async fn verrouiller_frais(
    cx: &mut PgConnection,
    inscriptions: &[Uuid],
) -> Result<(), Erreur> {
    sqlx::query!(
        "SELECT id FROM frais_du WHERE inscription_id = ANY($1) AND deleted_at IS NULL
          ORDER BY id FOR UPDATE",
        inscriptions
    )
    .fetch_all(cx)
    .await?;
    Ok(())
}

/// Les inscriptions qui ne se défont plus, et pourquoi.
pub(crate) async fn retenues(
    cx: &mut PgConnection,
    inscriptions: &[Uuid],
) -> Result<BTreeMap<Uuid, Retenue>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT i.id,
                  EXISTS (SELECT 1 FROM frais_du f
                            JOIN paiement_ligne l ON l.frais_du_id = f.id AND l.deleted_at IS NULL
                            JOIN paiement p ON p.id = l.paiement_id AND p.statut = 'valide'
                           WHERE f.inscription_id = i.id AND f.deleted_at IS NULL) AS "paye!",
                  (i.inscription_origine_id IS NOT NULL
                   OR EXISTS (SELECT 1 FROM inscription x WHERE x.inscription_origine_id = i.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM note x WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM absence x WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM bulletin x WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM distinction x WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM decision_fin_annee x WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM dispense x WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM demande_portail x WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM implication x WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM sanction x WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM conseil_discipline x WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM note_conduite x WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM transfert x WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM transfert_recu x WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM admission_recue x WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM resultat_examen_blanc x WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                   OR EXISTS (SELECT 1 FROM releve_examen_national x WHERE x.inscription_id = i.id AND x.deleted_at IS NULL)
                  ) AS "vecu!"
             FROM inscription i WHERE i.id = ANY($1)"#,
        inscriptions
    )
    .fetch_all(cx)
    .await?
    .into_iter()
    .filter_map(|r| {
        let retenue = match (r.paye, r.vecu) {
            (true, _) => Retenue::Payee,
            (_, true) => Retenue::Commencee,
            _ => return None,
        };
        Some((r.id, retenue))
    })
    .collect())
}

/// Efface des frais verrouillés que personne n'a payés, avec leurs échéances et leurs réductions.
pub(crate) async fn effacer_frais(
    cx: &mut PgConnection,
    ctx: &Contexte,
    frais: &[Uuid],
) -> Result<(), Erreur> {
    sqlx::query!(
        "UPDATE echeance_eleve SET deleted_at = now(), modifie_par = $2, appareil_id = $3
          WHERE deleted_at IS NULL AND frais_du_id = ANY($1)",
        frais,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    sqlx::query!(
        "UPDATE reduction SET deleted_at = now(), modifie_par = $2, appareil_id = $3
          WHERE deleted_at IS NULL AND frais_du_id = ANY($1)",
        frais,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    sqlx::query!(
        "UPDATE frais_du SET deleted_at = now(), modifie_par = $2, appareil_id = $3
          WHERE deleted_at IS NULL AND id = ANY($1)",
        frais,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    Ok(())
}

/// Efface des inscriptions verrouillées et vérifiées, avec leurs frais, leurs échéances, leurs
/// réductions et leurs tutelles. L'appelant renumérote les homonymes de leurs classes.
pub(crate) async fn effacer(
    cx: &mut PgConnection,
    ctx: &Contexte,
    inscriptions: &[Uuid],
) -> Result<(), Erreur> {
    let frais = sqlx::query_scalar!(
        "SELECT id FROM frais_du WHERE deleted_at IS NULL AND inscription_id = ANY($1)",
        inscriptions
    )
    .fetch_all(&mut *cx)
    .await?;
    effacer_frais(cx, ctx, &frais).await?;
    sqlx::query!(
        "UPDATE tutelle SET deleted_at = now(), modifie_par = $2, appareil_id = $3
          WHERE deleted_at IS NULL AND inscription_id = ANY($1)",
        inscriptions,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    sqlx::query!(
        "UPDATE inscription SET deleted_at = now(), modifie_par = $2, appareil_id = $3
          WHERE deleted_at IS NULL AND id = ANY($1)",
        inscriptions,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    Ok(())
}
