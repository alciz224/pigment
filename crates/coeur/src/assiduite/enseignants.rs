//! Absences et retards des enseignants (D55 ; référence `signaler_un_enseignant`,
//! `trancher_pour_un_enseignant`, `absences_des_enseignants`).
//!
//! Par demi-journée : c'est ce qui dit quelles séances sont à couvrir. Saisies et tranchées
//! avec `absence_enseignant.gerer` ; lisibles avec ce droit, et par l'enseignant pour lui-même.
//! Elles ne partent pas vers les téléphones des autres enseignants (D-028 point 6).

use std::collections::BTreeSet;

use domaine::assiduite::{verifier_absence_enseignant, verifier_decision_enseignant};
use domaine::enums::{DemiJourneeFermee, StatutAbsence, TypeAbsenceEnseignant};
use domaine::id::{AbsenceEnseignantId, AnneeScolaireId, EnseignantId};
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use super::justification::{commentaire, motif_par_code};
use crate::Erreur;
use crate::acces::droits;
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::rejouer;

pub(crate) const GERER: &str = "absence_enseignant.gerer";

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

/// Vérifie le droit, l'enseignant et l'année ouverte ; rend l'année de cette date.
async fn preparer(
    tx: &mut PgConnection,
    ctx: &Contexte,
    enseignant: EnseignantId,
    date: Date,
) -> Result<Uuid, Erreur> {
    droits::de(&mut *tx, ctx).await?.exiger(GERER)?;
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
        date
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Erreur::validation(
        "HORS_ANNEE",
        "Cette date ne tombe dans aucune année scolaire de l'école.",
    ))?;
    annee_ouverte(&mut *tx, ctx, annee).await?;
    Ok(annee)
}

/// Écrit une demi-journée ; dit si elle est nouvelle.
async fn noter_demi_journee(
    tx: &mut PgConnection,
    ctx: &Contexte,
    enseignant: EnseignantId,
    annee: Uuid,
    motif: Option<Uuid>,
    d: &DemandeAbsenceEnseignant,
) -> Result<(AbsenceEnseignantId, bool), Erreur> {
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
    if let Some(id) = existante {
        // Une décision prise garde le motif sur lequel elle a été prise.
        sqlx::query!(
            "UPDATE absence_enseignant
                SET type = $2, minutes_retard = $3, commentaire = coalesce($4, commentaire),
                    motif_absence_id = CASE WHEN decidee_par IS NULL
                                            THEN coalesce($5, motif_absence_id)
                                            ELSE motif_absence_id END,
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
        return Ok((AbsenceEnseignantId(id), false));
    }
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
    Ok((AbsenceEnseignantId(id), true))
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
        let annee = preparer(&mut tx, ctx, enseignant, d.date).await?;
        let motif = motif_par_code(&mut tx, d.motif.as_deref()).await?;
        let (id, _) = noter_demi_journee(&mut tx, ctx, enseignant, annee, motif, d).await?;
        tx.commit().await?;
        Ok(id)
    })
    .await
}

