//! Absences et retards des enseignants (D55 ; référence `signaler_un_enseignant`,
//! `trancher_pour_un_enseignant`, `absences_des_enseignants`).
//!
//! Par demi-journée : c'est ce qui dit quelles séances sont à couvrir. Saisies et tranchées
//! avec `absence_enseignant.gerer` ; lisibles avec ce droit, et par l'enseignant pour lui-même.
//! Elles ne partent pas vers les téléphones des autres enseignants (D-028 point 6).

use domaine::assiduite::{verifier_absence_enseignant, verifier_decision_enseignant};
use domaine::enums::{DemiJourneeFermee, StatutAbsence, TypeAbsenceEnseignant};
use domaine::id::{AbsenceEnseignantId, AnneeScolaireId, EnseignantId};
use sqlx::PgPool;
use time::Date;
use uuid::Uuid;

use super::justification::{commentaire, motif_par_code};
use crate::Erreur;
use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::rejouer;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeAbsenceEnseignant {
    pub date: Date,
    pub demi_journee: DemiJourneeFermee,
    #[serde(rename = "type")]
    pub genre: TypeAbsenceEnseignant,
    #[serde(default)]
    pub minutes_retard: Option<i16>,
    /// Un motif donné à la saisie vaut justificatif déposé, pas accepté (`en_attente`).
    #[serde(default)]
    pub motif: Option<String>,
    #[serde(default)]
    pub commentaire: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AbsenceEnseignantVue {
    pub id: AbsenceEnseignantId,
    pub version: i64,
    pub enseignant: EnseignantId,
    pub nom: String,
    pub prenom: String,
    pub date: Date,
    pub demi_journee: DemiJourneeFermee,
    #[serde(rename = "type")]
    pub genre: TypeAbsenceEnseignant,
    pub minutes_retard: Option<i16>,
    pub statut: StatutAbsence,
    pub motif: Option<String>,
    pub commentaire: Option<String>,
}

/// Note l'absence ou le retard d'un enseignant, ou corrige celle de cette demi-journée.
pub async fn signaler_absence_enseignant(
    pool: &PgPool,
    ctx: &Contexte,
    enseignant: EnseignantId,
    d: &DemandeAbsenceEnseignant,
) -> Result<AbsenceEnseignantId, Erreur> {
    verifier_absence_enseignant(d.genre, d.minutes_retard)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("absence_enseignant.gerer")?;
        let actif = sqlx::query_scalar!(
            "SELECT actif FROM enseignant WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL",
            enseignant.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "enseignant",
        })?;
        if !actif {
            return Err(Erreur::metier(
                "ENSEIGNANT_INACTIF",
                "Cet enseignant n'est plus en activité dans l'école : son absence n'a plus de séance à couvrir.",
            ));
        }
        let annee = sqlx::query_scalar!(
            "SELECT id FROM annee_scolaire
              WHERE ecole_id = $1 AND $2 BETWEEN date_debut AND date_fin AND deleted_at IS NULL
              ORDER BY date_debut DESC LIMIT 1",
            ctx.ecole_id.0,
            d.date
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::validation(
            "HORS_ANNEE",
            "Cette date ne tombe dans aucune année scolaire de l'école.",
        ))?;
        annee_ouverte(&mut tx, ctx, annee).await?;
        let motif = motif_par_code(&mut tx, d.motif.as_deref()).await?;
        let cle = format!(
            "absence_enseignant:{}:{}:{}",
            enseignant.0,
            d.date,
            d.demi_journee.as_str()
        );
        sqlx::query!("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))", cle)
            .execute(&mut *tx)
            .await?;
        let existante = sqlx::query_scalar!(
            "SELECT id FROM absence_enseignant
              WHERE enseignant_id = $1 AND date = $2 AND demi_journee = $3 AND deleted_at IS NULL
              FOR UPDATE",
            enseignant.0,
            d.date,
            d.demi_journee.as_str()
        )
        .fetch_optional(&mut *tx)
        .await?;
        let id = match existante {
            Some(id) => {
                sqlx::query!(
                    "UPDATE absence_enseignant
                        SET type = $2, minutes_retard = $3, commentaire = coalesce($4, commentaire),
                            motif_absence_id = coalesce($5, motif_absence_id),
                            statut = CASE WHEN $5::uuid IS NOT NULL AND statut = 'non_justifiee'
                                          THEN 'en_attente' ELSE statut END,
                            modifie_par = $6, appareil_id = $7
                      WHERE id = $1",
                    id,
                    d.genre.as_str(),
                    d.minutes_retard,
                    commentaire(&d.commentaire),
                    motif,
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
                id
            }
            None => {
                let id = Uuid::now_v7();
                sqlx::query!(
                    "INSERT INTO absence_enseignant (id, ecole_id, annee_scolaire_id, enseignant_id, date,
                                                     demi_journee, type, minutes_retard, statut,
                                                     motif_absence_id, commentaire, saisie_par,
                                                     modifie_par, appareil_id)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8,
                             CASE WHEN $9::uuid IS NULL THEN 'non_justifiee' ELSE 'en_attente' END,
                             $9, $10, $11, $11, $12)",
                    id,
                    ctx.ecole_id.0,
                    annee,
                    enseignant.0,
                    d.date,
                    d.demi_journee.as_str(),
                    d.genre.as_str(),
                    d.minutes_retard,
                    motif,
                    commentaire(&d.commentaire),
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
                id
            }
        };
        tx.commit().await?;
        Ok(AbsenceEnseignantId(id))
    })
    .await
}

