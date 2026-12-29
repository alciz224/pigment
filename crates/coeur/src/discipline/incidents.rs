//! Incidents et élèves impliqués (D114). Le fait est signalé ; une personne habilitée
//! décide ensuite d'une sanction, ou classe le fait sans suite.

use domaine::discipline::{CONSULTER, MAJEURE, MINEURE, SIGNALER};
use domaine::enums::{RoleImplication, StatutIncident};
use domaine::id::{AnneeScolaireId, IncidentId, InscriptionId};
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime, Time};
use uuid::Uuid;

use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::{Erreur, rejouer};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Impliquer {
    pub inscription: InscriptionId,
    pub role: RoleImplication,
    #[serde(default)]
    pub commentaire: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeIncident {
    pub annee: AnneeScolaireId,
    /// Code du type de faute de l'école (ex. BAGARRE).
    pub type_faute: String,
    pub date: Date,
    #[serde(default)]
    pub heure: Option<Time>,
    #[serde(default)]
    pub lieu: Option<String>,
    /// Les faits constatés : internes à l'école, jamais montrés aux familles.
    pub description: String,
    /// **[HYPOTHÈSE]** Peut être vide : une dégradation dont l'auteur est inconnu se signale.
    #[serde(default)]
    pub impliques: Vec<Impliquer>,
}

fn nettoyer(t: Option<&str>) -> Option<String> {
    t.map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}

async fn ajouter(
    cx: &mut PgConnection,
    ctx: &Contexte,
    incident: Uuid,
    annee: Uuid,
    i: &Impliquer,
) -> Result<(), Erreur> {
    let inscrite = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM inscription WHERE id = $1 AND ecole_id = $2
                            AND annee_scolaire_id = $3 AND deleted_at IS NULL) AS "oui!""#,
        i.inscription.0,
        ctx.ecole_id.0,
        annee
    )
    .fetch_one(&mut *cx)
    .await?;
    if !inscrite {
        return Err(Erreur::Introuvable {
            entite: "inscription",
        });
    }
    sqlx::query!(
        "INSERT INTO implication (id, ecole_id, annee_scolaire_id, incident_id, inscription_id,
                                  role, commentaire, modifie_par, appareil_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        Uuid::now_v7(),
        ctx.ecole_id.0,
        annee,
        incident,
        i.inscription.0,
        i.role.as_str(),
        nettoyer(i.commentaire.as_deref()),
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?;
    Ok(())
}

/// Signale un incident (`incident.signaler`), avec les élèves impliqués, dans la même
/// transaction. Jamais un jour futur ; le type de faute doit être actif.
pub async fn signaler_incident(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeIncident,
) -> Result<IncidentId, Erreur> {
    if d.date > OffsetDateTime::now_utc().date() {
        return Err(Erreur::validation(
            "INCIDENT_FUTUR",
            "Un incident se signale le jour même ou après, jamais d'avance.",
        ));
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(SIGNALER)?;
        annee_ouverte(&mut tx, ctx, d.annee.0).await?;
        let faute = sqlx::query_scalar!(
            "SELECT id FROM type_faute
              WHERE ecole_id = $1 AND code = upper(btrim($2)) AND actif AND deleted_at IS NULL
                FOR SHARE",
            ctx.ecole_id.0,
            d.type_faute
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| {
            Erreur::validation(
                "TYPE_FAUTE_INCONNU",
                format!("Type de faute inconnu ou retiré : {}.", d.type_faute),
            )
        })?;
        let id = IncidentId::nouveau();
        sqlx::query!(
            "INSERT INTO incident (id, ecole_id, annee_scolaire_id, type_faute_id, date, heure,
                                   lieu, description, signale_par, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9, $10)",
            id.0,
            ctx.ecole_id.0,
            d.annee.0,
            faute,
            d.date,
            d.heure,
            nettoyer(d.lieu.as_deref()),
            d.description.trim(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        for i in &d.impliques {
            ajouter(&mut tx, ctx, id.0, d.annee.0, i).await?;
        }
        tx.commit().await?;
        Ok(id)
    })
    .await
}

/// L'incident verrouillé et son année ; qui l'a signalé peut encore le compléter, comme
/// qui consulte toute la discipline.
async fn incident_a_completer(
    cx: &mut PgConnection,
    ctx: &Contexte,
    incident: IncidentId,
) -> Result<Uuid, Erreur> {
    let d = droits::de(cx, ctx).await?;
    let i = sqlx::query!(
        "SELECT annee_scolaire_id, signale_par FROM incident
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
        incident.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "incident" })?;
    let sien = i.signale_par == ctx.utilisateur_id.0 && d.exiger(SIGNALER).is_ok();
    if !sien {
        d.exiger(CONSULTER)?;
    }
    annee_ouverte(cx, ctx, i.annee_scolaire_id).await?;
    Ok(i.annee_scolaire_id)
}

/// Ajoute un élève à l'incident (`ELEVE_DEJA_IMPLIQUE` s'il y est).
pub async fn impliquer(
    pool: &PgPool,
    ctx: &Contexte,
    incident: IncidentId,
    i: &Impliquer,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let annee = incident_a_completer(&mut tx, ctx, incident).await?;
        ajouter(&mut tx, ctx, incident.0, annee, i).await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Retire un élève impliqué par erreur ; refusé s'il est sanctionné pour cet incident.
pub async fn retirer_implication(
    pool: &PgPool,
    ctx: &Contexte,
    incident: IncidentId,
    inscription: InscriptionId,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        incident_a_completer(&mut tx, ctx, incident).await?;
        let sanctionne = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM sanction WHERE incident_id = $1
                                AND inscription_id = $2 AND statut = 'prononcee'
                                AND deleted_at IS NULL) AS "oui!""#,
            incident.0,
            inscription.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if sanctionne {
            return Err(Erreur::metier(
                "ELEVE_SANCTIONNE",
                "Cet élève est sanctionné pour cet incident : annuler la sanction d'abord.",
            ));
        }
        let n = sqlx::query!(
            "UPDATE implication SET deleted_at = now(), modifie_par = $3, appareil_id = $4
              WHERE incident_id = $1 AND inscription_id = $2 AND deleted_at IS NULL",
            incident.0,
            inscription.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if n == 0 {
            return Err(Erreur::Introuvable {
                entite: "implication",
            });
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Marque l'incident traité ou classé sans suite (version attendue). **[HYPOTHÈSE]** Qui
/// peut prononcer une sanction (mineure ou majeure) décide aussi de ne pas en prononcer.
pub async fn classer_incident(
    pool: &PgPool,
    ctx: &Contexte,
    incident: IncidentId,
    version: i64,
    statut: StatutIncident,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let d = droits::de(&mut tx, ctx).await?;
        if d.exiger(MINEURE).is_err() {
            d.exiger(MAJEURE)?;
        }
        let annee = sqlx::query_scalar!(
            "SELECT annee_scolaire_id FROM incident
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            incident.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "incident" })?;
        annee_ouverte(&mut tx, ctx, annee).await?;
        let v = sqlx::query_scalar!(
            "UPDATE incident SET statut = $3, modifie_par = $4, appareil_id = $5
              WHERE id = $1 AND version = $2 RETURNING version",
            incident.0,
            version,
            statut.as_str(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(Erreur::modifiee_entre_temps)?;
        tx.commit().await?;
        Ok(v)
    })
    .await
}
