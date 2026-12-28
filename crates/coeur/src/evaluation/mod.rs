//! Évaluations et notes (tranche T2 ; SERVICES.md « Tranche T2 », DATA_MODEL.md § 9, D-021).
//!
//! Ordre des verrous : l'attribution (ou l'évaluation) en partage, puis la période en partage,
//! puis les inscriptions en partage, puis les notes. La clôture d'une période (E2) verrouille
//! la période pour modification : elle attend les saisies en cours, qui l'attendent ensuite.
//! Pendant une réouverture (E2), la période reste clôturée mais la classe rouverte saisit.

pub mod bulletins;
pub mod decisions;
pub mod lecture;
pub mod notes;
pub mod periodes;

use domaine::annee::Centiemes;
use domaine::id::{AnneeScolaireId, AttributionId, EvaluationId, PonderationId};
use domaine::valeurs::Texte;
use sqlx::{PgConnection, PgPool};
use time::Date;
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::annee::{annee_ouverte, inconnu};
use crate::contexte::Contexte;
use crate::rejouer;

// --- Droits ------------------------------------------------------------------------------

/// `evaluation.gerer_toutes`, ou `evaluation.gerer_siennes` si l'utilisateur est l'enseignant
/// **actuel** de l'attribution : un professeur remplacé ne touche plus aux notes de son
/// remplaçant (référence `peut_gerer_l_evaluation`).
pub(crate) async fn exiger_droit_sur(
    cx: &mut PgConnection,
    ctx: &Contexte,
    enseignant_actuel: Uuid,
) -> Result<(), Erreur> {
    let d = droits::de(cx, ctx).await?;
    if d.exiger("evaluation.gerer_toutes").is_ok() {
        return Ok(());
    }
    d.exiger("evaluation.gerer_siennes")?;
    let sienne = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM enseignant
                           WHERE id = $1 AND ecole_id = $2 AND utilisateur_id = $3
                             AND deleted_at IS NULL) AS "existe!""#,
        enseignant_actuel,
        ctx.ecole_id.0,
        ctx.utilisateur_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    if !sienne {
        return Err(Erreur::interdit("evaluation.gerer_toutes"));
    }
    Ok(())
}

fn periode_cloturee() -> Erreur {
    Erreur::metier(
        "PERIODE_CLOTUREE",
        "Cette période est clôturée : les bulletins sont faits. Pour corriger, la rouvrir pour la classe.",
    )
}

fn hors_periode() -> Erreur {
    Erreur::validation(
        "EVALUATION_HORS_PERIODE",
        "La date de l'évaluation doit tomber dans une période du calendrier de la classe.",
    )
}

fn non_pondere() -> Erreur {
    Erreur::metier(
        "TYPE_NON_PONDERE",
        "Ce type d'évaluation n'a pas de poids dans ce calendrier : lui en donner un, sinon la note ne compterait nulle part.",
    )
}

pub(crate) async fn type_evaluation(cx: &mut PgConnection, code: &str) -> Result<Uuid, Erreur> {
    sqlx::query_scalar!(
        "SELECT id FROM type_evaluation WHERE code = $1 AND actif AND deleted_at IS NULL",
        code
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or_else(|| inconnu("TYPE_EVALUATION_INCONNU", "Type d'évaluation", code))
}

async fn type_pondere(cx: &mut PgConnection, calendrier: Uuid, t: Uuid) -> Result<bool, Erreur> {
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM ponderation
                           WHERE calendrier_id = $1 AND type_evaluation_id = $2
                             AND deleted_at IS NULL) AS "existe!""#,
        calendrier,
        t
    )
    .fetch_one(&mut *cx)
    .await?)
}

// --- Pondérations ----------------------------------------------------------------------

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DemandePonderation {
    pub annee: AnneeScolaireId,
    /// Code du cycle, ex. « COLLEGE ».
    pub cycle: String,
    /// Code du type, ex. « COMPO ».
    pub type_evaluation: String,
    /// « 2 », « 1,5 ».
    pub poids: String,
}