/// Une absence sur un ou plusieurs jours, en un geste (esprit de D58).
#[derive(Debug, Clone)]
pub struct DemandePeriodeAbsence {
    pub du: Date,
    pub au: Date,
    pub demi_journees: Vec<DemiJourneeFermee>,
    pub motif: Option<String>,
    pub commentaire: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeriodeNotee {
    pub ids: Vec<AbsenceEnseignantId>,
    /// Combien de demi-journées n'étaient pas encore notées.
    pub nouvelles: usize,
}

/// Les demi-journées où l'école ouvre : ni jour de repos, ni jour sans cours de toute l'école,
/// et dans l'année.
pub(crate) async fn demi_journees_ouvertes(
    cx: &mut PgConnection,
    annee: Uuid,
    du: Date,
    au: Date,
) -> Result<BTreeSet<(Date, bool)>, Erreur> {
    Ok(sqlx::query!(
        r#"SELECT j.j::date AS "date!", d.apres_midi AS "apres_midi!"
             FROM annee_scolaire y
             CROSS JOIN LATERAL generate_series(greatest($2::date, y.date_debut)::timestamp,
                  least($3::date, y.date_fin)::timestamp, interval '1 day') AS j (j)
             CROSS JOIN (VALUES (false, 'matin'), (true, 'apres_midi')) AS d (apres_midi, code)
            WHERE y.id = $1 AND NOT extract(isodow FROM j.j)::smallint = ANY (y.jours_de_repos)
              AND NOT EXISTS (SELECT 1 FROM jour_sans_cours x
                               WHERE x.annee_scolaire_id = y.id AND x.cycle_id IS NULL
                                 AND jour_sans_cours_couvre(x, NULL, j.j::date, d.code))"#,
        annee,
        du,
        au
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|l| (l.date, l.apres_midi))
    .collect())
}

/// Note l'absence d'un enseignant du premier au dernier jour, toutes les demi-journées
/// choisies où l'école ouvre ; tout ou rien.
pub async fn signaler_periode_enseignant(
    pool: &PgPool,
    ctx: &Contexte,
    enseignant: EnseignantId,
    d: &DemandePeriodeAbsence,
) -> Result<PeriodeNotee, Erreur> {
    if d.au < d.du {
        return Err(Erreur::validation(
            "DATES_INCOHERENTES",
            "Le dernier jour vient après le premier.",
        ));
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let annee = preparer(&mut tx, ctx, enseignant, d.du).await?;
        if preparer(&mut tx, ctx, enseignant, d.au).await? != annee {
            return Err(Erreur::validation(
                "HORS_ANNEE",
                "Les deux dates doivent être dans la même année scolaire.",
            ));
        }
        let motif = motif_par_code(&mut tx, d.motif.as_deref()).await?;
        let mut fait = PeriodeNotee {
            ids: Vec::new(),
            nouvelles: 0,
        };
        for (date, apres_midi) in demi_journees_ouvertes(&mut tx, annee, d.du, d.au).await? {
            let demi_journee = if apres_midi {
                DemiJourneeFermee::ApresMidi
            } else {
                DemiJourneeFermee::Matin
            };
            if !d.demi_journees.contains(&demi_journee) {
                continue;
            }
            let une = DemandeAbsenceEnseignant {
                date,
                demi_journee,
                genre: TypeAbsenceEnseignant::Absence,
                minutes_retard: None,
                motif: None,
                commentaire: d.commentaire.clone(),
            };
            let (id, nouvelle) =
                noter_demi_journee(&mut tx, ctx, enseignant, annee, motif, &une).await?;
            fait.ids.push(id);
            fait.nouvelles += usize::from(nouvelle);
        }
        if fait.ids.is_empty() {
            return Err(Erreur::validation(
                "AUCUN_JOUR_DE_CLASSE",
                "L'école n'a pas classe à ces dates : il n'y a rien à noter.",
            ));
        }
        tx.commit().await?;
        Ok(fait)
    })
    .await
}

/// Une absence et la version lue.
pub type AbsenceVersion = (AbsenceEnseignantId, i64);

async fn trancher_une(
    tx: &mut PgConnection,
    ctx: &Contexte,
    (id, version): AbsenceVersion,
    statut: StatutAbsence,
    motif: Option<&str>,
    note: &Option<String>,
) -> Result<i64, Erreur> {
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
    annee_ouverte(&mut *tx, ctx, a.annee_scolaire_id).await?;
    let motif = motif_par_code(&mut *tx, motif).await?;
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
        commentaire(note),
        decidee,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .fetch_one(&mut *tx)
    .await?;
    Ok(nouvelle)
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
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        let nouvelle = trancher_une(&mut tx, ctx, (id, version), statut, motif, &note).await?;
        tx.commit().await?;
        Ok(nouvelle)
    })
    .await
}

