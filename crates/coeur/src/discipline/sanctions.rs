//! Conseil de discipline, sanctions, information du tuteur, annulation (D115 à D117, D122,
//! D124). Une sanction ne s'efface jamais : une erreur ou un recours l'annule, motif écrit.

use domaine::discipline::{
    ANNULER, CONSEIL, EtatSanction, MINEURE, MINEURE_SIENNES, Niveau, Projet, etat_sanction,
    verifier_annulation, verifier_sanction,
};
use domaine::enums::{MoyenInformation, NatureSanction, StatutInscription, StatutSanction};
use domaine::id::{ConseilDisciplineId, IncidentId, InscriptionId, SanctionId};
use sqlx::{PgConnection, PgPool};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::acces::droits::{self, Droits};
use crate::annee::annee_ouverte;
use crate::contexte::Contexte;
use crate::scolarite::eleves::{quitter_dans, revenir_dans};
use crate::{Erreur, rejouer};

fn aujourd_hui() -> Date {
    // Conakry est à l'heure UTC.
    OffsetDateTime::now_utc().date()
}

fn utc(t: OffsetDateTime) -> Date {
    t.to_offset(time::UtcOffset::UTC).date()
}

/// L'inscription d'un élève encore à l'école, verrouillée : deux décisions sur le même
/// élève passent l'une après l'autre (et une absence attend la décision, voir la base).
struct Eleve {
    annee: Uuid,
    classe: Option<Uuid>,
}

async fn eleve_verrouille(
    cx: &mut PgConnection,
    ctx: &Contexte,
    inscription: InscriptionId,
) -> Result<Eleve, Erreur> {
    let i = sqlx::query!(
        "SELECT annee_scolaire_id, classe_id, statut FROM inscription
          WHERE id = $1 AND ecole_id = $2 AND deleted_at IS NULL FOR UPDATE",
        inscription.0,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable {
        entite: "inscription",
    })?;
    if i.statut != StatutInscription::Inscrit.as_str() {
        return Err(Erreur::metier(
            "INSCRIPTION_CLOSE",
            "Cet élève a quitté l'école ou changé de classe : choisir son inscription en cours.",
        ));
    }
    annee_ouverte(cx, ctx, i.annee_scolaire_id).await?;
    Ok(Eleve {
        annee: i.annee_scolaire_id,
        classe: i.classe_id,
    })
}

/// D116 : la permission du niveau ; une sanction mineure aussi par l'enseignant, envers les
/// élèves d'une classe où il a une attribution.
async fn exiger_niveau(
    cx: &mut PgConnection,
    ctx: &Contexte,
    d: &Droits,
    niveau: Niveau,
    classe: Option<Uuid>,
) -> Result<(), Erreur> {
    if d.exiger(niveau.permission()).is_ok() {
        return Ok(());
    }
    if niveau == Niveau::Mineure && d.exiger(MINEURE_SIENNES).is_ok() {
        let sienne = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM attribution a JOIN enseignant e ON e.id = a.enseignant_id
                               WHERE a.classe_id = $1 AND a.ecole_id = $2 AND e.utilisateur_id = $3
                                 AND a.deleted_at IS NULL AND e.deleted_at IS NULL) AS "oui!""#,
            classe,
            ctx.ecole_id.0,
            ctx.utilisateur_id.0
        )
        .fetch_one(&mut *cx)
        .await?;
        if sienne {
            return Ok(());
        }
        return Err(Erreur::metier(
            "PAS_SA_CLASSE",
            "Cet élève n'est pas dans une de vos classes : signaler l'incident à la direction.",
        ));
    }
    Err(Erreur::interdit(if niveau == Niveau::Mineure {
        MINEURE
    } else {
        niveau.permission()
    }))
}

// --- Conseil de discipline ------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeConseil {
    pub inscription: InscriptionId,
    #[serde(default)]
    pub incident: Option<IncidentId>,
    pub date: Date,
    /// Les personnes présentes et leur fonction.
    pub membres: String,
    #[serde(with = "time::serde::rfc3339")]
    pub tuteur_convoque_le: OffsetDateTime,
    pub tuteur_present: bool,
    pub eleve_entendu: bool,
    /// L'avis motivé du conseil.
    pub avis: String,
    /// Code du type de sanction proposé, s'il y en a un.
    #[serde(default)]
    pub sanction_proposee: Option<String>,
}

