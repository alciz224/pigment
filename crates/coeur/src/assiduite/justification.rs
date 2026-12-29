//! Justifier une absence et signaler un départ pendant la journée (D50, D51, D53, D58, D59 ;
//! référence `data/assiduite.py` `justifier`, `notes_a_requalifier`, `peut_justifier`).
//!
//! Une décision porte sur **toutes les absences de l'élève ce jour-là, du même type** : en
//! appel par cours ou par demi-journée, le même certificat couvre la journée en une action
//! (D58). Elle ne se prend jamais après la clôture de la période, sauf réouverture pour la
//! classe (D51, base : `PERIODE_CLOTUREE`). Les notes que la décision met en cause sont
//! **proposées** à la requalification, jamais changées d'office (D53).

use domaine::assiduite::{Justification, verifier_justification};
use domaine::enums::{
    DemiJournee, Justificatif, ModeAppel, StatutAbsence, StatutNote, TypeAbsence,
};
use domaine::evaluation::inscrit_a_la_date;
use domaine::id::{AbsenceId, AnneeScolaireId, AttributionId, EvaluationId, InscriptionId, NoteId};
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime, Time, UtcOffset};
use uuid::Uuid;

use super::appel::{Quand, dater, exiger_droit_du_jour, verrouiller_le_moment};
use super::{date_fr, mode_appel_du};
use crate::Erreur;
use crate::acces::droits;
use crate::annee::{annee_ouverte, inconnu};
use crate::contexte::Contexte;
use crate::rejouer;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeJustification {
    /// `en_attente` (justificatif déposé), `justifiee` ou `refusee`.
    pub statut: StatutAbsence,
    /// Code du motif national (MALADIE, DECES…).
    #[serde(default)]
    pub motif: Option<String>,
    #[serde(default)]
    pub justificatif: Option<Justificatif>,
    #[serde(default)]
    pub commentaire: Option<String>,
}

/// Une note du même jour que la décision met en cause.
#[derive(Debug, Clone, serde::Serialize)]
pub struct NoteARequalifier {
    pub note: NoteId,
    pub version: i64,
    pub evaluation: EvaluationId,
    pub libelle: String,
    pub matiere: String,
    pub statut: StatutNote,
    /// Ce que la décision propose ; une personne regarde et décide.
    pub propose: StatutNote,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct BilanJustification {
    /// La nouvelle version de l'absence désignée.
    pub version: i64,
    /// Absences du jour changées (toutes celles de ce type, ce jour-là).
    pub absences: i32,
    pub notes_a_requalifier: Vec<NoteARequalifier>,
}

/// Le motif national par son code.
pub(crate) async fn motif_par_code(
    cx: &mut PgConnection,
    code: Option<&str>,
) -> Result<Option<Uuid>, Erreur> {
    let Some(code) = code.map(str::trim).filter(|c| !c.is_empty()) else {
        return Ok(None);
    };
    sqlx::query_scalar!(
        "SELECT id FROM motif_absence WHERE code = upper($1) AND actif AND deleted_at IS NULL",
        code
    )
    .fetch_optional(&mut *cx)
    .await?
    .map(Some)
    .ok_or_else(|| inconnu("MOTIF_INCONNU", "Motif d'absence", code))
}

pub(super) fn commentaire(c: &Option<String>) -> Option<String> {
    c.as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
}

fn aujourd_hui() -> Date {
    // Conakry est à l'heure UTC.
    OffsetDateTime::now_utc().to_offset(UtcOffset::UTC).date()
}

/// Accepte, met en attente ou refuse le justificatif d'une absence — et de toutes celles du
/// même type, ce jour-là. `absence.justifier` dans le délai de l'école,
/// `absence.justifier_hors_delai` au-delà (D51).
pub async fn justifier(
    pool: &PgPool,
    ctx: &Contexte,
    absence: AbsenceId,
    version: i64,
    d: &DemandeJustification,
) -> Result<BilanJustification, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let droits = droits::de(&mut tx, ctx).await?;
        let bilan = justifier_dans(&mut tx, ctx, &droits, absence, Some(version), None, d).await?;
        tx.commit().await?;
        Ok(bilan)
    })
    .await
}