/// D28 : pose ou change le poids d'un type d'évaluation dans le calendrier d'un cycle.
pub async fn ponderer(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandePonderation,
) -> Result<PonderationId, Erreur> {
    let poids = Centiemes::lire_positif("poids", &d.poids)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("calendrier.gerer")?;
        annee_ouverte(&mut tx, ctx, d.annee.0).await?;
        let calendrier = sqlx::query_scalar!(
            "SELECT k.id FROM calendrier k JOIN cycle c ON c.id = k.cycle_id
              WHERE k.annee_scolaire_id = $1 AND k.ecole_id = $2 AND c.code = $3
                AND k.deleted_at IS NULL",
            d.annee.0,
            ctx.ecole_id.0,
            d.cycle
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| {
            Erreur::metier(
                "CALENDRIER_MANQUANT",
                "Ce cycle n'a pas de calendrier cette année : l'ouvrir d'abord.",
            )
        })?;
        let t = type_evaluation(&mut tx, &d.type_evaluation).await?;
        let id = sqlx::query_scalar!(
            "INSERT INTO ponderation (id, ecole_id, annee_scolaire_id, calendrier_id,
                                      type_evaluation_id, poids, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6::int8 / 100.0, $7, $8)
             ON CONFLICT (calendrier_id, type_evaluation_id) WHERE deleted_at IS NULL
               DO UPDATE SET poids = EXCLUDED.poids, modifie_par = EXCLUDED.modifie_par,
                             appareil_id = EXCLUDED.appareil_id
             RETURNING id",
            Uuid::now_v7(),
            ctx.ecole_id.0,
            d.annee.0,
            calendrier,
            t,
            poids.en_centiemes(),
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(PonderationId(id))
    })
    .await
}

/// Retire un poids que plus aucune évaluation qui compte n'utilise.
pub async fn retirer_ponderation(
    pool: &PgPool,
    ctx: &Contexte,
    ponderation: PonderationId,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger("calendrier.gerer")?;
        let p = sqlx::query!(
            "SELECT annee_scolaire_id, calendrier_id, type_evaluation_id FROM ponderation
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            ponderation.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "ponderation",
        })?;
        annee_ouverte(&mut tx, ctx, p.annee_scolaire_id).await?;
        let utilisee = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM evaluation
                               WHERE calendrier_id = $1 AND type_evaluation_id = $2
                                 AND compte_dans_moyenne AND deleted_at IS NULL) AS "existe!""#,
            p.calendrier_id,
            p.type_evaluation_id
        )
        .fetch_one(&mut *tx)
        .await?;
        if utilisee {
            return Err(Erreur::metier(
                "PONDERATION_UTILISEE",
                "Des évaluations de ce type comptent déjà dans les moyennes : changer le poids plutôt que le retirer.",
            ));
        }
        sqlx::query!(
            "UPDATE ponderation SET deleted_at = now(), modifie_par = $2, appareil_id = $3 WHERE id = $1",
            ponderation.0,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    })
    .await
}

/// D-021 : à l'ouverture d'un calendrier, les poids du même cycle l'année précédente.
pub(crate) async fn reconduire_ponderations(
    cx: &mut PgConnection,
    ctx: &Contexte,
    calendrier: Uuid,
    annee: Uuid,
    cycle: Uuid,
) -> Result<u64, Erreur> {
    let anciennes = sqlx::query!(
        r#"SELECT p.type_evaluation_id, (p.poids * 100)::int8 AS "poids!"
             FROM ponderation p
             JOIN type_evaluation t ON t.id = p.type_evaluation_id AND t.actif
            WHERE p.deleted_at IS NULL
              AND p.calendrier_id = (SELECT c.id FROM calendrier c
                                       JOIN annee_scolaire a ON a.id = c.annee_scolaire_id
                                      WHERE c.ecole_id = $1 AND c.cycle_id = $2
                                        AND c.annee_scolaire_id <> $3 AND c.deleted_at IS NULL
                                      ORDER BY a.date_debut DESC LIMIT 1)
            ORDER BY p.type_evaluation_id"#,
        ctx.ecole_id.0,
        cycle,
        annee
    )
    .fetch_all(&mut *cx)
    .await?;
    let ids: Vec<Uuid> = anciennes.iter().map(|_| Uuid::now_v7()).collect();
    let types: Vec<Uuid> = anciennes.iter().map(|a| a.type_evaluation_id).collect();
    let poids: Vec<i64> = anciennes.iter().map(|a| a.poids).collect();
    Ok(sqlx::query!(
        "INSERT INTO ponderation (id, ecole_id, annee_scolaire_id, calendrier_id,
                                  type_evaluation_id, poids, modifie_par, appareil_id)
         SELECT n.id, $4, $5, $6, n.t, n.p / 100.0, $7, $8
           FROM unnest($1::uuid[], $2::uuid[], $3::int8[]) AS n (id, t, p)",
        &ids,
        &types,
        &poids,
        ctx.ecole_id.0,
        annee,
        calendrier,
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .execute(&mut *cx)
    .await?
    .rows_affected())
}

// --- Évaluations -----------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeEvaluation {
    pub attribution: AttributionId,
    /// Code du type, ex. « DEVOIR ».
    pub type_evaluation: String,
    pub libelle: String,
    pub date: Date,
    /// « 20 », « 10 », « 40 ».
    pub note_sur: String,
    pub compte_dans_moyenne: bool,
}

