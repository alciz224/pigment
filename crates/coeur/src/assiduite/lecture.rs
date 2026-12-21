//! Lectures de l'appel : l'appel d'une classe un jour donné, les classes sans appel (D176),
//! les journées dont l'appel de fin manque (D59).

use std::collections::BTreeMap;

use domaine::enums::{DemiJournee, ModeAppel, MomentAppel, StatutAbsence, TypeAbsence};
use domaine::id::{AbsenceId, AnneeScolaireId, AppelId, AttributionId, ClasseId, InscriptionId};
use sqlx::PgPool;
use time::{Date, OffsetDateTime, Time};
use uuid::Uuid;

use crate::Erreur;
use crate::acces::droits;
use crate::contexte::Contexte;

#[derive(Debug, Clone, serde::Serialize)]
pub struct AppelVue {
    pub id: AppelId,
    pub demi_journee: DemiJournee,
    pub attribution: Option<AttributionId>,
    pub moment: Option<MomentAppel>,
    /// Qui l'a fait (nom affiché du compte).
    pub fait_par: String,
    pub fait_le: OffsetDateTime,
    pub recu_le: OffsetDateTime,
    pub signales: i32,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AbsenceVue {
    pub id: AbsenceId,
    pub version: i64,
    pub inscription: InscriptionId,
    pub nom: String,
    pub prenom: String,
    pub demi_journee: DemiJournee,
    pub attribution: Option<AttributionId>,
    #[serde(rename = "type")]
    pub genre: TypeAbsence,
    pub minutes_retard: Option<i16>,
    pub heure_depart: Option<Time>,
    pub statut: StatutAbsence,
    pub journee_confirmee: bool,
    pub commentaire: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AppelDuJour {
    pub mode: ModeAppel,
    /// Pourquoi il n'y a pas cours, par demi-journée fermée (« Jour de repos », le libellé
    /// d'un jour sans cours).
    pub fermetures: Vec<(DemiJournee, String)>,
    pub appels: Vec<AppelVue>,
    pub absences: Vec<AbsenceVue>,
}

/// L'appel d'une classe un jour donné : les appels faits et les élèves signalés.
pub async fn appel_du_jour(
    pool: &PgPool,
    ctx: &Contexte,
    classe: ClasseId,
    date: Date,
) -> Result<AppelDuJour, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    let c = sqlx::query!(
        r#"SELECT a.mode_appel,
                  EXISTS (SELECT 1 FROM attribution t JOIN enseignant e ON e.id = t.enseignant_id
                           WHERE t.classe_id = c.id AND e.utilisateur_id = $3
                             AND t.deleted_at IS NULL AND e.deleted_at IS NULL) AS "enseigne!"
             FROM classe c JOIN annee_scolaire a ON a.id = c.annee_scolaire_id
            WHERE c.id = $1 AND c.ecole_id = $2 AND c.deleted_at IS NULL"#,
        classe.0,
        ctx.ecole_id.0,
        ctx.utilisateur_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "classe" })?;
    let partout = d.exiger("absence.saisir").is_ok() || d.exiger("absence.justifier").is_ok();
    let sienne = c.enseigne && d.exiger("absence.saisir_siennes").is_ok();
    if !partout && !sienne {
        return Err(Erreur::interdit("absence.saisir"));
    }
    let mode: ModeAppel = c.mode_appel.parse()?;
    let mut fermetures = Vec::new();
    for demi in DemiJournee::TOUTES {
        let ouverte = match mode {
            ModeAppel::DebutFinJournee => *demi == DemiJournee::Journee,
            _ => *demi != DemiJournee::Journee,
        };
        if !ouverte {
            continue;
        }
        let libelle: Option<String> = sqlx::query_scalar!(
            "SELECT pas_de_cours($1, $2, $3) AS libelle",
            classe.0,
            date,
            demi.as_str()
        )
        .fetch_one(&mut *cx)
        .await?;
        if let Some(l) = libelle {
            fermetures.push((*demi, l));
        }
    }
    let mut appels = Vec::new();
    for r in sqlx::query!(
        r#"SELECT p.id, p.demi_journee, p.attribution_id, p.moment,
                  u.prenom || ' ' || u.nom AS "fait_par!", p.fait_le, p.recu_le, p.signales
             FROM appel p JOIN utilisateur u ON u.id = p.fait_par
            WHERE p.classe_id = $1 AND p.date = $2 AND p.deleted_at IS NULL
            ORDER BY p.demi_journee, p.moment, p.fait_le"#,
        classe.0,
        date
    )
    .fetch_all(&mut *cx)
    .await?
    {
        appels.push(AppelVue {
            id: AppelId(r.id),
            demi_journee: r.demi_journee.parse()?,
            attribution: r.attribution_id.map(AttributionId),
            moment: r.moment.as_deref().map(str::parse).transpose()?,
            fait_par: r.fait_par,
            fait_le: r.fait_le,
            recu_le: r.recu_le,
            signales: r.signales,
        });
    }
    let mut absences = Vec::new();
    for r in sqlx::query!(
        "SELECT a.id, a.version, a.inscription_id, e.nom, e.prenom, a.demi_journee,
                a.attribution_id, a.type, a.minutes_retard, a.heure_depart, a.statut,
                a.journee_confirmee, a.commentaire
           FROM absence a
           JOIN inscription i ON i.id = a.inscription_id
           JOIN eleve e ON e.id = i.eleve_id
          WHERE a.classe_id = $1 AND a.date = $2 AND a.deleted_at IS NULL
          ORDER BY e.nom_recherche, a.demi_journee, a.id",
        classe.0,
        date
    )
    .fetch_all(&mut *cx)
    .await?
    {
        absences.push(AbsenceVue {
            id: AbsenceId(r.id),
            version: r.version,
            inscription: InscriptionId(r.inscription_id),
            nom: r.nom,
            prenom: r.prenom,
            demi_journee: r.demi_journee.parse()?,
            attribution: r.attribution_id.map(AttributionId),
            genre: r.r#type.parse()?,
            minutes_retard: r.minutes_retard,
            heure_depart: r.heure_depart,
            statut: r.statut.parse()?,
            journee_confirmee: r.journee_confirmee,
            commentaire: r.commentaire,
        });
    }
    Ok(AppelDuJour {
        mode,
        fermetures,
        appels,
        absences,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MomentManquant {
    pub demi_journee: DemiJournee,
    pub moment: Option<MomentAppel>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ClasseSansAppel {
    pub classe: ClasseId,
    pub nom: String,
    pub manquants: Vec<MomentManquant>,
}

/// Les classes qui n'ont pas eu leur appel ce jour-là (D176), hors jours sans cours, jours de
/// repos et classes sans élève inscrit à la date. En mode par cours, sans emploi du temps, on
/// attend au moins un appel de cours par demi-journée **[HYPOTHÈSE]**.
pub async fn classes_sans_appel(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    date: Date,
) -> Result<Vec<ClasseSansAppel>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger("absence.saisir").is_err() {
        d.exiger("absence.justifier")?;
    }
    let mut classes: BTreeMap<(String, Uuid), Vec<MomentManquant>> = BTreeMap::new();
    for r in sqlx::query!(
        r#"WITH attendus AS (
               SELECT c.id, c.nom, m.demi, m.moment
                 FROM classe c
                 JOIN annee_scolaire a ON a.id = c.annee_scolaire_id
                 JOIN (VALUES ('demi_journee', 'matin', NULL::text),
                              ('demi_journee', 'apres_midi', NULL),
                              ('cours', 'matin', NULL),
                              ('cours', 'apres_midi', NULL),
                              ('debut_fin_journee', 'journee', 'debut'),
                              ('debut_fin_journee', 'journee', 'fin')) AS m (mode, demi, moment)
                   ON m.mode = a.mode_appel
                WHERE c.annee_scolaire_id = $1 AND c.ecole_id = $2 AND c.deleted_at IS NULL
                  AND $3 BETWEEN a.date_debut AND a.date_fin)
           SELECT t.id AS "id!", t.nom AS "nom!", t.demi AS "demi!", t.moment
             FROM attendus t
            WHERE pas_de_cours(t.id, $3, t.demi) IS NULL
              AND EXISTS (SELECT 1 FROM inscription i
                           WHERE i.classe_id = t.id AND i.deleted_at IS NULL
                             AND i.date_entree <= $3 AND (i.date_sortie IS NULL OR i.date_sortie >= $3))
              AND NOT EXISTS (SELECT 1 FROM appel p
                               WHERE p.classe_id = t.id AND p.date = $3 AND p.demi_journee = t.demi
                                 AND p.moment IS NOT DISTINCT FROM t.moment AND p.deleted_at IS NULL)
            ORDER BY t.nom, t.demi, t.moment"#,
        annee.0,
        ctx.ecole_id.0,
        date
    )
    .fetch_all(&mut *cx)
    .await?
    {
        classes
            .entry((r.nom, r.id))
            .or_default()
            .push(MomentManquant {
                demi_journee: r.demi.parse()?,
                moment: r.moment.as_deref().map(str::parse).transpose()?,
            });
    }
    Ok(classes
        .into_iter()
        .map(|((nom, id), manquants)| ClasseSansAppel {
            classe: ClasseId(id),
            nom,
            manquants,
        })
        .collect())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct JourneeAConfirmer {
    pub classe: ClasseId,
    pub nom: String,
    pub date: Date,
    /// Élèves encore notés « absents toute la journée » faute d'appel de fin.
    pub absences: i64,
}

/// Les journées, avant `avant`, dont l'appel de fin n'a pas été fait (D59) : sans ce
/// signalement, un élève en retard resterait absent toute la journée sur son bulletin.
pub async fn journees_a_confirmer(
    pool: &PgPool,
    ctx: &Contexte,
    annee: AnneeScolaireId,
    avant: Date,
) -> Result<Vec<JourneeAConfirmer>, Erreur> {
    let mut cx = pool.acquire().await?;
    let d = droits::de(&mut cx, ctx).await?;
    if d.exiger("absence.saisir").is_err() {
        d.exiger("absence.justifier")?;
    }
    Ok(sqlx::query!(
        r#"SELECT c.id, c.nom, a.date, count(*) AS "absences!"
             FROM absence a JOIN classe c ON c.id = a.classe_id
            WHERE a.annee_scolaire_id = $1 AND a.ecole_id = $2 AND a.deleted_at IS NULL
              AND NOT a.journee_confirmee AND a.date < $3
            GROUP BY c.id, c.nom, a.date
            ORDER BY a.date, c.nom"#,
        annee.0,
        ctx.ecole_id.0,
        avant
    )
    .fetch_all(&mut *cx)
    .await?
    .into_iter()
    .map(|r| JourneeAConfirmer {
        classe: ClasseId(r.id),
        nom: r.nom,
        date: r.date,
        absences: r.absences,
    })
    .collect())
}