/// La même décision pour toutes les demi-journées d'une absence ; tout ou rien.
pub async fn trancher_absences_enseignant(
    pool: &PgPool,
    ctx: &Contexte,
    absences: &[AbsenceVersion],
    statut: StatutAbsence,
    motif: Option<&str>,
    note: Option<String>,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        for a in absences {
            trancher_une(&mut tx, ctx, *a, statut, motif, &note).await?;
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Retire des absences notées par erreur (suppression tracée) ; tout ou rien. Les changements
/// de séances déjà décidés restent : à la direction de les retirer si l'enseignant fait cours.
pub async fn retirer_absences_enseignant(
    pool: &PgPool,
    ctx: &Contexte,
    absences: &[AbsenceVersion],
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(GERER)?;
        for (id, version) in absences {
            let a = sqlx::query!(
                "SELECT annee_scolaire_id, version FROM absence_enseignant
                  WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
                id.0,
                ctx.ecole_id.0
            )
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Erreur::Introuvable { entite: "absence" })?;
            if a.version != *version {
                return Err(Erreur::modifiee_entre_temps());
            }
            annee_ouverte(&mut tx, ctx, a.annee_scolaire_id).await?;
            sqlx::query!(
                "UPDATE absence_enseignant SET deleted_at = now(), modifie_par = $2, appareil_id = $3
                  WHERE id = $1",
                id.0,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// Ce que deviennent les cours d'un enseignant pendant une demi-journée d'absence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CoursDeLAbsence {
    pub absence: Uuid,
    pub date: Date,
    /// Il devait les faire (remplacements compris) et rien n'est décidé.
    pub a_decider: i64,
    /// Annulés, déplacés ou faits par un autre.
    pub regles: i64,
}

/// Les cours touchés par ces absences, à partir du jour `le` (D105). « À décider » : la même
/// condition que `emploi_du_temps::jour::a_decider`.
pub(crate) async fn cours_des_absences(
    cx: &mut PgConnection,
    annee: Uuid,
    absences: &[Uuid],
    le: Date,
) -> Result<Vec<CoursDeLAbsence>, Erreur> {
    Ok(sqlx::query!(
        r#"WITH ab AS (
               SELECT id, enseignant_id, date, demi_journee FROM absence_enseignant
                WHERE id = ANY($2) AND annee_scolaire_id = $1 AND date >= $3
                  AND type = 'absence' AND deleted_at IS NULL),
           d AS (SELECT DISTINCT date AS le_jour FROM ab),
           e AS MATERIALIZED (SELECT d.le_jour, x.enseignant_id, x.enseignant_prevu_id, x.heure_debut,
                        x.etat NOT IN ('annulation', 'deplacement') AS a_lieu
                   FROM d CROSS JOIN LATERAL edt_du_jour($1, d.le_jour) x)
           SELECT ab.id, ab.date,
                  count(*) FILTER (WHERE e.a_lieu AND e.enseignant_id = ab.enseignant_id) AS "a_decider!",
                  count(*) FILTER (WHERE NOT (e.a_lieu AND e.enseignant_id = ab.enseignant_id)) AS "regles!"
             FROM ab
             JOIN e ON e.le_jour = ab.date AND edt_demi(e.heure_debut) = ab.demi_journee
                   AND ab.enseignant_id IN (e.enseignant_id, e.enseignant_prevu_id)
            GROUP BY ab.id, ab.date"#,
        annee,
        absences,
        le
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|c| CoursDeLAbsence {
        absence: c.id,
        date: c.date,
        a_decider: c.a_decider,
        regles: c.regles,
    })
    .collect())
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
    let tout = droits::de(&mut cx, ctx).await?.exiger(GERER).is_ok();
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
        .ok_or(Erreur::interdit(GERER))?;
        if enseignant.is_some_and(|e| e.0 != moi) {
            return Err(Erreur::interdit(GERER));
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