/// Crée un contrôle dans une matière d'une classe. La période se déduit de la date
/// **[ADAPTATION]** ; l'auteur est l'enseignant actuel de l'attribution et le reste (D30).
pub async fn creer_evaluation(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeEvaluation,
) -> Result<EvaluationId, Erreur> {
    creer_evaluation_identifiee(pool, ctx, EvaluationId::nouveau(), d).await
}

/// Comme [`creer_evaluation`], avec l'identifiant choisi par l'appareil qui l'a créée hors
/// réseau (D-026, point 4) : les notes saisies ensuite sur l'appareil la retrouvent.
pub async fn creer_evaluation_identifiee(
    pool: &PgPool,
    ctx: &Contexte,
    id: EvaluationId,
    d: &DemandeEvaluation,
) -> Result<EvaluationId, Erreur> {
    let libelle = Texte::nouveau("libellé", &d.libelle)?;
    let note_sur = Centiemes::lire_positif("note sur", &d.note_sur)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let a = sqlx::query!(
            "SELECT a.annee_scolaire_id, a.classe_id, a.enseignant_id, c.cycle_id
               FROM attribution a JOIN classe c ON c.id = a.classe_id
              WHERE a.id = $1 AND a.ecole_id = $2 AND a.deleted_at IS NULL FOR SHARE OF a",
            d.attribution.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "attribution",
        })?;
        exiger_droit_sur(&mut tx, ctx, a.enseignant_id).await?;
        annee_ouverte(&mut tx, ctx, a.annee_scolaire_id).await?;
        let p = sqlx::query!(
            "SELECT cp.id, cp.calendrier_id, cp.cloturee FROM calendrier_periode cp
               JOIN calendrier k ON k.id = cp.calendrier_id
              WHERE k.annee_scolaire_id = $1 AND k.cycle_id = $2 AND cp.deleted_at IS NULL
                AND $3 BETWEEN cp.date_debut AND cp.date_fin
                FOR SHARE OF cp",
            a.annee_scolaire_id,
            a.cycle_id,
            d.date
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(hors_periode)?;
        if p.cloturee && !reouverture_en_cours(&mut tx, p.id, a.classe_id).await? {
            return Err(periode_cloturee());
        }
        let t = type_evaluation(&mut tx, &d.type_evaluation).await?;
        if d.compte_dans_moyenne && !type_pondere(&mut tx, p.calendrier_id, t).await? {
            return Err(non_pondere());
        }
        sqlx::query!(
            "INSERT INTO evaluation (id, ecole_id, annee_scolaire_id, classe_id, cycle_id,
                                     calendrier_id, calendrier_periode_id, attribution_id,
                                     enseignant_id, type_evaluation_id, libelle, date, note_sur,
                                     compte_dans_moyenne, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13::int8 / 100.0, $14, $15, $16)",
            id.0,
            ctx.ecole_id.0,
            a.annee_scolaire_id,
            a.classe_id,
            a.cycle_id,
            p.calendrier_id,
            p.id,
            d.attribution.0,
            a.enseignant_id,
            t,
            libelle.as_str(),
            d.date,
            note_sur.en_centiemes(),
            d.compte_dans_moyenne,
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

#[derive(Debug, Clone, serde::Deserialize)]
pub struct ModificationEvaluation {
    pub libelle: String,
    /// Dans la même période.
    pub date: Date,
    pub note_sur: String,
    pub compte_dans_moyenne: bool,
}

/// L'évaluation lue pour être changée, avec l'enseignant actuel de son attribution.
struct EvaluationLue {
    annee_scolaire_id: Uuid,
    calendrier_id: Uuid,
    calendrier_periode_id: Uuid,
    classe_id: Uuid,
    type_evaluation_id: Uuid,
    enseignant_actuel: Uuid,
}

async fn evaluation_verrouillee(
    cx: &mut PgConnection,
    ctx: &Contexte,
    evaluation: EvaluationId,
) -> Result<EvaluationLue, Erreur> {
    let e = sqlx::query!(
        "SELECT e.annee_scolaire_id, e.calendrier_id, e.calendrier_periode_id, e.classe_id,
                e.type_evaluation_id, a.enseignant_id
           FROM evaluation e JOIN attribution a ON a.id = e.attribution_id
          WHERE e.id = $1 AND e.ecole_id = $2 AND e.deleted_at IS NULL FOR UPDATE OF e",
        evaluation.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "evaluation",
    })?;
    Ok(EvaluationLue {
        annee_scolaire_id: e.annee_scolaire_id,
        calendrier_id: e.calendrier_id,
        calendrier_periode_id: e.calendrier_periode_id,
        classe_id: e.classe_id,
        type_evaluation_id: e.type_evaluation_id,
        enseignant_actuel: e.enseignant_id,
    })
}