/// Note un conseil de discipline tenu (`conseil_discipline.gerer`, D117). Il propose ; la
/// sanction est prononcée ensuite par une personne habilitée.
pub async fn tenir_conseil(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeConseil,
) -> Result<ConseilDisciplineId, Erreur> {
    if d.date > aujourd_hui() {
        return Err(Erreur::validation(
            "CONSEIL_FUTUR",
            "Un conseil se note une fois tenu, jamais d'avance.",
        ));
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(CONSEIL)?;
        let e = eleve_verrouille(&mut tx, ctx, d.inscription).await?;
        let propose = match d.sanction_proposee.as_deref() {
            None => None,
            Some(c) => Some(type_par_code(&mut tx, ctx, c).await?.0),
        };
        let id = ConseilDisciplineId::nouveau();
        sqlx::query!(
            "INSERT INTO conseil_discipline (id, ecole_id, annee_scolaire_id, inscription_id,
                                             incident_id, date, membres, tuteur_convoque_le,
                                             tuteur_present, eleve_entendu, avis,
                                             type_sanction_propose_id, preside_par,
                                             modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $13, $14)",
            id.0,
            ctx.ecole_id.0,
            e.annee,
            d.inscription.0,
            d.incident.map(|i| i.0),
            d.date,
            d.membres.trim(),
            d.tuteur_convoque_le,
            d.tuteur_present,
            d.eleve_entendu,
            d.avis.trim(),
            propose,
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

async fn type_par_code(
    cx: &mut PgConnection,
    ctx: &Contexte,
    code: &str,
) -> Result<(Uuid, NatureSanction), Erreur> {
    let t = sqlx::query!(
        // En partage : la nature et ce que voit la famille ne changent pas pendant qu'on prononce.
        "SELECT id, nature FROM type_sanction
          WHERE ecole_id = $1 AND code = upper(btrim($2)) AND actif AND deleted_at IS NULL
            FOR SHARE",
        ctx.ecole_id.0,
        code
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or_else(|| {
        Erreur::validation(
            "TYPE_SANCTION_INCONNU",
            format!("Type de sanction inconnu ou retiré : {code}."),
        )
    })?;
    Ok((t.id, t.nature.parse()?))
}

// --- Prononcer --------------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Information {
    #[serde(with = "time::serde::rfc3339")]
    pub le: OffsetDateTime,
    pub moyen: MoyenInformation,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DemandeSanction {
    pub inscription: InscriptionId,
    /// Code du type de sanction de l'école.
    pub type_sanction: String,
    /// L'incident qui la motive ; l'élève doit en être l'auteur. Vide : un ensemble de faits.
    #[serde(default)]
    pub incident: Option<IncidentId>,
    /// Montré à la famille si le type est visible sur le portail.
    pub motif: String,
    /// Absente : aujourd'hui.
    #[serde(default)]
    pub date_decision: Option<Date>,
    #[serde(default)]
    pub date_debut: Option<Date>,
    #[serde(default)]
    pub date_fin: Option<Date>,
    #[serde(default)]
    pub tuteur_informe: Option<Information>,
    /// Le conseil tenu, obligatoire pour une exclusion définitive.
    #[serde(default)]
    pub conseil: Option<ConseilDisciplineId>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SanctionPrononcee {
    pub id: SanctionId,
    pub niveau: Niveau,
    pub etat: EtatSanction,
    /// D122 : absences déjà notées pendant l'exclusion, retirées (l'élève était exclu).
    pub absences_retirees: u64,
    /// Une sanction majeure qui commence plus tard : le tuteur reste à informer.
    pub tuteur_a_informer: bool,
}

/// Prononce une sanction, avec la permission de son niveau (D116). Dans la même
/// transaction : l'incident passe « traité » ; une exclusion temporaire retire les absences
/// déjà notées sur ses jours (D122) ; une exclusion définitive fait quitter l'élève (statut
/// « exclu », sortie le premier jour).
pub async fn prononcer_sanction(
    pool: &PgPool,
    ctx: &Contexte,
    d: &DemandeSanction,
) -> Result<SanctionPrononcee, Erreur> {
    let dates = match (d.date_debut, d.date_fin) {
        (None, None) => None,
        (Some(a), Some(b)) => Some((a, b)),
        (Some(a), None) => Some((a, a)),
        (None, Some(_)) => {
            return Err(Erreur::validation(
                "SANCTION_DATES_REQUISES",
                "Donner la date de début de la sanction.",
            ));
        }
    };
    let aujourd_hui = aujourd_hui();
    let decision = d.date_decision.unwrap_or(aujourd_hui);
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let droits = droits::de(&mut tx, ctx).await?;
        let e = eleve_verrouille(&mut tx, ctx, d.inscription).await?;
        let (type_id, nature) = type_par_code(&mut tx, ctx, &d.type_sanction).await?;
        let niveau = nature.niveau();
        exiger_niveau(&mut tx, ctx, &droits, niveau, e.classe).await?;
        let dates = verifier_sanction(&Projet {
            nature,
            decision,
            dates,
            tuteur_informe: d.tuteur_informe.as_ref().map(|i| utc(i.le)),
            conseil: d.conseil.is_some(),
            aujourd_hui,
        })?;
        if nature == NatureSanction::ExclusionTemporaire
            && let Some((debut, fin)) = dates
        {
            let chevauche = sqlx::query_scalar!(
                r#"SELECT EXISTS (SELECT 1 FROM sanction s JOIN type_sanction t ON t.id = s.type_sanction_id
                                   WHERE s.inscription_id IN (SELECT inscriptions_de_la_chaine($1))
                                     AND t.nature = 'exclusion_temporaire' AND s.statut = 'prononcee'
                                     AND s.deleted_at IS NULL
                                     AND s.date_debut <= $3 AND s.date_fin >= $2) AS "oui!""#,
                d.inscription.0,
                debut,
                fin
            )
            .fetch_one(&mut *tx)
            .await?;
            if chevauche {
                return Err(Erreur::metier(
                    "EXCLUSIONS_CHEVAUCHEES",
                    "Une exclusion temporaire couvre déjà une partie de ces jours.",
                ));
            }
        }
        let id = SanctionId::nouveau();
        sqlx::query!(
            "INSERT INTO sanction (id, ecole_id, annee_scolaire_id, inscription_id, incident_id,
                                   type_sanction_id, motif, date_decision, date_debut, date_fin,
                                   decidee_par, tuteur_informe_le, moyen_information,
                                   conseil_discipline_id, modifie_par, appareil_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $11, $15)",
            id.0,
            ctx.ecole_id.0,
            e.annee,
            d.inscription.0,
            d.incident.map(|i| i.0),
            type_id,
            d.motif.trim(),
            decision,
            dates.map(|x| x.0),
            dates.map(|x| x.1),
            ctx.utilisateur_id.0,
            d.tuteur_informe.as_ref().map(|i| i.le),
            d.tuteur_informe.as_ref().map(|i| i.moyen.as_str()),
            d.conseil.map(|c| c.0),
            ctx.appareil_id.0
        )
        .execute(&mut *tx)
        .await?;
        if let Some(i) = d.incident {
            sqlx::query!(
                "UPDATE incident SET statut = 'traite', modifie_par = $2, appareil_id = $3
                  WHERE id = $1 AND statut = 'signale'",
                i.0,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?;
        }
        let mut absences_retirees = 0;
        if let (NatureSanction::ExclusionTemporaire, Some((debut, fin))) = (nature, dates) {
            absences_retirees = sqlx::query!(
                "UPDATE absence SET deleted_at = now(), modifie_par = $4, appareil_id = $5
                  WHERE inscription_id IN (SELECT inscriptions_de_la_chaine($1))
                    AND date BETWEEN $2 AND $3 AND deleted_at IS NULL",
                d.inscription.0,
                debut,
                fin,
                ctx.utilisateur_id.0,
                ctx.appareil_id.0
            )
            .execute(&mut *tx)
            .await?
            .rows_affected();
        }
        if let (NatureSanction::ExclusionDefinitive, Some((debut, _))) = (nature, dates) {
            quitter_dans(
                &mut tx,
                ctx,
                d.inscription,
                StatutInscription::Exclu,
                Some(debut),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(SanctionPrononcee {
            id,
            niveau,
            etat: etat_sanction(StatutSanction::Prononcee, decision, dates, aujourd_hui),
            absences_retirees,
            tuteur_a_informer: niveau >= Niveau::Majeure && d.tuteur_informe.is_none(),
        })
    })
    .await
}

/// La sanction verrouillée, avec ce qu'il faut pour en décider.
pub(crate) struct Lue {
    pub annee: Uuid,
    pub inscription: Uuid,
    pub classe: Option<Uuid>,
    pub nature: NatureSanction,
    pub version: i64,
    pub etat: EtatSanction,
}

pub(crate) async fn sanction_verrouillee(
    cx: &mut PgConnection,
    ctx: &Contexte,
    sanction: Uuid,
) -> Result<Lue, Erreur> {
    let s = sqlx::query!(
        r#"SELECT s.annee_scolaire_id, s.inscription_id, i.classe_id AS "classe?", t.nature,
                  s.statut, s.date_decision, s.date_debut, s.date_fin, s.version
             FROM sanction s JOIN type_sanction t ON t.id = s.type_sanction_id
             JOIN inscription i ON i.id = s.inscription_id
            WHERE s.id = $1 AND s.ecole_id = $2 AND s.deleted_at IS NULL
            FOR UPDATE OF s"#,
        sanction,
        ctx.ecole_id.0
    )
    .fetch_optional(&mut *cx)
    .await?
    .ok_or(Erreur::Introuvable { entite: "sanction" })?;
    let dates = s.date_debut.zip(s.date_fin);
    Ok(Lue {
        annee: s.annee_scolaire_id,
        inscription: s.inscription_id,
        classe: s.classe,
        nature: s.nature.parse()?,
        version: s.version,
        etat: etat_sanction(s.statut.parse()?, s.date_decision, dates, aujourd_hui()),
    })
}

/// Note que le tuteur a été informé (D117), au plus tard le premier jour de la sanction.
/// Par qui peut la prononcer.
pub async fn informer_tuteur(
    pool: &PgPool,
    ctx: &Contexte,
    sanction: SanctionId,
    version: i64,
    information: &Information,
) -> Result<i64, Erreur> {
    if utc(information.le) > aujourd_hui() {
        return Err(Erreur::validation(
            "INFORMATION_FUTURE",
            "Noter l'information du tuteur une fois faite.",
        ));
    }
    rejouer!(async {
        let mut tx = pool.begin().await?;
        let d = droits::de(&mut tx, ctx).await?;
        let s = sanction_verrouillee(&mut tx, ctx, sanction.0).await?;
        exiger_niveau(&mut tx, ctx, &d, s.nature.niveau(), s.classe).await?;
        annee_ouverte(&mut tx, ctx, s.annee).await?;
        if s.etat == EtatSanction::Annulee {
            return Err(Erreur::metier(
                "SANCTION_ANNULEE_FIGEE",
                "Une sanction annulée ne change plus.",
            ));
        }
        let v = sqlx::query_scalar!(
            "UPDATE sanction SET tuteur_informe_le = $3, moyen_information = $4,
                                 modifie_par = $5, appareil_id = $6
              WHERE id = $1 AND version = $2 RETURNING version",
            sanction.0,
            version,
            information.le,
            information.moyen.as_str(),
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

/// L'annulation dans la transaction de l'appelant (droit `sanction.annuler` vérifié). Une
/// exclusion définitive annulée fait revenir l'élève.
pub(crate) async fn annuler_dans(
    cx: &mut PgConnection,
    ctx: &Contexte,
    s: &Lue,
    sanction: Uuid,
    motif: &str,
    par_recours: bool,
) -> Result<i64, Erreur> {
    verifier_annulation(s.etat, motif, par_recours)?;
    annee_ouverte(cx, ctx, s.annee).await?;
    let v = sqlx::query_scalar!(
        "UPDATE sanction SET statut = 'annulee', motif_annulation = $2, annulee_par = $3,
                             annulee_le = now(), modifie_par = $3, appareil_id = $4
          WHERE id = $1 RETURNING version",
        sanction,
        motif.trim(),
        ctx.utilisateur_id.0,
        ctx.appareil_id.0
    )
    .fetch_one(&mut *cx)
    .await?;
    if s.nature == NatureSanction::ExclusionDefinitive {
        revenir_dans(cx, ctx, s.inscription).await?;
    }
    Ok(v)
}

/// Annule une sanction (`sanction.annuler`), motif obligatoire ; une sanction exécutée ne
/// s'annule plus que par un recours accepté (D117).
pub async fn annuler_sanction(
    pool: &PgPool,
    ctx: &Contexte,
    sanction: SanctionId,
    version: i64,
    motif: &str,
) -> Result<i64, Erreur> {
    rejouer!(async {
        let mut tx = pool.begin().await?;
        droits::de(&mut tx, ctx).await?.exiger(ANNULER)?;
        let s = sanction_verrouillee(&mut tx, ctx, sanction.0).await?;
        if s.version != version {
            return Err(Erreur::modifiee_entre_temps());
        }
        let v = annuler_dans(&mut tx, ctx, &s, sanction.0, motif, false).await?;
        tx.commit().await?;
        Ok(v)
    })
    .await
}
