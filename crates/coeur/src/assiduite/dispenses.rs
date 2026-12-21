//! Dispenses (D54 ; référence `data/assiduite.py` `dispenser`, `dispense_couvrant`).
//!
//! Une dispense par élève, matière et dates ; elle seule permet la note « dispensé ». Elle
//! suit la chaîne d'inscriptions de l'année : un changement de classe ne la fait pas perdre
//! **[ADAPTATION]** (la référence demandait de la reconduire).

use domaine::assiduite::verifier_dispense;
use domaine::enums::Justificatif;
use domaine::id::{DispenseId, InscriptionId};
use sqlx::PgPool;
use time::Date;

use crate::Erreur;
use crate::acces::droits;
use crate::annee::{annee_ouverte, inconnu};
use crate::contexte::Contexte;
use crate::rejouer;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeDispense {
    pub inscription: InscriptionId,
    /// Code de la matière (ex. EPS).
    pub matiere: String,
    pub date_debut: Date,
    pub date_fin: Date,
    pub motif: String,
    pub justificatif: Justificatif,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DispenseVue {
    pub id: DispenseId,
    pub version: i64,
    pub matiere: String,
    pub libelle_matiere: String,
    pub date_debut: Date,
    pub date_fin: Date,
    pub motif: String,
    pub justificatif: Justificatif,
}

/// Accorde une dispense (`dispense.gerer`). La base vérifie les dates d'inscription
/// (`DISPENSE_HORS_INSCRIPTION`) et le programme de la classe (`MATIERE_HORS_PROGRAMME`).
pub async fn accorder_dispense(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeDispense,
) -> Result<DispenseId, Erreur> {
    verifier_dispense(d.date_debut, d.date_fin, &d.motif)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("dispense.gerer")?;
        let annee = sqlx::query_scalar!(
            "SELECT annee_scolaire_id FROM inscription
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            d.inscription.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "inscription",
        })?;
        annee_ouverte(&mut tx, ctx, annee).await?;
        let matiere = sqlx::query_scalar!(
            "SELECT id FROM matiere WHERE code = upper($1) AND deleted_at IS NULL",
            d.matiere.trim()
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| inconnu("MATIERE_INCONNUE", "Matière", &d.matiere))?;
        let id = DispenseId::nouveau();
        sqlx::query!(
            "INSERT INTO dispense (id, ecole_id, annee_scolaire_id, inscription_id, matiere_id,
                                   date_debut, date_fin, motif, justificatif, accordee_par,
                                   modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10, $11)",
            id.0,
            ctx.ecole_id.0,
            annee,
            d.inscription.0,
            matiere,
            d.date_debut,
            d.date_fin,
            d.motif.trim(),
            d.justificatif.as_str(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(id)
    })
    .await
}

/// Retire une dispense accordée par erreur (`dispense.gerer`) ; refusé tant que des notes
/// « dispensé » s'appuient sur elle (base : `DISPENSE_UTILISEE`).
pub async fn retirer_dispense(
    pool: &PgPool,
    ctx: &Contexte,
    id: DispenseId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("dispense.gerer")?;
        let annee = sqlx::query_scalar!(
            "SELECT annee_scolaire_id FROM dispense
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            id.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "dispense" })?;
        annee_ouverte(&mut tx, ctx, annee).await?;
        let fait = sqlx::query!(
            "UPDATE dispense SET deleted_at = now(), modifie_par = $3, appareil_id = $4
              WHERE id = $1 AND version = $2",
            id.0,
            version,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if fait == 0 {
            return Err(Erreur::modifiee_entre_temps());
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Les dispenses d'un élève (toute sa chaîne d'inscriptions de l'année). Lisible avec
/// `dispense.gerer`, et par qui saisit des notes (pour noter « dispensé »).
pub async fn dispenses_de(
    pool: &PgPool,
    ctx: &Contexte,
    inscription: InscriptionId,
) -> Result<Vec<DispenseVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger("dispense.gerer").is_err() && d.exiger("evaluation.gerer_toutes").is_err() {
        d.exiger("evaluation.gerer_siennes")?;
    }
    let mut vues = Vec::new();
    for r in sqlx::query!(
        "SELECT d.id, d.version, m.code, m.libelle, d.date_debut, d.date_fin, d.motif,
                d.justificatif
           FROM dispense d JOIN matiere m ON m.id = d.matiere_id
          WHERE d.ecole_id = $2 AND d.deleted_at IS NULL
            AND d.inscription_id IN (SELECT inscriptions_de_la_chaine($1))
          ORDER BY d.date_debut, m.code, d.id",
        inscription.0,
        ctx.ecole_id.0
    )
    .fetch_all(&mut *cx)
    .await?
    {
        vues.push(DispenseVue {
            id: DispenseId(r.id),
            version: r.version,
            matiere: r.code,
            libelle_matiere: r.libelle,
            date_debut: r.date_debut,
            date_fin: r.date_fin,
            motif: r.motif,
            justificatif: r.justificatif.parse()?,
        });
    }
    Ok(vues)
}