/// La période de l'évaluation, verrouillée en partage : refusée si elle est clôturée, sauf
/// réouverture en cours pour la classe (D43), lue elle aussi verrouillée en partage.
pub(crate) async fn periode_ouverte(
    cx: &mut PgConnection,
    periode: Uuid,
    classe: Uuid,
) -> Result<(Date, Date), Erreur> {
    let p = sqlx::query!(
        "SELECT date_debut, date_fin, cloturee FROM calendrier_periode WHERE id = $1 FOR SHARE",
        periode
    )
    .fetch_one(&mut *cx)
    .await?;
    if p.cloturee && !reouverture_en_cours(cx, periode, classe).await? {
        return Err(periode_cloturee());
    }
    Ok((p.date_debut, p.date_fin))
}

pub(crate) async fn reouverture_en_cours(
    cx: &mut PgConnection,
    periode: Uuid,
    classe: Uuid,
) -> Result<bool, Erreur> {
    Ok(sqlx::query_scalar!(
        "SELECT id FROM reouverture_periode
          WHERE calendrier_periode_id = $1 AND classe_id = $2 AND fermee_le IS NULL
            AND deleted_at IS NULL FOR SHARE",
        periode,
        classe
    )
    .fetch_optional(&mut *cx)
    .await?
    .is_some())
}

/// Renvoie la nouvelle version.
pub async fn modifier_evaluation(
    pool: &PgPool,
    ctx: &Contexte,
    evaluation: EvaluationId,
    version: i64,
    m: &ModificationEvaluation,
) -> Result<i64, Erreur> {
    let libelle = Texte::nouveau("libellé", &m.libelle)?;
    let note_sur = Centiemes::lire_positif("note sur", &m.note_sur)?;
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let e = evaluation_verrouillee(&mut tx, ctx, evaluation).await?;
        exiger_droit_sur(&mut tx, ctx, e.enseignant_actuel).await?;
        annee_ouverte(&mut tx, ctx, e.annee_scolaire_id).await?;
        let (debut, fin) = periode_ouverte(&mut tx, e.calendrier_periode_id, e.classe_id).await?;
        if m.date < debut || m.date > fin {
            return Err(Erreur::validation(
                "EVALUATION_HORS_PERIODE",
                "La nouvelle date doit rester dans la période de l'évaluation.",
            ));
        }
        if m.compte_dans_moyenne
            && !type_pondere(&mut tx, e.calendrier_id, e.type_evaluation_id).await?
        {
            return Err(non_pondere());
        }
        let plus_haute = sqlx::query_scalar!(
            r#"SELECT (max(valeur) * 100)::int8 AS "max" FROM note
                WHERE evaluation_id = $1 AND deleted_at IS NULL"#,
            evaluation.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if let Some(n) = plus_haute
            && n > note_sur.en_centiemes()
        {
            return Err(Erreur::validation(
                "NOTE_HORS_BAREME",
                format!(
                    "Une note de {} est déjà saisie : le barème ne peut pas descendre en dessous.",
                    Centiemes::depuis_centiemes(n)
                ),
            ));
        }
        let nouvelle = sqlx::query_scalar!(
            "UPDATE evaluation SET libelle = $3, date = $4, note_sur = $5::int8 / 100.0,
                    compte_dans_moyenne = $6, modifie_par = $7, appareil_id = $8
              WHERE id = $1 AND version = $2 RETURNING version",
            evaluation.0,
            version,
            libelle.as_str(),
            m.date,
            note_sur.en_centiemes(),
            m.compte_dans_moyenne,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(Erreur::modifiee_entre_temps)?;
        tx.commit().await?;
        Ok(nouvelle)
    })
    .await
}

/// Supprime (logiquement) une évaluation sans note saisie.
pub async fn supprimer_evaluation(
    pool: &PgPool,
    ctx: &Contexte,
    evaluation: EvaluationId,
    version: i64,
) -> Result<(), Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let e = evaluation_verrouillee(&mut tx, ctx, evaluation).await?;
        exiger_droit_sur(&mut tx, ctx, e.enseignant_actuel).await?;
        annee_ouverte(&mut tx, ctx, e.annee_scolaire_id).await?;
        periode_ouverte(&mut tx, e.calendrier_periode_id, e.classe_id).await?;
        let notee = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM note WHERE evaluation_id = $1 AND deleted_at IS NULL) AS "existe!""#,
            evaluation.0
        )
        .fetch_one(&mut *tx)
        .await?;
        if notee {
            return Err(Erreur::metier(
                "EVALUATION_NOTEE",
                "Cette évaluation a déjà des notes : les effacer d'abord, ou la garder.",
            ));
        }
        sqlx::query_scalar!(
            "UPDATE evaluation SET deleted_at = now(), modifie_par = $3, appareil_id = $4
              WHERE id = $1 AND version = $2 RETURNING version",
            evaluation.0,
            version,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(Erreur::modifiee_entre_temps)?;
        tx.commit().await?;
        Ok(())
    })
    .await
}