/// Le cœur de [`justifier`], dans la transaction de l'appelant (droits déjà lus) ; sans
/// version, la version en base est prise (acceptation d'une demande du portail). `recue_le` :
/// le jour où la famille l'a envoyée ; le délai de l'école se compte jusque-là, pas jusqu'au
/// jour où l'école la lit (D51, D-036 point 5).
pub(crate) async fn justifier_dans(
    tx: &mut PgConnection,
    ctx: &Contexte,
    droits: &droits::Droits,
    absence: AbsenceId,
    version: Option<i64>,
    recue_le: Option<Date>,
    d: &DemandeJustification,
) -> Result<BilanJustification, Erreur> {
    {
        droits.exiger("absence.justifier")?;
        let hors_delai = droits.exiger("absence.justifier_hors_delai").is_ok();
        let a = sqlx::query!(
            "SELECT annee_scolaire_id, inscription_id, date, type, statut, version,
                    motif_absence_id, justificatif
               FROM absence
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
            absence.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable { entite: "absence" })?;
        if version.is_some_and(|v| v != a.version) {
            return Err(Erreur::modifiee_entre_temps());
        }
        annee_ouverte(&mut *tx, ctx, a.annee_scolaire_id).await?;
        let delai = sqlx::query_scalar!(
            "SELECT delai_justification_jours FROM annee_scolaire WHERE id = $1",
            a.annee_scolaire_id
        )
        .fetch_one(&mut *tx)
        .await?;
        let motif = motif_par_code(&mut *tx, d.motif.as_deref()).await?;
        verifier_justification(Justification {
            actuel: a.statut.parse()?,
            nouveau: d.statut,
            motif_donne: motif.is_some() || a.motif_absence_id.is_some(),
            justificatif_donne: d.justificatif.is_some() || a.justificatif.is_some(),
            jours_ecoules: (recue_le.unwrap_or_else(aujourd_hui) - a.date).whole_days(),
            delai_jours: delai,
            droit_hors_delai: hors_delai,
        })?;

        // Toutes les absences du même type ce jour-là (D58) ; celles qui ont déjà ce statut
        // restent comme elles sont.
        let lignes: Vec<Uuid> = sqlx::query_scalar!(
            "SELECT id FROM absence
              WHERE inscription_id = $1 AND date = $2 AND type = $3 AND statut <> $4
                AND deleted_at IS NULL
              ORDER BY id FOR UPDATE",
            a.inscription_id,
            a.date,
            a.r#type,
            d.statut.as_str()
        )
        .fetch_all(&mut *tx)
        .await?;
        let decidee = matches!(d.statut, StatutAbsence::Justifiee | StatutAbsence::Refusee);
        sqlx::query!(
            "UPDATE absence
                SET statut = $2, motif_absence_id = coalesce($3, motif_absence_id),
                    justificatif = coalesce($4, justificatif), commentaire = coalesce($5, commentaire),
                    decidee_par = CASE WHEN $6 THEN $7::uuid END,
                    decidee_le = CASE WHEN $6 THEN now() END,
                    modifie_par = $7, appareil_id = $8
              WHERE id = ANY($1)",
            &lignes,
            d.statut.as_str(),
            motif,
            d.justificatif.map(|j| j.as_str()),
            commentaire(&d.commentaire),
            decidee,
            ctx.utilisateur_id.0,
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        let nouvelle = sqlx::query_scalar!("SELECT version FROM absence WHERE id = $1", absence.0)
            .fetch_one(&mut *tx)
            .await?;

        // D53 : dans un sens comme dans l'autre. Un retard est sans effet sur les notes.
        let mise_en_cause = match (a.r#type.parse::<TypeAbsence>()?, d.statut) {
            (TypeAbsence::Retard, _) => None,
            (_, StatutAbsence::Justifiee) => Some((StatutNote::Absent, StatutNote::AbsentJustifie)),
            (_, StatutAbsence::Refusee) => Some((StatutNote::AbsentJustifie, StatutNote::Absent)),
            _ => None,
        };
        let notes_a_requalifier = match mise_en_cause {
            None => Vec::new(),
            Some((actuel, propose)) => {
                notes_du_jour(&mut *tx, a.inscription_id, a.date, actuel, propose).await?
            }
        };
        Ok(BilanJustification {
            version: nouvelle,
            absences: lignes.len() as i32,
            notes_a_requalifier,
        })
    }
}

/// Les notes de l'élève (toute sa chaîne d'inscriptions) d'une évaluation de ce jour-là, au
/// statut `actuel`.
async fn notes_du_jour(
    cx: &mut PgConnection,
    inscription: Uuid,
    jour: Date,
    actuel: StatutNote,
    propose: StatutNote,
) -> Result<Vec<NoteARequalifier>, Erreur> {
    let mut notes = Vec::new();
    for n in sqlx::query!(
        "SELECT n.id, n.version, e.id AS evaluation, e.libelle, m.libelle AS matiere
           FROM note n
           JOIN evaluation e ON e.id = n.evaluation_id AND e.deleted_at IS NULL
           JOIN attribution t ON t.id = e.attribution_id
           JOIN programme p ON p.id = t.programme_id
           JOIN matiere m ON m.id = p.matiere_id
          WHERE e.date = $2 AND n.statut = $3 AND n.deleted_at IS NULL
            AND $1 IN (SELECT inscriptions_de_la_chaine(n.inscription_id))
          ORDER BY m.code, e.id",
        inscription,
        jour,
        actuel.as_str()
    )
    .fetch_all(&mut *cx)
    .await?
    {
        notes.push(NoteARequalifier {
            note: NoteId(n.id),
            version: n.version,
            evaluation: EvaluationId(n.evaluation),
            libelle: n.libelle,
            matiere: n.matiere,
            statut: actuel,
            propose,
        });
    }
    Ok(notes)
}

// --- Départ anticipé signalé pendant la journée (D59, D-028 point 5) ----------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeDepart {
    pub inscription: InscriptionId,
    pub heure_depart: Time,
    /// En mode par cours : le cours que l'élève quitte.
    #[serde(default)]
    pub attribution: Option<AttributionId>,
    /// Sortie autorisée : le motif et ce qui a été présenté (mot du tuteur…).
    #[serde(default)]
    pub motif: Option<String>,
    #[serde(default)]
    pub justificatif: Option<Justificatif>,
    #[serde(default)]
    pub commentaire: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DepartSignale {
    pub absence: AbsenceId,
    pub date: Date,
    pub demi_journee: DemiJournee,
    pub statut: StatutAbsence,
}

/// La demi-journée d'une heure de départ : le matin avant midi **[HYPOTHÈSE]**.
fn demi_de(heure: Time) -> DemiJournee {
    if heure.hour() < 12 {
        DemiJournee::Matin
    } else {
        DemiJournee::ApresMidi
    }
}

/// Signale qu'un élève part avant la fin. Avec un motif et un justificatif, la sortie est
/// justifiée tout de suite si l'auteur a aussi `absence.justifier`, sinon elle attend
/// (`en_attente`) ; sans motif, elle est non justifiée (D-028 point 5).
pub async fn signaler_depart(
    pool: &PgPool,
    ctx: &Contexte,
    quand: Quand,
    d: &DemandeDepart,
) -> Result<DepartSignale, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let i = sqlx::query!(
            "SELECT annee_scolaire_id, classe_id, date_entree, date_sortie FROM inscription
              WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR SHARE",
            d.inscription.0,
            ctx.ecole_id.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Erreur::Introuvable {
            entite: "inscription",
        })?;
        let Some(classe) = i.classe_id else {
            return Err(Erreur::metier(
                "ELEVE_NON_REPARTI",
                "Cet élève n'est dans aucune classe : il n'a pas de cours à quitter.",
            ));
        };
        let attribution = d.attribution.map(|a| a.0);
        let partout = exiger_droit_du_jour(&mut tx, ctx, classe, attribution, quand).await?;
        let annee = annee_ouverte(&mut tx, ctx, i.annee_scolaire_id).await?;
        let (date, _, _) = dater(quand, partout)?;
        if date < annee.debut || date > annee.fin {
            return Err(Erreur::validation(
                "HORS_ANNEE",
                "Cette date ne tombe pas dans l'année scolaire.",
            ));
        }
        if !inscrit_a_la_date(date, i.date_entree, i.date_sortie) {
            return Err(Erreur::metier(
                "ABSENCE_HORS_INSCRIPTION",
                "Cet élève n'était pas inscrit ce jour-là : vérifier sa date d'entrée ou de départ.",
            ));
        }
        let mode = mode_appel_du(&mut tx, AnneeScolaireId(i.annee_scolaire_id), date).await?;
        let demi = match mode {
            ModeAppel::Journee => DemiJournee::Journee,
            _ => demi_de(d.heure_depart),
        };
        match (mode, attribution) {
            (ModeAppel::Cours, None) => {
                return Err(Erreur::validation(
                    "COURS_REQUIS",
                    "En appel par cours, dire quel cours l'élève quitte.",
                ));
            }
            (ModeAppel::Cours, Some(_)) => {}
            (_, Some(_)) => {
                return Err(Erreur::metier(
                    "MODE_APPEL_AUTRE",
                    "En ce moment, l'appel ne se fait pas par cours : ne pas indiquer de cours.",
                ));
            }
            (_, None) => {}
        }
        let ferme: Option<String> = sqlx::query_scalar!(
            "SELECT pas_de_cours($1, $2, $3) AS libelle",
            classe,
            date,
            demi.as_str()
        )
        .fetch_one(&mut *tx)
        .await?;
        if let Some(libelle) = ferme {
            return Err(Erreur::metier(
                "PAS_DE_COURS",
                format!("Pas de cours le {} : {libelle}.", date_fr(date)),
            ));
        }
        let motif = motif_par_code(&mut tx, d.motif.as_deref()).await?;
        if d.justificatif.is_some() && motif.is_none() {
            return Err(Erreur::validation(
                "MOTIF_REQUIS",
                "Dire pourquoi l'élève sort : maladie, convocation…",
            ));
        }
        let peut_justifier = droits::de(&mut tx, ctx)
            .await?
            .exiger("absence.justifier")
            .is_ok();
        let statut = match (motif, d.justificatif) {
            (Some(_), Some(_)) if peut_justifier => StatutAbsence::Justifiee,
            (Some(_), _) => StatutAbsence::EnAttente,
            _ => StatutAbsence::NonJustifiee,
        };
        let decidee = statut == StatutAbsence::Justifiee;

        verrouiller_le_moment(&mut tx, classe, date, demi.as_str(), attribution).await?;
        let existante = sqlx::query!(
            "SELECT id, type, statut FROM absence
              WHERE inscription_id = $1 AND date = $2 AND demi_journee = $3
                AND attribution_id IS NOT DISTINCT FROM $4 AND deleted_at IS NULL
              FOR UPDATE",
            d.inscription.0,
            date,
            demi.as_str(),
            attribution
        )
        .fetch_optional(&mut *tx)
        .await?;
        let id = match existante {
            Some(e) if e.r#type != TypeAbsence::DepartAnticipe.as_str() => {
                return Err(Erreur::metier(
                    "ELEVE_DEJA_SIGNALE",
                    "Cet élève est déjà noté absent ou en retard à ce moment : corriger l'appel.",
                ));
            }
            Some(e) => {
                // Le départ déjà signalé est précisé ; une décision prise reste.
                let encore_libre = e.statut == StatutAbsence::NonJustifiee.as_str()
                    && statut != StatutAbsence::NonJustifiee;
                sqlx::query!(
                    "UPDATE absence
                        SET heure_depart = $2, commentaire = coalesce($3, commentaire),
                            signale_hors_appel = true,
                            statut = CASE WHEN $4 THEN $5 ELSE statut END,
                            motif_absence_id = CASE WHEN $4 THEN $6 ELSE motif_absence_id END,
                            justificatif = CASE WHEN $4 THEN $7 ELSE justificatif END,
                            decidee_par = CASE WHEN $4 AND $8 THEN $9::uuid ELSE decidee_par END,
                            decidee_le = CASE WHEN $4 AND $8 THEN now() ELSE decidee_le END,
                            modifie_par = $9, appareil_id = $10
                      WHERE id = $1",
                    e.id,
                    d.heure_depart,
                    commentaire(&d.commentaire),
                    encore_libre,
                    statut.as_str(),
                    motif,
                    d.justificatif.map(|j| j.as_str()),
                    decidee,
                    ctx.utilisateur_id.0,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
                e.id
            }
            None => {
                let id = Uuid::now_v7();
                sqlx::query!(
                    "INSERT INTO absence (id, ecole_id, annee_scolaire_id, classe_id, inscription_id,
                                          date, demi_journee, attribution_id, type, heure_depart,
                                          statut, motif_absence_id, justificatif, commentaire,
                                          signalee_par, decidee_par, decidee_le, modifie_par, appareil_id,
                                          signale_hors_appel)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'depart_anticipe', $9, $10, $11, $12, $13,
                             $14, CASE WHEN $15 THEN $14::uuid END, CASE WHEN $15 THEN now() END, $14, $16,
                             true)",
                    id,
                    ctx.ecole_id.0,
                    i.annee_scolaire_id,
                    classe,
                    d.inscription.0,
                    date,
                    demi.as_str(),
                    attribution,
                    d.heure_depart,
                    statut.as_str(),
                    motif,
                    d.justificatif.map(|j| j.as_str()),
                    commentaire(&d.commentaire),
                    ctx.utilisateur_id.0,
                    decidee,
                    ctx.appareil_id.0
                )
                .execute(&mut *tx)
                .await?;
                id
            }
        };
        let statut: StatutAbsence =
            sqlx::query_scalar!("SELECT statut FROM absence WHERE id = $1", id)
                .fetch_one(&mut *tx)
                .await?
                .parse()?;
        tx.commit().await?;
        Ok(DepartSignale {
            absence: AbsenceId(id),
            date,
            demi_journee: demi,
            statut,
        })
    })
    .await
}