/// La direction accepte, met en attente ou refuse le justificatif d'un enseignant ; renvoie
/// la nouvelle version.
pub async fn trancher_absence_enseignant(
    pool: &PgPool,
    ctx: &Contexte,
    id: AbsenceEnseignantId,
    version: i64,
    statut: StatutAbsence,
    motif: Option<&str>,
    note: Option<String>,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx)
            .await?
            .exiger("absence_enseignant.gerer")?;
        let a = sqlx::query!(
            "SELECT annee_scolaire_id, statut, version, motif_absence_id FROM absence_enseignant
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            id.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "absence" })?;
        if a.version != version {
            return Err(Erreur::modifiee_entre_temps());
        }
        annee_ouverte(&mut tx, ctx, a.annee_scolaire_id).await?;
        let motif = motif_par_code(&mut tx, motif).await?;
        verifier_decision_enseignant(
            a.statut.parse()?,
            statut,
            motif.is_some() || a.motif_absence_id.is_some(),
        )?;
        let decidee = matches!(statut, StatutAbsence::Justifiee | StatutAbsence::Refusee);
        let nouvelle = sqlx::query_scalar!(
            "UPDATE absence_enseignant
                SET statut = $2, motif_absence_id = coalesce($3, motif_absence_id),
                    commentaire = coalesce($4, commentaire),
                    decidee_par = CASE WHEN $5 THEN $6::uuid END,
                    decidee_le = CASE WHEN $5 THEN now() END,
                    modifie_par = $6, appareil_id = $7
              WHERE id = $1 RETURNING version",
            id.0,
            statut.as_str(),
            motif,
            commentaire(&note),
            decidee,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(nouvelle)
    })
    .await
}

/// Les absences des enseignants de l'année : toutes avec `absence_enseignant.gerer` (filtrées
/// par enseignant si demandé), sinon les siennes seulement.
pub async fn absences_des_enseignants(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    enseignant: Option<EnseignantId>,
) -> Result<Vec<AbsenceEnseignantVue>, Erreur> {
    let mut cx = pool.acquire().await?;
    let tout = droits::de(&mut cx, ctx)
        .await?
        .exiger("absence_enseignant.gerer")
        .is_ok();
    let filtre = if tout {
        enseignant.map(|e| e.0)
    } else {
        let moi = sqlx::query_scalar!(
            "SELECT id FROM enseignant
              WHERE ecole_id = $1 AND utilisateur_id = $2 AND deleted_at IS NULL",
            ctx.ecole_id.0,
            ctx.utilisateur_id.0
        )
        .fetch_optional(&mut *cx)
        .await?
        .ok_or(Erreur::interdit("absence_enseignant.gerer"))?;
        if enseignant.is_some_and(|e| e.0 != moi) {
            return Err(Erreur::interdit("absence_enseignant.gerer"));
        }
        Some(moi)
    };
    let mut vues = Vec::new();
    for r in sqlx::query!(
        r#"SELECT a.id, a.version, a.enseignant_id, e.nom, e.prenom, a.date, a.demi_journee,
                  a.type, a.minutes_retard, a.statut, m.code AS "motif?", a.commentaire
             FROM absence_enseignant a
             JOIN enseignant e ON e.id = a.enseignant_id
             LEFT JOIN motif_absence m ON m.id = a.motif_absence_id
            WHERE a.annee_scolaire_id = $1 AND a.ecole_id = $2 AND a.deleted_at IS NULL
              AND ($3::uuid IS NULL OR a.enseignant_id = $3)
            ORDER BY a.date DESC, a.demi_journee, e.nom, e.prenom, a.id"#,
        annee.0,
        ctx.ecole_id.0,
        filtre
    )
    .fetch_all(&mut *cx)
    .await?
    {
        vues.push(AbsenceEnseignantVue {
            id: AbsenceEnseignantId(r.id),
            version: r.version,
            enseignant: EnseignantId(r.enseignant_id),
            nom: r.nom,
            prenom: r.prenom,
            date: r.date,
            demi_journee: r.demi_journee.parse()?,
            genre: r.r#type.parse()?,
            minutes_retard: r.minutes_retard,
            statut: r.statut.parse()?,
            motif: r.motif,
            commentaire: r.commentaire,
        });
    }
    Ok(vues)
}
